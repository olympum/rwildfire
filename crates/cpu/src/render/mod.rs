// SPDX-License-Identifier: GPL-3.0-or-later
// Sampling equations adapted from JWildfire 9.20 (Andreas Maschke and contributors, LGPL-2.1-or-later).
// This Rust port is distributed under GPL-3.0-or-later.
pub(crate) mod cluster_o3_p3;
pub(crate) mod cluster_o4_p2;
pub(crate) mod cluster_v2_p3;
pub(crate) mod cluster_v3_p3;
pub(crate) mod cluster_v4_p1;
pub(crate) mod cluster_v4_p1_b2;
mod point;
mod variation_kernels;

#[cfg(test)]
include!("tests.rs");

use self::variation_kernels::*;
use crate::{
    filter::Kernel,
    marsaglia::Marsaglia,
    scene::{ColorType, DrawMode, Layer, PostSymmetry, Scene, Transform, VariationKind},
};

const TABLE_SIZE: usize = 1024;
const MAX_ITERATION_ERRORS: usize = 100;
const PLOT_BUFFER_SIZE: usize = 8192;
pub const PREVIEW_SEED: i64 = 741103597;
/// Hard upper bound on worker threads accepted by multi-threaded render entrypoints.
pub const MAX_RENDER_THREADS: usize = 64;
/// Deterministic memory ceiling across per-worker raster buffers (1 GiB).
pub(crate) const MAX_TOTAL_RASTER_BYTES: usize = 1024 * 1024 * 1024;

struct SignalOnDrop<'a> {
    flag: &'a std::sync::atomic::AtomicBool,
    armed: bool,
}

impl Drop for SignalOnDrop<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Recommended CPU render thread count for the current machine, clamped to `1..=MAX_RENDER_THREADS`.
pub fn default_render_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, MAX_RENDER_THREADS)
}

pub(crate) fn validate_threads(threads: usize) -> Result<usize, String> {
    if (1..=MAX_RENDER_THREADS).contains(&threads) {
        Ok(threads)
    } else {
        Err(format!("threads must be in 1..={MAX_RENDER_THREADS}"))
    }
}

/// Deterministic bijection onto the non-zero 16-bit Marsaglia seed domain (`1..=65535`).
/// Guarantees pairwise-distinct, non-degenerate Marsaglia streams for all workers in `0..65535`.
pub(crate) fn worker_seed(base_seed: i64, worker_idx: usize) -> i64 {
    let mut z = (base_seed as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let start = (z as u16) % 65_535;
    // 40_507 is coprime to 65_535 = 3 * 5 * 17 * 257.
    let slot = (u32::from(start) + (worker_idx as u32).wrapping_mul(40_507)) % 65_535;
    i64::from(slot + 1)
}

fn table(transforms: &[Transform], chaos: Option<&[f64]>) -> Option<[usize; TABLE_SIZE]> {
    let weights: Vec<_> = transforms
        .iter()
        .enumerate()
        .map(|(i, t)| t.weight * chaos.map_or(1.0, |row| row[i]))
        .collect();
    let total: f64 = weights.iter().sum();
    if total == 0.0 {
        return None;
    }
    let mut boundary = 0.0;
    Some(std::array::from_fn(|_| {
        let mut cumulative = 0.0;
        let selected = weights
            .iter()
            .position(|weight| {
                cumulative += weight;
                cumulative > boundary
            })
            .unwrap_or(transforms.len() - 1);
        boundary += total / TABLE_SIZE as f64;
        selected
    }))
}

#[derive(Clone, Copy)]
struct Point {
    hidden: bool,
    palette_color: Option<f64>,
    direct_palette_index: Option<usize>,
    direct_rgb: Option<[f64; 3]>,
    rgb_color: bool,
    x: f64,
    y: f64,
    z: f64,
    color: f64,
    material: f64,
    color_mods: [f64; 4],
}
struct BlurState<const N: usize> {
    draws: [f64; N],
    index: usize,
}

impl<const N: usize> BlurState<N> {
    fn new(rng: &mut Marsaglia) -> Self {
        Self {
            draws: std::array::from_fn(|_| rng.next()),
            index: 0,
        }
    }
}

struct DcCylinder2State {
    draws: [f64; 4],
    index: usize,
    ldcs: f64,
}

impl DcCylinder2State {
    fn new(scale: f64, rng: &mut Marsaglia) -> Self {
        Self {
            draws: std::array::from_fn(|_| rng.next()),
            index: 0,
            ldcs: 1.0 / if scale == 0.0 { 10e-6 } else { scale },
        }
    }
}

struct NBlurGeometry {
    mid: f64,
    ang_stripes: f64,
    ang_start: f64,
    has_stripes: bool,
    neg_stripes: bool,
    ratio_complement: f64,
    speed_calc1: f64,
    speed_calc2: f64,
    max_stripes: i32,
    edge_tangent: f64,
    sin: f64,
    cos: f64,
    arc_scale: f64,
    arc_divisor: f64,
    width: f64,
}

impl NBlurGeometry {
    fn new(edges: i32, stripes: i32, ratio_stripes: f64, highlight: f64, linear: bool) -> Self {
        let edges = edges.max(3);
        let has_stripes = stripes != 0;
        let neg_stripes = stripes < 0;
        let abs_stripes = stripes.abs();
        let n = f64::from(edges);
        let mid = std::f64::consts::TAU / n;
        let (ang_stripes, ang_start, ratio_complement) = if has_stripes {
            let ang_stripes = mid / f64::from(2 * abs_stripes);
            let ang_start = ang_stripes / 2.0;
            (ang_stripes, ang_start, 2.0 - ratio_stripes)
        } else {
            (0.0, 0.0, 0.0)
        };
        let speed_calc1 = ratio_complement * ang_start;
        let speed_calc2 = ratio_stripes * ang_start;
        let max_stripes = 2 * abs_stripes;
        let half = mid / 2.0;
        let arc_scale =
            ((if neg_stripes { 7.5 } else { 13.0 }) / crate::fast_pow::pow(n, 1.3)) * highlight;
        let width = if linear {
            let edge = if edges % 4 == 0 {
                n / 2.0 - 1.0
            } else {
                (n / 2.0).floor()
            };
            crate::fast_sqrt::sqrt(2.0 - 2.0 * crate::fast_sin::cos(mid * edge)) / 2.0
        } else {
            1.0
        };
        Self {
            mid,
            ang_stripes,
            ang_start,
            has_stripes,
            neg_stripes,
            ratio_complement,
            speed_calc1,
            speed_calc2,
            max_stripes,
            edge_tangent: crate::fast_tan::tan(std::f64::consts::FRAC_PI_2 + half),
            sin: crate::fast_sin::sin(half),
            cos: crate::fast_sin::cos(half),
            arc_scale,
            arc_divisor: 2.0 * crate::fast_atan::atan(arc_scale / -2.0),
            width,
        }
    }

    const MAX_WORK_STEPS: usize = 4_000_000;

    #[allow(clippy::too_many_arguments)]
    fn rand_xy(
        &self,
        rng: &mut Marsaglia,
        edges: i32,
        ratio_stripes: f64,
        hole: f64,
        circle: bool,
        equal: bool,
        exact_calc: bool,
        work_steps: &mut usize,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(f64, f64, f64, f64, f64), &'static str> {
        let step_work = |steps: &mut usize| -> Result<(), &'static str> {
            *steps += 1;
            if *steps & 1023 == 0 && cancelled() {
                return Err("render cancelled");
            }
            if *steps > Self::MAX_WORK_STEPS {
                return Err("nBlur exactCalc work limit exceeded");
            }
            Ok(())
        };
        step_work(work_steps)?;
        let mut ang_xy = if exact_calc {
            rng.next() * std::f64::consts::TAU
        } else {
            let arc = crate::fast_atan::atan(self.arc_scale * (rng.next() - 0.5));
            let sector = (((rng.next() * 32767.0) as i32).min(32766)) % edges;
            (arc / self.arc_divisor + 0.5 + f64::from(sector)) * self.mid
        };
        let mut x = crate::fast_sin::sin(ang_xy);
        let mut y = crate::fast_sin::cos(ang_xy);
        let mut ang_mem = ang_xy;

        while ang_xy > self.mid {
            ang_xy -= self.mid;
            step_work(work_steps)?;
        }

        if self.has_stripes {
            let mut ang_tmp = self.ang_start;
            let mut count = 0_i32;
            while ang_xy > ang_tmp {
                ang_tmp += self.ang_stripes;
                if ang_tmp > self.mid {
                    ang_tmp = self.mid;
                }
                count += 1;
                step_work(work_steps)?;
            }
            if ang_tmp != self.mid {
                ang_tmp -= self.ang_start;
            }

            if !self.neg_stripes {
                if (count % 2) != 0 {
                    if ang_xy > ang_tmp {
                        ang_xy += self.ang_start;
                        ang_mem += self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                        ang_tmp += self.ang_stripes;
                        count += 1;
                    } else {
                        ang_xy -= self.ang_start;
                        ang_mem -= self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                        ang_tmp -= self.ang_stripes;
                        count -= 1;
                    }
                }
                if (count % 2) == 0 && ratio_stripes > 1.0 {
                    if ang_xy > ang_tmp && count != self.max_stripes {
                        ang_mem = ang_mem - ang_xy
                            + ang_tmp
                            + (ang_xy - ang_tmp) / self.ang_start * ratio_stripes * self.ang_start;
                        ang_xy = ang_tmp
                            + (ang_xy - ang_tmp) / self.ang_start * ratio_stripes * self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                    } else {
                        ang_mem = ang_mem - ang_xy + ang_tmp
                            - (ang_tmp - ang_xy) / self.ang_start * ratio_stripes * self.ang_start;
                        ang_xy = ang_tmp
                            + (ang_xy - ang_tmp) / self.ang_start * ratio_stripes * self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                    }
                }
                if (count % 2) == 0 && ratio_stripes < 1.0 {
                    if (ang_xy - ang_tmp).abs() > self.speed_calc2 && count != self.max_stripes {
                        if (ang_xy - ang_tmp) > self.speed_calc2 {
                            let ratio_tmp_num =
                                (ang_xy - (ang_tmp + self.speed_calc2)) * self.speed_calc2;
                            let ratio_tmp_den = self.ang_start - self.speed_calc2;
                            let ratio_tmp = ratio_tmp_num / ratio_tmp_den;
                            let a = ang_mem - ang_xy + ang_tmp + ratio_tmp;
                            x = crate::fast_sin::sin(a);
                            y = crate::fast_sin::cos(a);
                            ang_xy = ang_tmp + ratio_tmp;
                        }
                        if (ang_tmp - ang_xy) > self.speed_calc2 {
                            let ratio_tmp_num =
                                (ang_tmp - self.speed_calc2 - ang_xy) * self.speed_calc2;
                            let ratio_tmp_den = self.ang_start - self.speed_calc2;
                            let ratio_tmp = ratio_tmp_num / ratio_tmp_den;
                            let a = ang_mem - ang_xy + ang_tmp - ratio_tmp;
                            x = crate::fast_sin::sin(a);
                            y = crate::fast_sin::cos(a);
                            ang_xy = ang_tmp - ratio_tmp;
                        }
                    }
                    if count == self.max_stripes && (ang_tmp - ang_xy) > self.speed_calc2 {
                        let ratio_tmp_num =
                            (ang_tmp - self.speed_calc2 - ang_xy) * self.speed_calc2;
                        let ratio_tmp_den = self.ang_start - self.speed_calc2;
                        let ratio_tmp = ratio_tmp_num / ratio_tmp_den;
                        let a = ang_mem - ang_xy + ang_tmp - ratio_tmp;
                        x = crate::fast_sin::sin(a);
                        y = crate::fast_sin::cos(a);
                        ang_xy = ang_tmp - ratio_tmp;
                    }
                }
            } else {
                // Swap ratioStripes <-> ratioComplement and speedCalc1 <-> speedCalc2 locally.
                let rs = self.ratio_complement;
                let sc2 = self.speed_calc1;
                if (count % 2) == 0 {
                    if ang_xy > ang_tmp && count != self.max_stripes {
                        ang_xy += self.ang_start;
                        ang_mem += self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                        ang_tmp += self.ang_stripes;
                        count += 1;
                    } else {
                        ang_xy -= self.ang_start;
                        ang_mem -= self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                        ang_tmp -= self.ang_stripes;
                        count -= 1;
                    }
                }
                if (count % 2) != 0 && rs > 1.0 {
                    if ang_xy > ang_tmp && count != self.max_stripes {
                        ang_mem = ang_mem - ang_xy
                            + ang_tmp
                            + (ang_xy - ang_tmp) / self.ang_start * rs * self.ang_start;
                        ang_xy =
                            ang_tmp + (ang_xy - ang_tmp) / self.ang_start * rs * self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                    } else {
                        ang_mem = ang_mem - ang_xy + ang_tmp
                            - (ang_tmp - ang_xy) / self.ang_start * rs * self.ang_start;
                        ang_xy =
                            ang_tmp + (ang_xy - ang_tmp) / self.ang_start * rs * self.ang_start;
                        x = crate::fast_sin::sin(ang_mem);
                        y = crate::fast_sin::cos(ang_mem);
                    }
                }
                if (count % 2) != 0 && rs < 1.0 {
                    if (ang_xy - ang_tmp).abs() > sc2 && count != self.max_stripes {
                        if (ang_xy - ang_tmp) > sc2 {
                            let ratio_tmp_num = (ang_xy - (ang_tmp + sc2)) * sc2;
                            let ratio_tmp_den = self.ang_start - sc2;
                            let ratio_tmp = ratio_tmp_num / ratio_tmp_den;
                            let a = ang_mem - ang_xy + ang_tmp + ratio_tmp;
                            x = crate::fast_sin::sin(a);
                            y = crate::fast_sin::cos(a);
                            ang_xy = ang_tmp + ratio_tmp;
                        }
                        if (ang_tmp - ang_xy) > sc2 {
                            let ratio_tmp_num = (ang_tmp - sc2 - ang_xy) * sc2;
                            let ratio_tmp_den = self.ang_start - sc2;
                            let ratio_tmp = ratio_tmp_num / ratio_tmp_den;
                            let a = ang_mem - ang_xy + ang_tmp - ratio_tmp;
                            x = crate::fast_sin::sin(a);
                            y = crate::fast_sin::cos(a);
                            ang_xy = ang_tmp - ratio_tmp;
                        }
                    }
                    if count == self.max_stripes {
                        ang_tmp = self.mid;
                        if (ang_tmp - ang_xy) > sc2 {
                            let ratio_tmp_num = (ang_tmp - sc2 - ang_xy) * sc2;
                            let ratio_tmp_den = self.ang_start - sc2;
                            let ratio_tmp = ratio_tmp_num / ratio_tmp_den;
                            let a = ang_mem - ang_xy + ang_tmp - ratio_tmp;
                            x = crate::fast_sin::sin(a);
                            y = crate::fast_sin::cos(a);
                            ang_xy = ang_tmp - ratio_tmp;
                        }
                    }
                }
            }
        }

        let tangent = crate::fast_tan::tan(ang_xy);
        let ex = self.edge_tangent / (self.edge_tangent - tangent);
        let ey = ex * tangent;
        let outer = crate::fast_sqrt::sqrt(ex * ex + ey * ey);

        let draw = |rng: &mut Marsaglia| {
            let u = rng.next();
            if equal {
                crate::fast_sqrt::sqrt(u)
            } else {
                u
            }
        };
        let mut radius = if exact_calc || circle {
            draw(rng)
        } else {
            draw(rng) * outer
        };
        let inner = hole * outer;
        if !exact_calc && radius < inner {
            let width = if circle {
                1.0 - inner + 1.0e-300
            } else {
                outer - inner
            };
            radius = inner + draw(rng) * width;
        }
        x *= radius;
        y *= radius;
        let len_xy = crate::fast_sqrt::sqrt(x * x + y * y);
        Ok((x, y, len_xy, outer, inner))
    }

    #[allow(clippy::too_many_arguments)]
    fn sample(
        &self,
        rng: &mut Marsaglia,
        edges: i32,
        ratio_stripes: f64,
        hole: f64,
        circle: bool,
        equal: bool,
        exact_calc: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[f64; 2], &'static str> {
        let mut work_steps = 0_usize;
        let mut data = self.rand_xy(
            rng,
            edges,
            ratio_stripes,
            hole,
            circle,
            equal,
            exact_calc,
            &mut work_steps,
            cancelled,
        )?;
        if exact_calc && !circle {
            while data.2 < data.4 || data.2 > data.3 {
                data = self.rand_xy(
                    rng,
                    edges,
                    ratio_stripes,
                    hole,
                    circle,
                    equal,
                    exact_calc,
                    &mut work_steps,
                    cancelled,
                )?;
            }
        }
        let (x_tmp, y_tmp) = (data.0, data.1);
        Ok([
            self.cos * x_tmp - self.sin * y_tmp,
            self.sin * x_tmp + self.cos * y_tmp,
        ])
    }
}

struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    const MULTIPLIER: u64 = 0x0005_DEEC_E66D;
    const ADDEND: u64 = 0xB;
    const MASK: u64 = (1_u64 << 48) - 1;

    fn new(seed: i64) -> Self {
        Self {
            seed: ((seed as u64) ^ Self::MULTIPLIER) & Self::MASK,
        }
    }

    fn next_bits(&mut self, bits: u32) -> i32 {
        self.seed = (self
            .seed
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::ADDEND))
            & Self::MASK;
        (self.seed >> (48 - bits)) as i32
    }

    fn next_double(&mut self) -> f64 {
        let hi = i64::from(self.next_bits(26)) << 27;
        let lo = i64::from(self.next_bits(27));
        (hi + lo) as f64 / ((1_u64 << 53) as f64)
    }

    fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + self.next_double() * (b - a)
    }

    fn gaussian(&mut self) -> f64 {
        loop {
            let x = self.uniform(-1.0, 1.0);
            let y = self.uniform(-1.0, 1.0);
            let r = x * x + y * y;
            if r < 1.0 && r != 0.0 {
                return x * crate::fast_sqrt::sqrt(-2.0 * crate::java_log::log(r) / r);
            }
        }
    }
}

struct BrownianCanvas {
    segments: Vec<[f64; 4]>,
    next_segment: usize,
}

impl BrownianCanvas {
    fn new(level: i32, variation: f64, seed: i32) -> Self {
        let level = level.clamp(1, 15);
        let mut segments = Vec::with_capacity(1_usize << level);
        let mut rng = JavaRandom::new(i64::from(seed));
        fn midpoint(
            rng: &mut JavaRandom,
            segments: &mut Vec<[f64; 4]>,
            [x0, y0]: [f64; 2],
            [x1, y1]: [f64; 2],
            var: f64,
            n: i32,
        ) {
            if n == 0 {
                segments.push([x0, y0, x1, y1]);
                return;
            }
            let sigma = crate::fast_sqrt::sqrt(var);
            let xmid = 0.5 * (x0 + x1) + (0.0 + sigma * rng.gaussian());
            let sigma_y = crate::fast_sqrt::sqrt(var);
            let ymid = 0.5 * (y0 + y1) + (0.0 + sigma_y * rng.gaussian());
            midpoint(rng, segments, [x0, y0], [xmid, ymid], var / 2.7, n - 1);
            midpoint(rng, segments, [xmid, ymid], [x1, y1], var / 2.7, n - 1);
        }
        midpoint(
            &mut rng,
            &mut segments,
            [0.0, 0.0],
            [0.0, 0.0],
            variation / crate::fast_sqrt::sqrt(2.0),
            level,
        );
        Self {
            segments,
            next_segment: 0,
        }
    }

    fn next_line(&mut self) -> [f64; 4] {
        let seg = self.segments[self.next_segment];
        self.next_segment += 1;
        if self.next_segment >= self.segments.len() {
            self.next_segment = 0;
        }
        seg
    }
}

#[derive(Default)]
struct VariationState {
    affine: AffinePath,
    post: AffinePath,
    has_pre: bool,
    has_post: bool,
    blur3d: Vec<(usize, BlurState<4>)>,
    exblur: Vec<(usize, BlurState<4>)>,
    dc_cylinder2: Vec<(usize, DcCylinder2State)>,
    dc_dmodulus_old_color: Vec<(usize, f64)>,
    radial_blur: Vec<(usize, BlurState<4>)>,
    nblur: Vec<(usize, NBlurGeometry)>,
    pre_blur: Vec<(usize, BlurState<6>)>,
    pre_blur3d: Vec<(usize, BlurState<6>)>,
    post_point_symmetry: Vec<(usize, Vec<[f64; 2]>)>,
    brownian_js: Vec<(usize, BrownianCanvas)>,
    obj_meshes: Vec<(usize, crate::obj_mesh::ObjMesh)>,
    crackle: Vec<(usize, Box<crate::crackle::CrackleCache>)>,
    truchet_ae: Vec<(usize, [f64; 4])>,
    grid3d_wf: Vec<(usize, cluster_o4_p2::Grid3DWfState)>,
    scrambly: Vec<(usize, cluster_o4_p2::ScramblyTable)>,
    mandelbrot: Vec<(usize, cluster_v3_p3::MandelbrotState)>,
    dc_gnarly: Vec<(usize, BlurState<6>)>,
    dc_kaleidotile_old_color: Vec<(usize, f64)>,
    curliecue2: Vec<(usize, cluster_v3_p3::Curliecue2State)>,
    hexnix3d: Vec<(usize, cluster_v4_p1_b2::Hexnix3DState)>,
    pre_stabilize: Vec<(usize, cluster_v4_p1_b2::PreStabilizeState)>,
    ring_subflame_old: Vec<(usize, [f64; 2])>,
    subflames: Vec<(usize, SubFlameState)>,
    point_crop_previous: Vec<(usize, [f64; 4])>,
    smart_crop_previous: Vec<(usize, [f64; 4])>,
    abort_error: Option<&'static str>,
}

fn slot_get<T>(slots: &[(usize, T)], index: usize) -> Option<&T> {
    slots
        .binary_search_by_key(&index, |(i, _)| *i)
        .ok()
        .map(|pos| &slots[pos].1)
}

fn slot_get_mut<T>(slots: &mut [(usize, T)], index: usize) -> Option<&mut T> {
    slots
        .binary_search_by_key(&index, |(i, _)| *i)
        .ok()
        .map(|pos| &mut slots[pos].1)
}

struct SubFlameState {
    variations: Vec<VariationState>,
    final_variations: Vec<VariationState>,
    tables: Vec<Option<[usize; TABLE_SIZE]>>,
    xf: Option<usize>,
    p: Point,
    q: Point,
    p_rgb: [f64; 3],
    q_rgb: [f64; 3],
}

fn smooth_palette_rgb(palette: &[[u8; 3]; 256], color: f64) -> [f64; 3] {
    let index = color * 254.0;
    let left = index as i32;
    let fraction = index - index.trunc();
    let entry = |i: i32| palette.get(i as usize).copied().unwrap_or([0; 3]);
    let start = entry(left).map(raster_channel);
    let end = entry(left.wrapping_add(1)).map(raster_channel);
    std::array::from_fn(|i| start[i] + (end[i] - start[i]) * fraction)
}

fn update_subflame_rgb(
    rgb: &mut [f64; 3],
    pt: &Point,
    color_type: ColorType,
    palette: &[[u8; 3]; 256],
    smooth_gradient: bool,
) {
    if pt.rgb_color {
        if let Some(direct) = pt.direct_rgb {
            *rgb = direct;
        }
        return;
    }
    match color_type {
        ColorType::Diffusion | ColorType::Cyclic => {
            *rgb = if smooth_gradient {
                smooth_palette_rgb(palette, pt.color)
            } else {
                palette[palette_index(pt.color)].map(raster_channel)
            };
        }
        ColorType::Distance => {
            if let Some(idx) = pt.direct_palette_index {
                *rgb = palette[idx].map(raster_channel);
            }
        }
        ColorType::None => {}
    }
}

impl SubFlameState {
    fn try_new(
        plan: &crate::scene::SubFlamePlan,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        if cancelled() {
            return Err("render cancelled".into());
        }
        let variations = plan
            .transforms
            .iter()
            .map(|t| VariationState::try_new(t, rng, cancelled))
            .collect::<Result<Vec<_>, _>>()?;
        let final_variations = plan
            .final_transforms
            .iter()
            .map(|t| VariationState::try_new(t, rng, cancelled))
            .collect::<Result<Vec<_>, _>>()?;
        let tables = plan
            .transforms
            .iter()
            .map(|from| table(&plan.transforms, from.chaos.as_deref()))
            .collect();
        let zero = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        let mut state = Self {
            variations,
            final_variations,
            tables,
            xf: Some(0),
            p: zero,
            q: zero,
            p_rgb: [0.0; 3],
            q_rgb: [0.0; 3],
        };
        state.warm_up_after_init(plan, rng, cancelled);
        if cancelled() {
            return Err("render cancelled".into());
        }
        Ok(state)
    }

    fn prefuse(
        &mut self,
        plan: &crate::scene::SubFlamePlan,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) {
        // Direct layer refresh keeps existing BrownianJs / PostPointCrop state (Java
        // Layer.refreshModWeightTables), while immediate child SubFlameWFFunc.init keeps
        // its own q and reparses fresh grandchildren.
        for (t, st) in plan.transforms.iter().zip(&mut self.variations) {
            st.reinit(t, rng, false, cancelled);
            if cancelled() {
                return;
            }
        }
        for (t, st) in plan.final_transforms.iter().zip(&mut self.final_variations) {
            st.reinit(t, rng, false, cancelled);
            if cancelled() {
                return;
            }
        }
        self.warm_up_after_init(plan, rng, cancelled);
    }

    fn reinit_from_init(
        &mut self,
        plan: &crate::scene::SubFlamePlan,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) {
        // Existing immediate child SubFlameWFFunc: init() preserves its own `q`, while
        // parseFlame() allocates fresh layer transforms and fresh grandchild SubFlameWFFunc.
        for (t, st) in plan.transforms.iter().zip(&mut self.variations) {
            st.reinit(t, rng, true, cancelled);
            if cancelled() {
                return;
            }
        }
        for (t, st) in plan.final_transforms.iter().zip(&mut self.final_variations) {
            st.reinit(t, rng, true, cancelled);
            if cancelled() {
                return;
            }
        }
        self.warm_up_after_init(plan, rng, cancelled);
    }

    fn reset_fresh(
        &mut self,
        plan: &crate::scene::SubFlamePlan,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) {
        self.q = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        self.q_rgb = [0.0; 3];
        self.reinit_from_init(plan, rng, cancelled);
    }

    fn warm_up_after_init(
        &mut self,
        plan: &crate::scene::SubFlamePlan,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) {
        if plan.transforms.is_empty() || cancelled() {
            self.xf = None;
            return;
        }
        self.xf = Some(0);
        self.p_rgb = [0.0; 3];
        self.p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: rng.next() - 0.5,
            y: rng.next() - 0.5,
            z: 0.0,
            color: rng.next(),
            material: 0.0,
            color_mods: [0.0; 4],
        };
        for _ in 0..42 {
            if cancelled() {
                return;
            }
            let Some(cur) = self.xf else {
                return;
            };
            let Some(next) = select(rng, self.tables[cur].as_ref()) else {
                self.xf = None;
                return;
            };
            self.xf = Some(next);
            self.p.apply_inner(
                &plan.transforms[next],
                rng,
                &mut self.variations[next],
                plan.preserve_z,
                cancelled,
            );
            update_subflame_rgb(
                &mut self.p_rgb,
                &self.p,
                plan.transforms[next].color_type,
                &plan.palette,
                plan.smooth_gradient,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        plan: &crate::scene::SubFlamePlan,
        scale: f64,
        cosa: f64,
        sina: f64,
        offset: [f64; 3],
        colorscale_z: f64,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) {
        if cancelled() {
            return;
        }
        if !self.p.x.is_finite() || !self.p.y.is_finite() || !self.p.z.is_finite() {
            self.prefuse(plan, rng, cancelled);
            if cancelled() {
                return;
            }
        }
        let mut iter = 0;
        while let Some(cur) = self.xf {
            iter += 1;
            if iter > 1000 || (iter & 63 == 0 && cancelled()) {
                return;
            }
            let Some(next) = select(rng, self.tables[cur].as_ref()) else {
                self.xf = None;
                return;
            };
            self.xf = Some(next);
            self.p.apply_inner(
                &plan.transforms[next],
                rng,
                &mut self.variations[next],
                plan.preserve_z,
                cancelled,
            );
            update_subflame_rgb(
                &mut self.p_rgb,
                &self.p,
                plan.transforms[next].color_type,
                &plan.palette,
                plan.smooth_gradient,
            );
            match plan.transforms[next].draw_mode {
                DrawMode::Hidden => continue,
                DrawMode::Stochastic(opacity) if rng.next() > opacity => continue,
                _ => {}
            }
            if !plan.final_transforms.is_empty() {
                let mut q = self.p;
                let mut q_rgb = self.p_rgb;
                for (final_xform, state) in
                    plan.final_transforms.iter().zip(&mut self.final_variations)
                {
                    if cancelled() {
                        return;
                    }
                    q.apply_inner(final_xform, rng, state, plan.preserve_z, cancelled);
                    update_subflame_rgb(
                        &mut q_rgb,
                        &q,
                        final_xform.color_type,
                        &plan.palette,
                        plan.smooth_gradient,
                    );
                }
                self.q = q;
                self.q_rgb = q_rgb;
            } else {
                self.q = self.p;
                self.q_rgb = self.p_rgb;
            }
            break;
        }
        let x = scale * self.q.x;
        let y = scale * self.q.y;
        self.q.x = x * cosa - y * sina + offset[0];
        self.q.y = x * sina + y * cosa + offset[1];
        self.q.z = scale * self.q.z + offset[2] + colorscale_z * self.q.color;
    }
}

impl VariationState {
    #[cfg(test)]
    fn new(transform: &Transform, rng: &mut Marsaglia) -> Self {
        Self::try_new(transform, rng, &|| false).expect("valid variation state")
    }

    fn try_new(
        transform: &Transform,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        let has_pre = transform.variations.iter().enumerate().any(|(i, v)| {
            !v.kind.is_ordinary()
                || transform.priority_overrides.get(i).copied()
                    == Some(crate::scene::PriorityOverride::EnforcedPre)
        });
        let has_post = transform.variations.iter().enumerate().any(|(i, v)| {
            !v.kind.is_ordinary()
                || transform.priority_overrides.get(i).copied()
                    == Some(crate::scene::PriorityOverride::EnforcedPost)
        });
        let mut state = Self {
            affine: AffinePath::new([
                &transform.affine,
                &transform.affine_yz_zx[0],
                &transform.affine_yz_zx[1],
            ]),
            post: AffinePath::new(transform.post.each_ref()),
            has_pre,
            has_post,
            ..Self::default()
        };
        for (index, variation) in transform.variations.iter().enumerate() {
            match variation.kind {
                VariationKind::NBlur {
                    edges,
                    stripes,
                    ratio_stripes,
                    highlight,
                    linear,
                    ..
                } => {
                    state.nblur.push((
                        index,
                        NBlurGeometry::new(edges, stripes, ratio_stripes, highlight, linear),
                    ));
                }
                VariationKind::Blur3D => state.blur3d.push((index, BlurState::new(rng))),
                VariationKind::ExBlur(_) => state.exblur.push((index, BlurState::new(rng))),
                VariationKind::DcCylinder2 { scale, .. }
                | VariationKind::DcCylinder { scale, .. } => {
                    state
                        .dc_cylinder2
                        .push((index, DcCylinder2State::new(scale, rng)));
                }
                VariationKind::DcDModulus(_) => {
                    state.dc_dmodulus_old_color.push((index, 0.5));
                }
                VariationKind::RadialBlur { .. } => {
                    state.radial_blur.push((index, BlurState::new(rng)));
                }
                VariationKind::PreBlur => state.pre_blur.push((index, BlurState::new(rng))),
                VariationKind::PostPointCrop { .. } => {
                    state.point_crop_previous.push((index, [0.0; 4]));
                }
                VariationKind::PostSmartCrop(_) => {
                    state.smart_crop_previous.push((index, [0.0; 4]));
                }
                VariationKind::PreBlur3D => state.pre_blur3d.push((index, BlurState::new(rng))),
                VariationKind::PostPointSymmetry { order, .. } => {
                    let order = order.max(1);
                    let da = std::f64::consts::TAU / order as f64;
                    let mut angle = 0.0;
                    let table = (0..order)
                        .map(|_| {
                            let trig = [crate::fast_sin::sin(angle), crate::fast_sin::cos(angle)];
                            angle += da;
                            trig
                        })
                        .collect();
                    state.post_point_symmetry.push((index, table));
                }
                VariationKind::BrownianJs {
                    level,
                    variation,
                    seed,
                    ..
                } => {
                    state
                        .brownian_js
                        .push((index, BrownianCanvas::new(level, variation, seed)));
                }
                VariationKind::TruchetAE(_) => {
                    state.truchet_ae.push((index, [0.0; 4]));
                }
                VariationKind::Grid3DWf(g) | VariationKind::PostGrid3DWf(g) if g.has_spread() => {
                    state
                        .grid3d_wf
                        .push((index, cluster_o4_p2::Grid3DWfState::new(g)));
                }
                VariationKind::Scrambly {
                    l,
                    seed,
                    byrows,
                    cellsize,
                } => {
                    state.scrambly.push((
                        index,
                        cluster_o4_p2::ScramblyTable::try_new(l, seed, byrows, cellsize)?,
                    ));
                }
                VariationKind::ObjMeshWf { .. } => {
                    state
                        .obj_meshes
                        .push((index, crate::obj_mesh::ObjMesh::create_default()));
                }
                VariationKind::ObjMeshPrimitiveWf {
                    primitive,
                    subdiv_level,
                    subdiv_smooth_passes,
                    subdiv_smooth_lambda,
                    subdiv_smooth_mu,
                    ..
                } => {
                    let mesh = crate::obj_mesh::ObjMesh::from_primitive_cancellable(
                        primitive,
                        crate::obj_mesh::SubdivParams {
                            level: subdiv_level,
                            smooth_passes: subdiv_smooth_passes,
                            lambda: subdiv_smooth_lambda,
                            mu: subdiv_smooth_mu,
                            max_faces: crate::obj_mesh::MAX_SUBDIV_FACES,
                        },
                        cancelled,
                    )?;
                    state.obj_meshes.push((index, mesh));
                }
                VariationKind::ParPlot2dWf {
                    x_formula,
                    y_formula,
                    z_formula,
                    ..
                } => {
                    let count = transform.plot_formulas.len();
                    if x_formula >= count || y_formula >= count || z_formula >= count {
                        return Err("invalid parplot2d_wf formula index".into());
                    }
                }
                VariationKind::PolarPlot3dWf {
                    formula: Some(idx), ..
                }
                | VariationKind::YPlot3dWf {
                    formula: Some(idx), ..
                } if idx >= transform.plot_formulas.len() => {
                    return Err("invalid plot formula index".into());
                }
                VariationKind::Crackle {
                    cellsize,
                    distort,
                    z,
                    ..
                }
                | VariationKind::DcCrackleWf {
                    cellsize,
                    distort,
                    z,
                    ..
                } => {
                    state.crackle.push((
                        index,
                        Box::new(crate::crackle::CrackleCache::new(cellsize, distort, z)),
                    ));
                }
                VariationKind::SubFlameWf { plan, .. }
                | VariationKind::PreSubFlameWf { plan, .. } => {
                    let Some(sub_plan) = transform.subflames.get(plan) else {
                        return Err("invalid subflame_wf plan index".into());
                    };
                    let sub_state = SubFlameState::try_new(sub_plan, rng, cancelled)?;
                    state.subflames.push((index, sub_state));
                }
                VariationKind::RingSubFlame(r) => {
                    let Some(sub_plan) = transform.subflames.get(r.plan) else {
                        return Err("invalid ringsubflame plan index".into());
                    };
                    let sub_state = SubFlameState::try_new(sub_plan, rng, cancelled)?;
                    state.subflames.push((index, sub_state));
                    state.ring_subflame_old.push((index, [0.0; 2]));
                }
                VariationKind::Hexnix3D { .. } => {
                    state
                        .hexnix3d
                        .push((index, cluster_v4_p1_b2::Hexnix3DState::new(rng)));
                }
                VariationKind::PreStabilize { table, .. } => {
                    state.pre_stabilize.push((
                        index,
                        cluster_v4_p1_b2::PreStabilizeState::new(std::sync::Arc::clone(
                            &transform.pre_stabilize_tables[table],
                        )),
                    ));
                }
                VariationKind::Mandelbrot(p) => {
                    state
                        .mandelbrot
                        .push((index, cluster_v3_p3::MandelbrotState::new(p.seed)));
                }
                VariationKind::DcGnarly(_) => {
                    state.dc_gnarly.push((index, BlurState::new(rng)));
                }
                VariationKind::DcKaleidotile(_) => {
                    state.dc_kaleidotile_old_color.push((index, 0.5));
                }
                VariationKind::Curliecue2 { seed } => {
                    state
                        .curliecue2
                        .push((index, cluster_v3_p3::Curliecue2State::new(seed)));
                }
                _ => {}
            }
        }
        Ok(state)
    }

    fn reinit(
        &mut self,
        transform: &Transform,
        rng: &mut Marsaglia,
        fresh_subflame: bool,
        cancelled: &impl Fn() -> bool,
    ) {
        if fresh_subflame {
            for (_, prev) in &mut self.point_crop_previous {
                *prev = [0.0; 4];
            }
        }
        for (index, variation) in transform.variations.iter().enumerate() {
            match variation.kind {
                VariationKind::NBlur {
                    edges,
                    stripes,
                    ratio_stripes,
                    highlight,
                    linear,
                    ..
                } => {
                    if let Some(geom) = slot_get_mut(&mut self.nblur, index) {
                        let effective_stripes = if fresh_subflame {
                            stripes
                        } else {
                            stripes.abs()
                        };
                        *geom = NBlurGeometry::new(
                            edges,
                            effective_stripes,
                            ratio_stripes,
                            highlight,
                            linear,
                        );
                    }
                }
                VariationKind::Blur3D => {
                    if let Some(st) = slot_get_mut(&mut self.blur3d, index) {
                        *st = BlurState::new(rng);
                    }
                }
                VariationKind::ExBlur(_) => {
                    if let Some(st) = slot_get_mut(&mut self.exblur, index) {
                        *st = BlurState::new(rng);
                    }
                }
                VariationKind::DcCylinder2 { scale, .. }
                | VariationKind::DcCylinder { scale, .. } => {
                    if let Some(st) = slot_get_mut(&mut self.dc_cylinder2, index) {
                        *st = DcCylinder2State::new(scale, rng);
                    }
                }
                VariationKind::DcDModulus(_) => {
                    if let Some(old) = slot_get_mut(&mut self.dc_dmodulus_old_color, index) {
                        *old = 0.5;
                    }
                }
                VariationKind::Mandelbrot(p) => {
                    if let Some(st) = slot_get_mut(&mut self.mandelbrot, index) {
                        *st = cluster_v3_p3::MandelbrotState::new(p.seed);
                    }
                }
                VariationKind::DcGnarly(_) => {
                    if let Some(st) = slot_get_mut(&mut self.dc_gnarly, index) {
                        *st = BlurState::new(rng);
                    }
                }
                VariationKind::DcKaleidotile(_) => {
                    if let Some(old) = slot_get_mut(&mut self.dc_kaleidotile_old_color, index) {
                        *old = 0.5;
                    }
                }
                VariationKind::Curliecue2 { seed } => {
                    if let Some(st) = slot_get_mut(&mut self.curliecue2, index) {
                        *st = cluster_v3_p3::Curliecue2State::new(seed);
                    }
                }
                VariationKind::RadialBlur { .. } => {
                    if let Some(st) = slot_get_mut(&mut self.radial_blur, index) {
                        *st = BlurState::new(rng);
                    }
                }
                VariationKind::PreBlur => {
                    if let Some(st) = slot_get_mut(&mut self.pre_blur, index) {
                        *st = BlurState::new(rng);
                    }
                }
                VariationKind::PreBlur3D => {
                    if let Some(st) = slot_get_mut(&mut self.pre_blur3d, index) {
                        *st = BlurState::new(rng);
                    }
                }
                VariationKind::BrownianJs { .. } if fresh_subflame => {
                    if let Some(canvas) = slot_get_mut(&mut self.brownian_js, index) {
                        canvas.next_segment = 0;
                    }
                }
                VariationKind::TruchetAE(_) if fresh_subflame => {
                    if let Some(st) = slot_get_mut(&mut self.truchet_ae, index) {
                        *st = [0.0; 4];
                    }
                }
                VariationKind::PostSmartCrop(_) => {
                    if let Some(st) = slot_get_mut(&mut self.smart_crop_previous, index) {
                        *st = [0.0; 4];
                    }
                }
                VariationKind::SubFlameWf { plan, .. }
                | VariationKind::PreSubFlameWf { plan, .. } => {
                    if let Some(sub) = slot_get_mut(&mut self.subflames, index) {
                        if fresh_subflame {
                            sub.reset_fresh(&transform.subflames[plan], rng, cancelled);
                        } else {
                            sub.reinit_from_init(&transform.subflames[plan], rng, cancelled);
                        }
                    }
                }
                VariationKind::RingSubFlame(r) => {
                    if let Some(sub) = slot_get_mut(&mut self.subflames, index) {
                        if fresh_subflame {
                            sub.reset_fresh(&transform.subflames[r.plan], rng, cancelled);
                            if let Some(old) = slot_get_mut(&mut self.ring_subflame_old, index) {
                                *old = [0.0; 2];
                            }
                        } else {
                            sub.reinit_from_init(&transform.subflames[r.plan], rng, cancelled);
                        }
                    }
                }
                VariationKind::Hexnix3D { .. } => {
                    if let Some(st) = slot_get_mut(&mut self.hexnix3d, index) {
                        *st = cluster_v4_p1_b2::Hexnix3DState::new(rng);
                    }
                }
                VariationKind::PreStabilize { .. } => {
                    if let Some(st) = slot_get_mut(&mut self.pre_stabilize, index) {
                        st.reset();
                    }
                }
                _ => {}
            }
        }
    }
}

// Classify against the scene borrowed by the orbit, not at parse time:
// callers can still change its public coefficients before creating a sampler.
#[derive(Clone, Copy, Default)]
enum AffinePath {
    #[default]
    Identity,
    Xy,
    Full([bool; 3]),
}

impl AffinePath {
    fn new(planes: [&[f64; 6]; 3]) -> Self {
        let active = planes.map(|plane| {
            plane
                .iter()
                .zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
                .any(|(v, id)| (v - id).abs() > 1.0e-8)
        });
        match active {
            [false, false, false] => Self::Identity,
            [true, false, false] => Self::Xy,
            _ => Self::Full(active),
        }
    }

    #[inline]
    fn apply(self, [mut x, mut y, mut z]: [f64; 3], [xy, yz, zx]: [&[f64; 6]; 3]) -> [f64; 3] {
        let pair = |u, v, &[a, b, c, d, _, _]: &[f64; 6]| [a * u + c * v, b * u + d * v];
        match self {
            Self::Identity => [x, y, z],
            Self::Xy => {
                let [x, y] = pair(x, y, xy);
                [x + xy[4], y + xy[5], z]
            }
            Self::Full([has_xy, has_yz, has_zx]) => {
                if has_xy {
                    [x, y] = pair(x, y, xy);
                }
                if has_yz {
                    [y, z] = pair(y, z, yz);
                }
                if has_zx {
                    [x, z] = pair(x, z, zx);
                }
                // The full path includes every translation, even from inactive planes.
                [x + xy[4] + zx[4], y + xy[5] + yz[4], z + yz[5] + zx[5]]
            }
        }
    }
}

const CAMERA_EPSILON: f64 = 1.0e-8;

// FlameRendererView's camera matrix, grouped
// by output coordinate to match Java's dot products.
fn camera_matrix(scene: &Scene, [yaw, bank]: [f64; 2]) -> Option<[[f64; 3]; 3]> {
    let [x, y, z] = scene.camera_position;
    if scene.dof.is_none()
        && ![scene.pitch_degrees, yaw, bank, scene.perspective, x, y, z]
            .iter()
            .any(|v| v.abs() > CAMERA_EPSILON)
    {
        return None;
    }
    Some(crate::camera_matrix::matrix(
        scene.pitch_degrees,
        yaw,
        scene.roll_degrees,
        bank,
    ))
}

pub struct Sampler<'a> {
    orbit: Orbit<'a>,
    rng: Marsaglia,
    view: View,
}

impl<'a> Sampler<'a> {
    /// Trace the first layer by itself. Use a render request for multilayer scheduling.
    pub fn new(scene: &'a Scene, width: usize, height: usize) -> Self {
        let mut rng = Marsaglia::seeded(PREVIEW_SEED);
        let mut orbit = Orbit::new(&scene.layers[0], &mut rng, scene.preserve_z, &|| false)
            .expect("valid sampler orbit");
        orbit.warm_up(&mut rng);
        Self {
            orbit,
            rng,
            view: View::new(
                scene,
                [width, height],
                [width * scene.oversample, height * scene.oversample],
                0,
                pixels_per_unit(scene, width, height),
                Antialias::default(),
                [scene.yaw_degrees, scene.bank_degrees],
            ),
        }
    }

    pub fn step(&mut self) -> Sample {
        self.orbit.step(&self.view, &mut self.rng)
    }

    /// Map a world-space point to the sample raster without modifying the orbit.
    pub fn project_pixel(&self, point: [f64; 3]) -> Option<[usize; 2]> {
        self.view
            .project(point, None, &|| false)
            .and_then(|p| self.view.raster_pixel(p, [0.0; 2]))
    }
}

struct Orbit<'a> {
    layer: &'a Layer,
    preserve_z: bool,
    state: Point,
    variations: Vec<VariationState>,
    final_variations: Vec<VariationState>,
    tables: Vec<Option<[usize; TABLE_SIZE]>>,
    previous: usize,
    null_transitions: usize,
    abort_error: Option<&'static str>,
}

impl<'a> Orbit<'a> {
    fn new(
        layer: &'a Layer,
        rng: &mut Marsaglia,
        preserve_z: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        let mut initialize = |transforms: &[Transform]| -> Result<Vec<VariationState>, String> {
            transforms
                .iter()
                .map(|t| VariationState::try_new(t, rng, cancelled))
                .collect()
        };
        let variations = initialize(&layer.transforms)?;
        let final_variations = initialize(&layer.final_transforms)?;
        let tables = layer
            .transforms
            .iter()
            .map(|from| table(&layer.transforms, from.chaos.as_deref()))
            .collect();
        Ok(Self {
            layer,
            preserve_z,
            state: Point {
                hidden: false,
                palette_color: None,
                direct_palette_index: None,
                direct_rgb: None,
                rgb_color: false,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                color: 0.0,
                material: 0.0,
                color_mods: [0.0; 4],
            },
            variations,
            final_variations,
            tables,
            previous: 0,
            null_transitions: 0,
            abort_error: None,
        })
    }

    fn warm_up(&mut self, rng: &mut Marsaglia) {
        self.warm_up_cancellable(rng, &|| false);
    }

    fn warm_up_cancellable(&mut self, rng: &mut Marsaglia, cancelled: &impl Fn() -> bool) {
        let mut state = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: 2.0 * rng.next() - 1.0,
            y: 2.0 * rng.next() - 1.0,
            z: 0.0,
            color: rng.next(),
            material: rng.next(),
            color_mods: [0.0; 4],
        };
        let mut previous = 0;
        state.apply_inner(
            &self.layer.transforms[0],
            rng,
            &mut self.variations[0],
            self.preserve_z,
            cancelled,
        );
        if let Some(err) = self.variations[0].abort_error {
            self.abort_error = Some(err);
            return;
        }
        for _ in 0..=42 {
            if cancelled() {
                break;
            }
            let Some(index) = select(rng, self.tables[previous].as_ref()) else {
                previous = 0;
                break;
            };
            previous = index;
            state.apply_inner(
                &self.layer.transforms[index],
                rng,
                &mut self.variations[index],
                self.preserve_z,
                cancelled,
            );
            if let Some(err) = self.variations[index].abort_error {
                self.abort_error = Some(err);
                return;
            }
        }
        self.state = state;
        self.previous = previous;
    }

    fn advance_cancellable(
        &mut self,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> (usize, Option<Point>) {
        let Some(transform) = select(rng, self.tables[self.previous].as_ref()) else {
            // Null selection raises an iteration error in Java, which immediately re-fuses.
            self.null_transitions += 1;
            self.warm_up_cancellable(rng, cancelled);
            return (self.previous, None);
        };
        self.previous = transform;
        self.state.apply_inner(
            &self.layer.transforms[transform],
            rng,
            &mut self.variations[transform],
            self.preserve_z,
            cancelled,
        );
        if let Some(err) = self.variations[transform].abort_error {
            self.abort_error = Some(err);
            return (transform, None);
        }
        if self.layer.max_subflame_fanout > 1 && cancelled() {
            return (transform, None);
        }
        // The orbit advances even when this sample is not drawn. Only a
        // stochastic draw consumes RNG here, before finals and projection.
        let draw = match self.layer.transforms[transform].draw_mode {
            DrawMode::Normal => true,
            DrawMode::Hidden => false,
            DrawMode::Stochastic(opacity) => rng.next() <= opacity,
        };
        let plot = draw.then(|| {
            let mut plot = self.state;
            for (final_xform, state) in self
                .layer
                .final_transforms
                .iter()
                .zip(&mut self.final_variations)
            {
                if cancelled() {
                    break;
                }
                plot.apply_inner(final_xform, rng, state, self.preserve_z, cancelled);
                if let Some(err) = state.abort_error {
                    self.abort_error = Some(err);
                    break;
                }
            }
            plot
        });
        (transform, plot)
    }

    fn step(&mut self, view: &View, rng: &mut Marsaglia) -> Sample {
        self.step_cancellable(view, rng, &|| false)
    }

    fn step_cancellable(
        &mut self,
        view: &View,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> Sample {
        self.step_cancellable_with_project(view, rng, true, cancelled)
    }

    fn step_cancellable_with_project(
        &mut self,
        view: &View,
        rng: &mut Marsaglia,
        project_base: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Sample {
        let (transform, plot) = self.advance_cancellable(rng, cancelled);
        let palette_color = plot.map_or(self.state.palette_color, |p| p.palette_color);
        let direct_palette_index =
            plot.map_or(self.state.direct_palette_index, |p| p.direct_palette_index);
        let direct_rgb = plot.map_or(self.state.direct_rgb, |p| p.direct_rgb);
        let plot_position = plot.filter(|p| !p.hidden).map(|p| [p.x, p.y, p.z]);
        let pixel = if project_base {
            plot_position.and_then(|p| view.plot_pixel(p, rng, cancelled))
        } else {
            None
        };
        Sample {
            transform,
            point: [self.state.x, self.state.y],
            z: self.state.z,
            color: self.state.color,
            palette_index: direct_palette_index.or_else(|| {
                palette_color
                    .filter(|_| !self.layer.smooth_gradient)
                    .map(palette_index)
            }),
            direct_palette_index,
            palette_color,
            direct_rgb,
            pixel,
            plot_position,
            color_mods: self.state.color_mods,
        }
    }
}

enum ViewDofShape {
    Bubble,
    Rect {
        width: f64,
    },
    Cloverleaf,
    SineBlur {
        power: f64,
    },
    NBlur {
        edges: i32,
        ratio_stripes: f64,
        hole: f64,
        circle: bool,
        geometry: Box<NBlurGeometry>,
    },
}

struct ViewDof {
    amount_10: f64,
    scale: f64,
    rotate: f64,
    sin_rot: f64,
    cos_rot: f64,
    fade_random: bool,
    focus: crate::scene::CameraDofFocus,
    shape: ViewDofShape,
}

impl ViewDof {
    fn from_scene(dof: crate::scene::CameraDof) -> Self {
        let rad = dof.rotate * std::f64::consts::TAU / 360.0;
        let shape = match dof.shape {
            crate::scene::CameraDofShape::Bubble => ViewDofShape::Bubble,
            crate::scene::CameraDofShape::Rect { width } => ViewDofShape::Rect { width },
            crate::scene::CameraDofShape::Cloverleaf => ViewDofShape::Cloverleaf,
            crate::scene::CameraDofShape::SineBlur { power } => ViewDofShape::SineBlur { power },
            crate::scene::CameraDofShape::NBlur {
                edges,
                stripes,
                ratio_stripes,
                hole,
                circle,
            } => {
                let highlight = if circle { 0.1 } else { 1.0 };
                let geometry = Box::new(NBlurGeometry::new(
                    edges,
                    stripes,
                    ratio_stripes,
                    highlight,
                    true,
                ));
                ViewDofShape::NBlur {
                    edges,
                    ratio_stripes,
                    hole,
                    circle,
                    geometry,
                }
            }
        };
        Self {
            amount_10: dof.amount_10,
            scale: dof.scale,
            rotate: dof.rotate,
            sin_rot: crate::fast_sin::sin(rad),
            cos_rot: crate::fast_sin::cos(rad),
            fade_random: dof.fade_random,
            focus: dof.focus,
            shape,
        }
    }

    fn do_fade(&self, rng: &mut Marsaglia) -> f64 {
        if self.fade_random {
            rng.next()
        } else {
            1.0
        }
    }

    fn rotate_point(&self, src: [f64; 2], dest: &mut [f64; 2]) {
        if self.rotate.abs() > CAMERA_EPSILON {
            let dx = dest[0] - src[0];
            let dy = dest[1] - src[1];
            dest[0] = src[0] + (dx * self.cos_rot - dy * self.sin_rot);
            dest[1] = src[1] + (dx * self.sin_rot + dy * self.cos_rot);
        }
    }

    fn apply(
        &self,
        [cx, cy, cz]: [f64; 3],
        depth: f64,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[f64; 2], &'static str> {
        let dof_dist = match self.focus {
            crate::scene::CameraDofFocus::Legacy { cam_z } => {
                let zdist = cam_z - cz;
                (zdist > 0.0).then_some(zdist)
            }
            crate::scene::CameraDofFocus::New {
                center: [fx, fy, fz],
                area,
                exponent,
            } => {
                let (dx, dy, dz) = (cx - fx, cy - fy, cz - fz);
                let d2 = dx * dx + dy * dy + dz * dz;
                let dist = if exponent == 2.0 {
                    #[cfg(all(
                        any(target_os = "linux", target_os = "windows"),
                        target_arch = "x86_64"
                    ))]
                    {
                        crate::java_half_power::half_power(d2)
                    }
                    #[cfg(not(all(
                        any(target_os = "linux", target_os = "windows"),
                        target_arch = "x86_64"
                    )))]
                    {
                        crate::java_half_power::java_pow(d2, 0.5)
                    }
                } else {
                    crate::java_half_power::java_pow(d2, 1.0 / exponent)
                };
                let fade = area / 2.25;
                let area_minus_fade = area - fade;
                if dist > area {
                    Some(dist)
                } else if dist > area_minus_fade {
                    let t = ((dist - area_minus_fade) / fade).clamp(0.0, 1.0);
                    let scl = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
                    Some(scl * dist)
                } else {
                    None
                }
            }
        };
        let Some(dist) = dof_dist else {
            return Ok([cx / depth, cy / depth]);
        };
        match &self.shape {
            ViewDofShape::Bubble => {
                let dr = self.do_fade(rng) * self.amount_10 * dist * self.scale;
                let a = 2.0 * std::f64::consts::PI * rng.next();
                let dsina = crate::fast_sin::sin(a);
                let dcosa = crate::fast_sin::cos(a);
                Ok([(cx + dr * dcosa) / depth, (cy + dr * dsina) / depth])
            }
            ViewDofShape::Rect { width } => {
                let dr = self.amount_10 * dist * self.scale * self.do_fade(rng);
                let dx_raw = cx + dr * (rng.next() - 0.5);
                let dy_raw = cy + dr * (rng.next() - 0.5);
                let mut pt = [cx + (dx_raw - cx) * width, dy_raw];
                self.rotate_point([cx, cy], &mut pt);
                Ok([pt[0] / depth, pt[1] / depth])
            }
            ViewDofShape::Cloverleaf => {
                let fade = self.do_fade(rng);
                let dr = (self.amount_10 * dist * self.scale * self.do_fade(rng)).abs();
                let sx = (1.0 - 2.0 * rng.next()) * fade;
                let sy = (1.0 - 2.0 * rng.next()) * fade;
                let a = crate::fast_atan::atan2(sx, sy);
                let mut r = crate::fast_sin::sin(2.0 * a) + 0.25 * crate::fast_sin::sin(6.0 * a);
                if 1.0 > rng.next() {
                    r *= rng.next();
                }
                let mut pt = [
                    cx + dr * (crate::fast_sin::sin(a) * r),
                    cy + dr * (crate::fast_sin::cos(a) * r),
                ];
                self.rotate_point([cx, cy], &mut pt);
                Ok([pt[0] / depth, pt[1] / depth])
            }
            ViewDofShape::SineBlur { power } => {
                let dr = self.amount_10 * dist * self.scale * self.do_fade(rng);
                let power = power.max(0.0);
                let ang = rng.next() * std::f64::consts::TAU;
                let r = dr
                    * if power == 1.0 {
                        crate::fast_ejulia::acos(rng.next() * 2.0 - 1.0) / std::f64::consts::PI
                    } else {
                        crate::fast_ejulia::acos(
                            crate::fast_ejulia::exp(crate::java_log::log(rng.next()) * power) * 2.0
                                - 1.0,
                        ) / std::f64::consts::PI
                    };
                let s = crate::fast_sin::sin(ang);
                let c = crate::fast_sin::cos(ang);
                Ok([(cx + r * c) / depth, (cy + r * s) / depth])
            }
            ViewDofShape::NBlur {
                edges,
                ratio_stripes,
                hole,
                circle,
                geometry,
            } => {
                let dr = self.amount_10 * dist * self.scale * self.do_fade(rng);
                let amount = dr / geometry.width;
                let [nx, ny] = geometry.sample(
                    rng,
                    *edges,
                    *ratio_stripes,
                    *hole,
                    *circle,
                    true,
                    false,
                    cancelled,
                )?;
                let mut pt = [cx + amount * nx, cy + amount * ny];
                self.rotate_point([cx, cy], &mut pt);
                Ok([pt[0] / depth, pt[1] / depth])
            }
        }
    }
}

struct View {
    perspective: f64,
    camera_position: [f64; 3],
    dof: Option<ViewDof>,
    size: [usize; 2],
    projection_offset: [f64; 2],
    camera_matrix: Option<[[f64; 3]; 3]>,
    sin_roll: f64,
    cos_roll: f64,
    span: [f64; 2],
    scale: [f64; 2],
    antialias: Antialias,
}

impl View {
    fn new(
        scene: &Scene,
        image: [usize; 2],
        size: [usize; 2],
        border: usize,
        ppu: f64,
        antialias: Antialias,
        yaw_bank: [f64; 2],
    ) -> Self {
        let border_units = border as f64 / ppu;
        let corner: [f64; 2] =
            std::array::from_fn(|i| scene.center[i] - image[i] as f64 / ppu / 2.0);
        let origin = corner.map(|c| c - border_units);
        let span =
            std::array::from_fn(|i| corner[i] + image[i] as f64 / ppu + border_units - origin[i]);
        let scale = std::array::from_fn(|i| size[i] as f64 / span[i]);
        let camera_matrix = camera_matrix(scene, yaw_bank);
        let (sin_roll, cos_roll, projection_offset) = if camera_matrix.is_some() {
            (0.0, 1.0, origin.map(|v| -v))
        } else {
            let angle = -std::f64::consts::PI * scene.roll_degrees / 180.0;
            let sin = crate::fast_sin::sin(angle);
            let cos = crate::fast_sin::cos(angle);
            let [cx, cy] = scene.center;
            (
                sin,
                cos,
                [
                    cx * (1.0 - cos) - cy * sin - origin[0],
                    cy * (1.0 - cos) + cx * sin - origin[1],
                ],
            )
        };
        Self {
            perspective: scene.perspective,
            camera_position: scene.camera_position,
            dof: scene.dof.map(ViewDof::from_scene),
            size,
            projection_offset,
            camera_matrix,
            sin_roll,
            cos_roll,
            span,
            scale,
            antialias,
        }
    }

    fn project(
        &self,
        [x, y, z]: [f64; 3],
        rng: Option<&mut Marsaglia>,
        cancelled: &impl Fn() -> bool,
    ) -> Option<[f64; 2]> {
        let [px, py] = if let Some(matrix) = self.camera_matrix {
            let [cx, cy, cz] = matrix.map(|[a, b, c]| a * x + b * y + c * z);
            let [tx, ty, tz] = self.camera_position;
            let (cx, cy, cz) = (cx + tx, cy + ty, cz + tz);
            let depth = 1.0 - self.perspective * cz + tz;
            if depth < CAMERA_EPSILON {
                return None;
            }
            if let (Some(dof), Some(rng)) = (&self.dof, rng) {
                dof.apply([cx, cy, cz], depth, rng, cancelled).ok()?
            } else {
                [cx / depth, cy / depth]
            }
        } else {
            [x, y]
        };
        if px.is_nan() || py.is_nan() || z.is_nan() {
            return None;
        }
        let projected = [
            px * self.cos_roll + py * self.sin_roll + self.projection_offset[0],
            py * self.cos_roll - px * self.sin_roll + self.projection_offset[1],
        ];
        // Match Java FlameRendererView: reject only strict < 0 or > span (after q.isNaN()).
        (0..2)
            .all(|i| !(projected[i] < 0.0 || projected[i] > self.span[i]))
            .then_some(projected)
    }

    fn plot_pixel(
        &self,
        point: [f64; 3],
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> Option<[usize; 2]> {
        let projected = self.project(point, Some(rng), cancelled)?;
        self.raster_pixel(projected, self.antialias.jitter(rng))
    }

    fn raster_pixel(&self, projected: [f64; 2], jitter: [f64; 2]) -> Option<[usize; 2]> {
        let pixel: [i32; 2] =
            std::array::from_fn(|i| (self.scale[i] * projected[i] + jitter[i] + 0.5) as i32);
        (0..2)
            .all(|i| pixel[i] >= 0 && (pixel[i] as usize) < self.size[i])
            .then(|| pixel.map(|v| v as usize))
    }
}

pub struct Sample {
    pub transform: usize,
    pub point: [f64; 2],
    pub z: f64,
    pub color: f64,
    /// Discrete palette entry; absent before the first diffusion lookup or on smooth layers.
    pub palette_index: Option<usize>,
    direct_palette_index: Option<usize>,
    palette_color: Option<f64>,
    direct_rgb: Option<[f64; 3]>,
    pub pixel: Option<[usize; 2]>,
    plot_position: Option<[f64; 3]>,
    color_mods: [f64; 4],
}

fn select(rng: &mut Marsaglia, table: Option<&[usize; TABLE_SIZE]>) -> Option<usize> {
    let slot = ((rng.next() * TABLE_SIZE as f64) as usize).min(TABLE_SIZE - 1);
    table.map(|row| row[slot])
}

fn pixels_per_unit(scene: &Scene, w: usize, h: usize) -> f64 {
    let scale = (w as f64 / scene.width as f64 + h as f64 / scene.height as f64) / 2.0;
    scene.ppu * scene.zoom * scale
}

#[derive(Default, Clone, Copy)]
pub struct Bin {
    pub count: u32,
    pub rgb: [f32; 3],
}
impl Bin {
    pub fn add(&mut self, color: [u8; 3]) {
        self.add_weighted(color.map(raster_channel), 1.0);
    }

    fn add_weighted(&mut self, color: [f64; 3], weight: f64) {
        self.count += 1;
        for (sum, channel) in self.rgb.iter_mut().zip(color) {
            *sum += (channel * weight) as f32;
        }
    }
}

fn palette_index(color: f64) -> usize {
    ((color * 254.0 + 0.5) as usize).min(255)
}

fn raster_channel(channel: u8) -> f64 {
    f64::from(channel) * (200.0 / 256.0)
}

fn mapped_color(map: &crate::scene::FallbackGradientMap, sample: &Sample) -> [f64; 3] {
    let uv: [f64; 2] = std::array::from_fn(|i| {
        let v = sample.point[i];
        let color = sample.color;
        let f =
            ((v * (1.0 - map.local_scale) + v * map.local_scale * color + map.local_add * color)
                * map.scale[i]
                + map.offset[i])
                .abs();
        let image = (f * 254.0) % 254.0;
        if (f as i32) % 2 != 0 {
            254.0 - image
        } else {
            image
        }
    });
    let [x, y] = uv.map(|v| v as i32);
    let [tx, ty] = uv.map(f64::fract);
    let lerp = |a, b, t| a + (b - a) * t;
    std::array::from_fn(|c| {
        let ramp = |a: i32, b: i32, i: i32| match i {
            255 => b,
            _ => a + ((i * (((b - a) << 10) / 255)) >> 10),
        };
        let texel = |x, y| {
            let left = ramp([255, 0, 0][c], [0, 255, 255][c], y);
            let right = ramp([255, 255, 0][c], [0, 0, 255][c], y);
            f64::from(ramp(left, right, x))
        };
        lerp(
            lerp(texel(x, y), texel(x + 1, y), tx),
            lerp(texel(x, y + 1), texel(x + 1, y + 1), tx),
            ty,
        )
    })
}

fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else {
        b
    }
}

fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else {
        b
    }
}

fn apply_mod_hue([r, g, b]: [f64; 3], mod_hue: f64) -> [f64; 3] {
    const EPSILON: f64 = 1.0e-8;
    let red = (r / 255.0).clamp(0.0, 1.0);
    let green = (g / 255.0).clamp(0.0, 1.0);
    let blue = (b / 255.0).clamp(0.0, 1.0);
    let max = java_max(red, java_max(green, blue));
    let min = java_min(red, java_min(green, blue));
    let luminosity = (min + max) / 2.0;
    let mut hue = 1.0;
    let mut saturation = 0.0;
    if luminosity.abs() > EPSILON {
        saturation = max - min;
        if saturation.abs() > EPSILON {
            let delta = saturation;
            saturation = delta
                / if luminosity <= 0.5 {
                    min + max
                } else {
                    2.0 - max - min
                };
            hue = if (red - max).abs() < EPSILON {
                if green == min {
                    5.0 + (max - blue) / delta
                } else {
                    1.0 - (max - green) / delta
                }
            } else if (green - max).abs() < EPSILON {
                if blue == min {
                    1.0 + (max - red) / delta
                } else {
                    3.0 - (max - blue) / delta
                }
            } else if red == min {
                3.0 + (max - green) / delta
            } else {
                5.0 - (max - red) / delta
            };
            hue /= 6.0;
        }
    }
    let h = (hue + mod_hue).clamp(0.0, 1.0);
    let s = saturation.clamp(0.0, 1.0);
    let l = luminosity.clamp(0.0, 1.0);
    let v = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let rgb = if v <= 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        let h = (h * 6.0).clamp(0.0, 6.0);
        let sector = h as i32;
        let y = l + l - v;
        let frac = h - f64::from(sector);
        let x = y + (v - y) * frac;
        let z = v - (v - y) * frac;
        match sector {
            0 => [v, x, y],
            1 => [z, v, y],
            2 => [y, v, x],
            3 => [y, z, v],
            4 => [x, y, v],
            5 => [v, y, z],
            _ => [v, x, y],
        }
    };
    rgb.map(|c| {
        let res = (c * 255.0 + 0.5) as i32;
        f64::from(res.clamp(0, 255))
    })
}

fn transform_plot_color(
    [mut r, mut g, mut b]: [f64; 3],
    [mod_gamma, mod_contrast, mod_saturation, mod_hue]: [f64; 4],
) -> [f64; 3] {
    const EPSILON: f64 = 1.0e-8;
    if mod_gamma.abs() > EPSILON {
        let gamma = 4.2 / (4.2 - mod_gamma);
        let alpha = r * 0.299 + g * 0.588 + b * 0.113;
        if alpha > EPSILON {
            let mod_alpha = crate::java_half_power::java_pow(alpha, gamma);
            r *= mod_alpha / alpha;
            g *= mod_alpha / alpha;
            b *= mod_alpha / alpha;
        }
    }
    if mod_contrast.abs() > EPSILON {
        let gamma = 1.2 / (1.2 - mod_contrast * 0.5);
        r = (r - 127.5) * gamma + 127.5;
        g = (g - 127.5) * gamma + 127.5;
        b = (b - 127.5) * gamma + 127.5;
    }
    if mod_saturation.abs() > EPSILON {
        let avg = r * 0.299 + g * 0.588 + b * 0.113;
        r += (r - avg) * mod_saturation;
        g += (g - avg) * mod_saturation;
        b += (b - avg) * mod_saturation;
    }
    if mod_hue.abs() > EPSILON {
        [r, g, b] = apply_mod_hue([r, g, b], mod_hue);
    }
    [r, g, b]
}

fn plotted_color(layer: &Layer, sample: &Sample) -> [f64; 3] {
    if let Some(rgb) = sample.direct_rgb {
        return rgb;
    }
    if let Some(i) = sample.direct_palette_index {
        return layer.palette[i].map(raster_channel);
    }
    if let Some(map) = &layer.fallback_gradient_map {
        return mapped_color(map, sample);
    }
    if let Some(i) = sample.palette_index {
        return layer.palette[i].map(raster_channel);
    }
    let Some(color) = sample.palette_color else {
        return [0.0; 3];
    };
    smooth_palette_rgb(&layer.palette, color)
}

fn flush_layer(raster: &mut [Bin], buffer: &mut Vec<(usize, [f64; 3])>, weight: f64) {
    for (index, color) in buffer.drain(..) {
        raster[index].add_weighted(color, weight);
    }
}

pub use crate::antialias::Antialias;

enum SymmetryPlan {
    Point {
        center: [f64; 2],
        rotations: Vec<[f64; 2]>,
    },
    Axis {
        y_axis: bool,
        center: [f64; 2],
        halve_dist: f64,
        do_rotate: bool,
        sina: f64,
        cosa: f64,
    },
}

/// Explicit inputs for a single-worker CPU still render.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct RenderRequest {
    pub width: usize,
    pub height: usize,
    pub quality: usize,
    /// JWildfire Marsaglia seed; only the low 16 bits affect initialization.
    /// A zero low word intentionally gives Java's all-zero stream.
    pub seed: i64,
    /// Set explicitly by `new` (off) or initialized from the document by `from_scene`.
    pub antialias: Antialias,
}

impl RenderRequest {
    pub fn new(width: usize, height: usize, quality: usize, seed: i64) -> Self {
        Self {
            width,
            height,
            quality,
            seed,
            antialias: Antialias::default(),
        }
    }

    /// Start with the document’s projection antialias settings.
    pub fn from_scene(
        scene: &Scene,
        width: usize,
        height: usize,
        quality: usize,
        seed: i64,
    ) -> Self {
        Self {
            antialias: scene.antialias,
            ..Self::new(width, height, quality, seed)
        }
    }

    /// Validate dimensions and budget without allocating a raster or drawing samples.
    pub fn resolve(self, scene: &Scene) -> Result<ResolvedStill<'_>, String> {
        resolve(scene, self, 200_000_000)
    }
}

/// Inspectable CPU settings, not a serialized format or GPU layout.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StillSettings {
    pub request: RenderRequest,
    pub raster_width: usize,
    pub raster_height: usize,
    pub border: usize,
    pub oversample: usize,
    pub sample_budget: usize,
    pub pixels_per_unit: f64,
    pub filter_radius: f64,
}

/// Resolved inputs borrow the scene immutably; each render starts a new job.
pub struct ResolvedStill<'a> {
    scene: &'a Scene,
    settings: StillSettings,
    filter: Kernel,
}

impl ResolvedStill<'_> {
    pub fn settings(&self) -> StillSettings {
        self.settings
    }

    /// Return row-major RGB8 without encoding or writing a file.
    pub fn render(&self) -> Result<Vec<u8>, String> {
        self.render_with_raster(|_| Ok(()))
    }

    /// Return row-major RGBA8 with the configured backdrop and unassociated alpha.
    pub fn render_rgba(&self) -> Result<Vec<u8>, String> {
        self.render_rgba_with_raster(|_| Ok(()))
    }

    /// Render row-major RGB8, checking for cancellation during sampling and shading.
    /// A cancelled render returns an error, never a partial image.
    pub fn render_cancellable(&self, cancelled: impl Fn() -> bool) -> Result<Vec<u8>, String> {
        self.render_pixels(false, |_| Ok(()), cancelled)
    }

    /// Render row-major RGB8 using `threads` worker threads (`1..=MAX_RENDER_THREADS`).
    /// `threads == 1` is bit-identical to `render()`.
    /// `threads > 1` is bit-identical across repeated runs for any fixed `(seed, threads)`.
    pub fn render_threads(&self, threads: usize) -> Result<Vec<u8>, String> {
        self.render_pixels_threads(false, threads, |_| Ok(()), &|| false)
    }

    /// Render row-major RGBA8 using `threads` worker threads (`1..=MAX_RENDER_THREADS`).
    /// `threads == 1` is bit-identical to `render_rgba()`.
    pub fn render_rgba_threads(&self, threads: usize) -> Result<Vec<u8>, String> {
        self.render_pixels_threads(true, threads, |_| Ok(()), &|| false)
    }

    /// Render row-major RGB8 using `threads` worker threads with cooperative cancellation.
    pub fn render_cancellable_threads(
        &self,
        threads: usize,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<Vec<u8>, String> {
        self.render_pixels_threads(false, threads, |_| Ok(()), cancelled)
    }

    /// Render row-major RGBA8 using `threads` worker threads with cooperative cancellation.
    pub fn render_rgba_cancellable_threads(
        &self,
        threads: usize,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<Vec<u8>, String> {
        self.render_pixels_threads(true, threads, |_| Ok(()), cancelled)
    }

    /// Capture the padded raster before shading using `threads` worker threads.
    #[doc(hidden)]
    pub fn render_with_raster_threads(
        &self,
        threads: usize,
        capture: impl FnOnce(&[Bin]) -> Result<(), String>,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<Vec<u8>, String> {
        self.render_pixels_threads(false, threads, capture, cancelled)
    }

    /// Capture the padded raster before shading for parity diagnostics.
    #[doc(hidden)]
    pub fn render_with_raster(
        &self,
        capture: impl FnOnce(&[Bin]) -> Result<(), String>,
    ) -> Result<Vec<u8>, String> {
        self.render_pixels(false, capture, || false)
    }

    #[doc(hidden)]
    pub fn render_rgba_with_raster(
        &self,
        capture: impl FnOnce(&[Bin]) -> Result<(), String>,
    ) -> Result<Vec<u8>, String> {
        self.render_pixels(true, capture, || false)
    }

    fn build_packet_views(&self) -> Vec<(View, f64)> {
        let StillSettings {
            request:
                RenderRequest {
                    width,
                    height,
                    antialias,
                    ..
                },
            raster_width,
            raster_height,
            border,
            pixels_per_unit,
            ..
        } = self.settings;
        std::iter::once(crate::scene::MotionPacket {
            yaw_bank: [self.scene.yaw_degrees, self.scene.bank_degrees],
            weight_scale: 1.0,
        })
        .chain(self.scene.shutter.iter().copied())
        .map(|packet| {
            (
                View::new(
                    self.scene,
                    [width, height],
                    [raster_width, raster_height],
                    border,
                    pixels_per_unit,
                    antialias,
                    packet.yaw_bank,
                ),
                packet.weight_scale,
            )
        })
        .collect()
    }

    fn build_symmetry(&self) -> Option<SymmetryPlan> {
        self.scene.post_symmetry.map(|sym| match sym {
            PostSymmetry::Point { center, order } => {
                let da = std::f64::consts::TAU / order as f64;
                let mut angle = 0.0;
                let rotations: Vec<_> = (0..order)
                    .map(|_| {
                        let pair = [crate::fast_sin::sin(angle), crate::fast_sin::cos(angle)];
                        angle += da;
                        pair
                    })
                    .collect();
                SymmetryPlan::Point { center, rotations }
            }
            PostSymmetry::Axis {
                y_axis,
                center,
                distance,
                rotation,
            } => {
                let a = rotation * std::f64::consts::TAU / 180.0 / 2.0;
                SymmetryPlan::Axis {
                    y_axis,
                    center,
                    halve_dist: distance / 2.0,
                    do_rotate: a.abs() > 1.0e-8,
                    sina: crate::fast_sin::sin(a),
                    cosa: crate::fast_sin::cos(a),
                }
            }
        })
    }

    fn sample_ordinary_worker(
        &self,
        packet_views: &[(View, f64)],
        symmetry: Option<&SymmetryPlan>,
        seed: i64,
        sample_budget: usize,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<Bin>, String> {
        let StillSettings {
            raster_width,
            raster_height,
            ..
        } = self.settings;
        let mut rng = Marsaglia::seeded(seed);
        // Java refreshes every layer's variation state before the worker warms any orbit.
        let mut orbits: Vec<_> = self
            .scene
            .layers
            .iter()
            .cycle()
            .take(self.scene.layers.len() * packet_views.len())
            .map(|layer| Orbit::new(layer, &mut rng, self.scene.preserve_z, cancelled))
            .collect::<Result<Vec<_>, _>>()?;
        for orbit in &mut orbits {
            orbit.warm_up_cancellable(&mut rng, cancelled);
            if let Some(err) = orbit.abort_error {
                return Err(err.into());
            }
            check_cancelled(cancelled)?;
        }
        let max_fanout = self
            .scene
            .layers
            .iter()
            .map(|l| l.max_subflame_fanout)
            .max()
            .unwrap_or(1)
            .max(1);
        let cancel_stride = (1024 / max_fanout).max(1);
        let mut raster = vec![Bin::default(); raster_width * raster_height];
        let orbits_count = orbits.len();
        if orbits_count == 1
            && symmetry.is_none()
            && max_fanout == 1
            && orbits[0].layer.density >= 1.0
        {
            let orbit = &mut orbits[0];
            let (view, weight_scale) = &packet_views[0];
            let layer = orbit.layer;
            let weight = layer.weight * weight_scale;
            let mut errors = 0;
            let mut next_cancel_check = 0;
            for iteration in 0..sample_budget {
                if iteration >= next_cancel_check {
                    check_cancelled(cancelled)?;
                    next_cancel_check = iteration + cancel_stride;
                }
                if iteration % 1000 == 0 {
                    let Point { x, y, z, .. } = orbit.state;
                    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                        orbit.warm_up_cancellable(&mut rng, cancelled);
                        if let Some(err) = orbit.abort_error {
                            return Err(err.into());
                        }
                        check_cancelled(cancelled)?;
                    }
                }
                let prior_errors = orbit.null_transitions;
                let sample = orbit.step_cancellable_with_project(view, &mut rng, true, cancelled);
                if let Some(err) = orbit.abort_error {
                    return Err(err.into());
                }
                errors += orbit.null_transitions - prior_errors;
                if errors > MAX_ITERATION_ERRORS {
                    break;
                }
                if let Some([x, y]) = sample.pixel {
                    let base = plotted_color(layer, &sample);
                    let color = if sample.color_mods == [0.0; 4] {
                        base
                    } else {
                        transform_plot_color(base, sample.color_mods)
                    };
                    raster[y * raster_width + x].add_weighted(color, weight);
                }
            }
            check_cancelled(cancelled)?;
            return Ok(raster);
        }
        let mut buffers = vec![Vec::new(); orbits_count];
        let mut errors = 0;
        let mut next_cancel_check = 0;
        'render: for iteration in (0..sample_budget).step_by(orbits.len()) {
            if iteration >= next_cancel_check {
                check_cancelled(cancelled)?;
                next_cancel_check = iteration + cancel_stride;
            }
            // Java checks the shared sample counter, not the layer-round count,
            // and finishes every recovery before drawing from any layer.
            if iteration % 1000 == 0 {
                for orbit in &mut orbits {
                    let Point { x, y, z, .. } = orbit.state;
                    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                        orbit.warm_up_cancellable(&mut rng, cancelled);
                        if let Some(err) = orbit.abort_error {
                            return Err(err.into());
                        }
                        check_cancelled(cancelled)?;
                    }
                }
            }
            for (index, (orbit, buffer)) in orbits.iter_mut().zip(&mut buffers).enumerate() {
                let (view, weight_scale) = &packet_views[index / self.scene.layers.len()];
                let layer = orbit.layer;
                if layer.density < 1.0 && rng.next() > layer.density * layer.density {
                    continue;
                }
                let prior_errors = orbit.null_transitions;
                let project_base = !matches!(symmetry, Some(SymmetryPlan::Axis { .. }));
                let sample =
                    orbit.step_cancellable_with_project(view, &mut rng, project_base, cancelled);
                if let Some(err) = orbit.abort_error {
                    return Err(err.into());
                }
                if max_fanout > 1 {
                    check_cancelled(cancelled)?;
                }
                errors += orbit.null_transitions - prior_errors;
                if errors > MAX_ITERATION_ERRORS {
                    break 'render;
                }
                let plot_color = |sample: &Sample| {
                    let base = plotted_color(layer, sample);
                    if sample.color_mods == [0.0; 4] {
                        base
                    } else {
                        transform_plot_color(base, sample.color_mods)
                    }
                };
                if let Some(SymmetryPlan::Point {
                    center: [cx, cy],
                    rotations: angles,
                }) = symmetry
                {
                    let (cx, cy) = (*cx, *cy);
                    let copies = sample.plot_position.into_iter().flat_map(|[x, y, z]| {
                        let (dx, dy) = (x - cx, y - cy);
                        angles.iter().map(move |&[sin, cos]| {
                            [cx + dx * cos + dy * sin, cy + dy * cos - dx * sin, z]
                        })
                    });
                    let pixels = sample
                        .pixel
                        .into_iter()
                        .chain(copies.filter_map(|p| view.plot_pixel(p, &mut rng, cancelled)));
                    let weight = layer.weight * weight_scale;
                    for [x, y] in pixels {
                        let index = y * raster_width + x;
                        let color = plot_color(&sample);
                        if orbits_count == 1 {
                            raster[index].add_weighted(color, weight);
                        } else {
                            buffer.push((index, color));
                            if buffer.len() == PLOT_BUFFER_SIZE {
                                flush_layer(&mut raster, buffer, weight);
                            }
                        }
                    }
                } else if let Some(&SymmetryPlan::Axis {
                    y_axis,
                    center: [cx, cy],
                    halve_dist,
                    do_rotate,
                    sina,
                    cosa,
                }) = symmetry
                {
                    if let Some([x, y, z]) = sample.plot_position {
                        let (mut ax, mut ay, mut bx, mut by) = if y_axis {
                            let dy = y - cy;
                            (x, cy + dy + halve_dist, x, cy - dy - halve_dist)
                        } else {
                            let dx = x - cx;
                            (cx + dx + halve_dist, y, cx - dx - halve_dist, y)
                        };
                        if do_rotate {
                            let dx = ax - cx;
                            let dy = ay - cy;
                            ax = cx + dx * cosa + dy * sina;
                            ay = cy + dy * cosa - dx * sina;
                            let dx = bx - cx;
                            let dy = by - cy;
                            bx = cx + dx * cosa - dy * sina;
                            by = cy + dy * cosa + dx * sina;
                        }
                        let weight = layer.weight * weight_scale;
                        for pt in [[ax, ay, z], [bx, by, z]] {
                            if let Some([px, py]) = view.plot_pixel(pt, &mut rng, cancelled) {
                                let index = py * raster_width + px;
                                let color = plot_color(&sample);
                                if orbits_count == 1 {
                                    raster[index].add_weighted(color, weight);
                                } else {
                                    buffer.push((index, color));
                                    if buffer.len() == PLOT_BUFFER_SIZE {
                                        flush_layer(&mut raster, buffer, weight);
                                    }
                                }
                            }
                        }
                    }
                } else if let Some([x, y]) = sample.pixel {
                    let index = y * raster_width + x;
                    let color = plot_color(&sample);
                    let weight = layer.weight * weight_scale;
                    if orbits_count == 1 {
                        raster[index].add_weighted(color, weight);
                    } else {
                        buffer.push((index, color));
                        if buffer.len() == PLOT_BUFFER_SIZE {
                            flush_layer(&mut raster, buffer, weight);
                        }
                    }
                }
            }
        }
        for (index, (orbit, buffer)) in orbits.iter().zip(&mut buffers).enumerate() {
            let weight = orbit.layer.weight * packet_views[index / self.scene.layers.len()].1;
            flush_layer(&mut raster, buffer, weight);
        }
        check_cancelled(cancelled)?;
        Ok(raster)
    }

    fn render_pixels(
        &self,
        with_alpha: bool,
        capture: impl FnOnce(&[Bin]) -> Result<(), String>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<u8>, String> {
        check_cancelled(&cancelled)?;
        let packet_views = self.build_packet_views();
        let symmetry = self.build_symmetry();
        let raster = self.sample_ordinary_worker(
            &packet_views,
            symmetry.as_ref(),
            self.settings.request.seed,
            self.settings.sample_budget,
            &cancelled,
        )?;
        capture(&raster)?;
        shade(
            self.scene,
            self.settings,
            &raster,
            &self.filter,
            with_alpha,
            cancelled,
        )
    }

    fn render_pixels_threads(
        &self,
        with_alpha: bool,
        threads: usize,
        capture: impl FnOnce(&[Bin]) -> Result<(), String>,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<Vec<u8>, String> {
        let threads = validate_threads(threads)?;
        if threads == 1 {
            return self.render_pixels(with_alpha, capture, cancelled);
        }
        check_cancelled(cancelled)?;
        let packet_views = self.build_packet_views();
        let symmetry = self.build_symmetry();
        let orbits_count = self.scene.layers.len() * packet_views.len();
        let total_rounds = self.settings.sample_budget.div_ceil(orbits_count);
        let raster_len = self.settings.raster_width * self.settings.raster_height;
        let raster_bytes = raster_len.saturating_mul(std::mem::size_of::<Bin>());
        let mandelbrot_bytes = self.scene.mandelbrot_total_max_points.saturating_mul(24);
        let worker_bytes = raster_bytes.saturating_add(mandelbrot_bytes);
        let mem_cap = MAX_TOTAL_RASTER_BYTES
            .checked_div(worker_bytes)
            .map_or(1, |n| n.max(1));
        let mandelbrot_cap = (64 * 1024 * 1024usize)
            .checked_div(mandelbrot_bytes)
            .map_or(usize::MAX, |n| n.max(1));
        let workers = threads
            .min(mem_cap)
            .min(mandelbrot_cap)
            .min(total_rounds.max(1));
        let base_seed = self.settings.request.seed;
        let raster = if workers == 1 {
            self.sample_ordinary_worker(
                &packet_views,
                symmetry.as_ref(),
                worker_seed(base_seed, 0),
                total_rounds * orbits_count,
                cancelled,
            )?
        } else {
            let base_rounds = total_rounds / workers;
            let extra_rounds = total_rounds % workers;
            let failed = std::sync::atomic::AtomicBool::new(false);
            let mut spawn_err: Option<String> = None;

            let worker_results: Vec<Result<Vec<Bin>, String>> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for w in 0..workers {
                    let rounds = base_rounds + usize::from(w < extra_rounds);
                    let budget = rounds * orbits_count;
                    let seed = worker_seed(base_seed, w);
                    let packet_views_ref = &packet_views;
                    let symmetry_ref = symmetry.as_ref();
                    let failed_ref = &failed;
                    match std::thread::Builder::new().spawn_scoped(scope, move || {
                        let mut guard = SignalOnDrop {
                            flag: failed_ref,
                            armed: true,
                        };
                        let stop =
                            || cancelled() || failed_ref.load(std::sync::atomic::Ordering::Relaxed);
                        let res = self.sample_ordinary_worker(
                            packet_views_ref,
                            symmetry_ref,
                            seed,
                            budget,
                            &stop,
                        );
                        if res.is_ok() || cancelled() {
                            guard.armed = false;
                        }
                        res
                    }) {
                        Ok(h) => handles.push(h),
                        Err(err) => {
                            failed.store(true, std::sync::atomic::Ordering::Relaxed);
                            spawn_err = Some(format!("failed to spawn render worker: {err}"));
                            break;
                        }
                    }
                }
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err("render worker panicked".into()))
                    })
                    .collect()
            });

            check_cancelled(cancelled)?;
            if let Some(err) = spawn_err {
                return Err(err);
            }
            if let Some(err) = worker_results
                .iter()
                .filter_map(|r| r.as_ref().err())
                .find(|e| e.as_str() != "render cancelled")
                .or_else(|| worker_results.iter().find_map(|r| r.as_ref().err()))
            {
                return Err(err.clone());
            }
            let mut iter = worker_results.into_iter().map(Result::unwrap);
            let mut merged = iter
                .next()
                .unwrap_or_else(|| vec![Bin::default(); raster_len]);
            for part in iter {
                check_cancelled(cancelled)?;
                for (dst, src) in merged.iter_mut().zip(part) {
                    dst.count = dst.count.saturating_add(src.count);
                    for (d, s) in dst.rgb.iter_mut().zip(src.rgb) {
                        *d += s;
                    }
                }
            }
            merged
        };
        check_cancelled(cancelled)?;
        capture(&raster)?;
        shade_threads(
            self.scene,
            self.settings,
            &raster,
            &self.filter,
            with_alpha,
            threads,
            cancelled,
        )
    }
}

pub fn render(
    scene: &Scene,
    width: usize,
    height: usize,
    quality: usize,
) -> Result<Vec<u8>, String> {
    RenderRequest::from_scene(scene, width, height, quality, PREVIEW_SEED)
        .resolve(scene)?
        .render()
}

/// Make the raster available before shading for parity capture.
#[doc(hidden)]
pub fn render_with_raster(
    scene: &Scene,
    width: usize,
    height: usize,
    quality: usize,
    capture: impl FnOnce(&[Bin]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    RenderRequest::new(width, height, quality, PREVIEW_SEED)
        .resolve(scene)?
        .render_with_raster(capture)
}

/// Capture the fixed TINA quality-500 layout without raising the preview cap.
#[doc(hidden)]
pub fn render_quality_500_with_raster(
    scene: &Scene,
    capture: impl FnOnce(&[Bin]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    if (
        scene.width,
        scene.height,
        scene.filter_radius,
        scene.oversample,
    ) != (466, 331, 1.0, 1)
    {
        return Err(
            "quality-500 parity requires a 466×331 source, filter radius 1 and oversample 1".into(),
        );
    }
    resolve(
        scene,
        RenderRequest::new(932, 662, 500, PREVIEW_SEED),
        311_688_000,
    )?
    .render_with_raster(capture)
}

fn resolve(scene: &Scene, request: RenderRequest, cap: usize) -> Result<ResolvedStill<'_>, String> {
    if scene.background_image_path().is_some() && scene.background_image.is_none() {
        return Err("background image asset is not bound".into());
    }
    let RenderRequest {
        width,
        height,
        quality,
        ..
    } = request;
    if !scene.primary_kernel.supports_radius(scene.filter_radius) {
        return Err("unsupported radius for filter kernel".into());
    }
    if !(0.0..=1.0).contains(&request.antialias.amount)
        || !request.antialias.radius.is_finite()
        || request.antialias.radius < 0.0
    {
        return Err(
            "antialias amount must be in 0..=1 and radius must be finite and nonnegative".into(),
        );
    }
    let oversample = scene.oversample;
    let max_oversample = if scene.solid_supported { 6 } else { 3 };
    if !(1..=max_oversample).contains(&oversample) {
        return Err(format!("oversample must be in 1..={max_oversample}"));
    }
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) || quality == 0 {
        return Err("width and height must be 1..=4096; quality must be positive".into());
    }
    let filter = scene.primary_kernel.build(scene.filter_radius, oversample);
    let border = filter.border(oversample);
    let raster_width = width * oversample + 2 * border;
    let raster_height = height * oversample + 2 * border;
    let raster_area = raster_width * raster_height;
    // Preserve the previous maximum raster allocation independently of the work budget.
    if raster_area > (4096 + 4) * (4096 + 4) {
        return Err("padded raster exceeds preview size limit".into());
    }
    let layers = scene.layers.len();
    if layers == 0 || scene.layers.iter().any(|layer| layer.transforms.is_empty()) {
        return Err("expected a nonempty set of layers with transforms".into());
    }
    let requested = sample_budget(raster_area, quality, oversample, cap)?;
    // The Java worker completes a full layer round even at the budget boundary.
    let sample_budget = requested.next_multiple_of(layers);
    if sample_budget > cap {
        return Err(format!("sample budget exceeds {cap} iterations"));
    }
    let ppu = pixels_per_unit(scene, width, height);
    if !ppu.is_finite() || ppu <= 0.0 {
        return Err("effective pixels_per_unit must be finite and positive".into());
    }
    let settings = StillSettings {
        request,
        border,
        oversample,
        raster_width,
        raster_height,
        sample_budget,
        pixels_per_unit: ppu,
        filter_radius: scene.filter_radius,
    };
    Ok(ResolvedStill {
        scene,
        settings,
        filter,
    })
}

pub(crate) fn check_cancelled(cancelled: impl FnOnce() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("render cancelled".into())
    } else {
        Ok(())
    }
}

// Non-solid path of JWildfire's LogScaleCalculator, LogDensityFilter and GammaCorrectionFilter.
use crate::saturation::saturate;

fn shade(
    scene: &Scene,
    settings: StillSettings,
    raster: &[Bin],
    filter: &Kernel,
    with_alpha: bool,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let ctx = ShadeContext::new(scene, settings, raster, filter, with_alpha);
    let mut pixels = Vec::with_capacity(ctx.width * ctx.height * ctx.channels);
    for y in 0..ctx.height {
        check_cancelled(&cancelled)?;
        ctx.shade_row(y, &mut pixels);
    }
    check_cancelled(cancelled)?;
    Ok(pixels)
}

fn shade_threads(
    scene: &Scene,
    settings: StillSettings,
    raster: &[Bin],
    filter: &Kernel,
    with_alpha: bool,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<u8>, String> {
    if threads <= 1 || settings.request.height < 2 {
        return shade(scene, settings, raster, filter, with_alpha, cancelled);
    }
    let ctx = ShadeContext::new(scene, settings, raster, filter, with_alpha);
    let workers = threads.min(ctx.height);
    let rows_per_band = ctx.height.div_ceil(workers);
    let row_bytes = ctx.width * ctx.channels;
    let mut pixels = vec![0u8; ctx.height * row_bytes];
    let failed = std::sync::atomic::AtomicBool::new(false);
    let mut spawn_err: Option<String> = None;
    let err = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for (band_idx, chunk) in pixels.chunks_mut(rows_per_band * row_bytes).enumerate() {
            let y_start = band_idx * rows_per_band;
            let band_rows = chunk.len() / row_bytes;
            let ctx_ref = &ctx;
            let failed_ref = &failed;
            match std::thread::Builder::new().spawn_scoped(scope, move || -> Result<(), String> {
                let mut guard = SignalOnDrop {
                    flag: failed_ref,
                    armed: true,
                };
                let mut row_buf = Vec::with_capacity(row_bytes);
                for local_y in 0..band_rows {
                    if cancelled() || failed_ref.load(std::sync::atomic::Ordering::Relaxed) {
                        if cancelled() {
                            guard.armed = false;
                        }
                        return Err("render cancelled".into());
                    }
                    row_buf.clear();
                    ctx_ref.shade_row(y_start + local_y, &mut row_buf);
                    chunk[local_y * row_bytes..(local_y + 1) * row_bytes].copy_from_slice(&row_buf);
                }
                guard.armed = false;
                Ok(())
            }) {
                Ok(h) => handles.push(h),
                Err(err) => {
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                    spawn_err = Some(format!("failed to spawn shade worker: {err}"));
                    break;
                }
            }
        }
        let mut first_non_cancel: Option<String> = None;
        let mut first_cancel: Option<String> = None;
        for h in handles {
            let res = h
                .join()
                .unwrap_or_else(|_| Err("shade worker panicked".into()));
            if let Err(e) = res {
                if e == "render cancelled" {
                    if first_cancel.is_none() {
                        first_cancel = Some(e);
                    }
                } else if first_non_cancel.is_none() {
                    first_non_cancel = Some(e);
                }
            }
        }
        first_non_cancel.or(first_cancel)
    });
    check_cancelled(cancelled)?;
    if let Some(e) = spawn_err {
        return Err(e);
    }
    if let Some(e) = err {
        return Err(e);
    }
    Ok(pixels)
}

struct ShadeContext<'a> {
    scene: &'a Scene,
    settings: StillSettings,
    raster: &'a [Bin],
    filter: &'a Kernel,
    with_alpha: bool,
    width: usize,
    height: usize,
    quality: usize,
    oversample: usize,
    border: usize,
    stride: usize,
    raster_height: usize,
    white_level: f64,
    k1: f64,
    k2: f64,
    glow: f64,
    gamma: f64,
    vibrancy: f64,
    inverse_vibrancy: f64,
    threshold: f64,
    threshold_scale: f64,
    motion_scale: f64,
    scales: [f64; 513],
    smoothing: Kernel,
    adaptive: Option<(crate::scene::AdaptiveFilter, Kernel, Kernel, Kernel)>,
    channels: usize,
    alpha_scale: f64,
    saturation: f64,
}

impl<'a> ShadeContext<'a> {
    fn new(
        scene: &'a Scene,
        settings: StillSettings,
        raster: &'a [Bin],
        filter: &'a Kernel,
        with_alpha: bool,
    ) -> Self {
        let StillSettings {
            request:
                RenderRequest {
                    width,
                    height,
                    quality,
                    ..
                },
            pixels_per_unit: ppu,
            oversample,
            border,
            raster_width: stride,
            raster_height,
            ..
        } = settings;
        let white_level = scene.white_level;
        let area = (width * height) as f64 / (ppu * ppu);
        let k1 = scene.contrast * 2.0 * scene.brightness / oversample as f64;
        let k1 = scene.post_symmetry.map_or(k1, |sym| match sym {
            PostSymmetry::Point { order, .. } => k1 / order as f64,
            PostSymmetry::Axis { .. } => k1 / 2.0,
        });
        let k2 = 1.0 / (scene.contrast * area * quality as f64);
        let glow = if scene.shutter.is_empty() {
            scene.low_density_brightness * k2 * area / oversample as f64
        } else {
            0.0
        };
        let gamma = if scene.gamma == 0.0 {
            scene.gamma
        } else {
            1.0 / scene.gamma
        };
        let vibrancy = (scene.vibrancy * 256.0 + 0.5).trunc().clamp(0.0, 256.0);
        let inverse_vibrancy = 256.0 - vibrancy;
        let threshold = scene.threshold;
        let threshold_scale = if threshold == 0.0 {
            0.0
        } else {
            crate::fast_pow::pow(threshold, gamma - 1.0)
        };
        let motion_scale = 1.0 / (scene.shutter.len() + 1) as f64;
        let log_scale = |count: u32| {
            let count = f64::from(count) * motion_scale;
            (k1 * crate::java_log::log10(1.0 + count * k2) + glow / (count + 1.0))
                / (white_level * count)
        };
        let scales: [f64; 513] = std::array::from_fn(|i| log_scale(i as u32));
        let smoothing = Kernel::gaussian(0.75, oversample);
        let adaptive = scene
            .adaptive_filter
            .filter(|_| settings.filter_radius + 0.25 >= 0.5)
            .map(|config| {
                let radius = settings.filter_radius + 0.25;
                (
                    config,
                    Kernel::sine_pow10(1.5 * radius, oversample),
                    Kernel::sine_pow10(radius, oversample),
                    Kernel::mitchell_smooth(0.75 * radius, oversample),
                )
            });
        let channels = if with_alpha { 4 } else { 3 };
        let alpha_scale =
            1.0 - crate::fast_atan::atan(3.0 * (scene.foreground_opacity - 1.0)) / 1.25;
        let saturation = (scene.saturation - 1.0).max(-1.0);
        Self {
            scene,
            settings,
            raster,
            filter,
            with_alpha,
            width,
            height,
            quality,
            oversample,
            border,
            stride,
            raster_height,
            white_level,
            k1,
            k2,
            glow,
            gamma,
            vibrancy,
            inverse_vibrancy,
            threshold,
            threshold_scale,
            motion_scale,
            scales,
            smoothing,
            adaptive,
            channels,
            alpha_scale,
            saturation,
        }
    }

    fn log_scale(&self, count: u32) -> f64 {
        let count = f64::from(count) * self.motion_scale;
        (self.k1 * crate::java_log::log10(1.0 + count * self.k2) + self.glow / (count + 1.0))
            / (self.white_level * count)
    }

    fn sample(&self, (px, py, weight): (usize, usize, f64)) -> Option<(f64, f64, Bin)> {
        if px >= self.stride || py >= self.raster_height {
            return None;
        }
        let bin = self.raster[py * self.stride + px];
        if bin.count == 0 {
            return None;
        }
        let scale = self
            .scales
            .get(bin.count as usize)
            .copied()
            .unwrap_or_else(|| self.log_scale(bin.count));
        Some((weight, scale, bin))
    }

    fn shade_row(&self, y: usize, pixels: &mut Vec<u8>) {
        let scene = self.scene;
        let filter = self.filter;
        for x in 0..self.width {
            let mut rgb = [0.0; 3];
            let sx = x * self.oversample;
            let sy = y * self.oversample;
            let (color_filter, sharpen) = match &self.adaptive {
                // The selector uses the raw raster origin, not the padded tap origin.
                Some((config, low, soft, detail)) => match self.sample((sx, sy, 1.0)) {
                    None => (filter, true),
                    Some((_, scale, bin))
                        if scale * f64::from(bin.count) * self.white_level < config.low_density =>
                    {
                        (low, false)
                    }
                    Some(_)
                        if scharr_log(self.raster, self.stride, self.raster_height, sx, sy)
                            < config.sharpness =>
                    {
                        (soft, false)
                    }
                    Some(_) => (detail, true),
                },
                None => (filter, scene.primary_kernel.sharpens()),
            };
            let intensity = if filter.size == 1 {
                let mut intensity = 0.0;
                for px in sx..sx + self.oversample {
                    for py in sy..sy + self.oversample {
                        if let Some((_, scale, bin)) =
                            self.sample((px + self.border, py + self.border, 1.0))
                        {
                            if scene.channel_mixer.is_active() {
                                let count = f64::from(bin.count);
                                let filter_scale = crate::channel_mixer::FILTER_SCALE;
                                let raw = bin.rgb.map(|sum| f64::from(sum) * filter_scale / count);
                                let mapped = scene.channel_mixer.map_rgb(raw);
                                let use_simple =
                                    self.quality <= 10 && self.settings.filter_radius <= 1.0e-8;
                                for ((channel, value), balance) in
                                    rgb.iter_mut().zip(mapped).zip(scene.balance)
                                {
                                    if use_simple {
                                        *channel += scale * value * count * balance / filter_scale;
                                    } else {
                                        *channel +=
                                            (scale * count) * (value * balance) / filter_scale;
                                    }
                                }
                            } else {
                                for ((channel, sum), balance) in
                                    rgb.iter_mut().zip(bin.rgb).zip(scene.balance)
                                {
                                    *channel += scale * f64::from(sum) * balance;
                                }
                            }
                            intensity += scale * f64::from(bin.count) * self.white_level;
                        }
                    }
                }
                intensity
            } else if !sharpen {
                let mut intensity = 0.0;
                let mixer_active = scene.channel_mixer.is_active();
                let balance = scene.balance;
                for (weight, scale, bin) in color_filter
                    .taps(sx, sy, self.border)
                    .filter_map(|t| self.sample(t))
                {
                    if mixer_active {
                        let count = f64::from(bin.count);
                        let filter_scale = crate::channel_mixer::FILTER_SCALE;
                        let raw = bin.rgb.map(|sum| f64::from(sum) * filter_scale / count);
                        let mapped = scene.channel_mixer.map_rgb(raw);
                        for ((channel, value), bal) in rgb.iter_mut().zip(mapped).zip(balance) {
                            let trans = value * count / filter_scale;
                            *channel += (weight * scale) * (trans * bal);
                        }
                    } else {
                        for ((channel, sum), bal) in rgb.iter_mut().zip(bin.rgb).zip(balance) {
                            *channel += weight * scale * (f64::from(sum) * bal);
                        }
                    }
                    intensity += (weight * self.white_level) * (scale * f64::from(bin.count));
                }
                intensity
            } else {
                let mixer_active = scene.channel_mixer.is_active();
                let balance = scene.balance;
                for (weight, scale, bin) in color_filter
                    .taps(sx, sy, self.border)
                    .filter_map(|t| self.sample(t))
                {
                    if mixer_active {
                        let count = f64::from(bin.count);
                        let filter_scale = crate::channel_mixer::FILTER_SCALE;
                        let raw = bin.rgb.map(|sum| f64::from(sum) * filter_scale / count);
                        let mapped = scene.channel_mixer.map_rgb(raw);
                        for ((channel, value), bal) in rgb.iter_mut().zip(mapped).zip(balance) {
                            let trans = value * count / filter_scale;
                            *channel += (weight * scale) * (trans * bal);
                        }
                    } else {
                        for ((channel, sum), bal) in rgb.iter_mut().zip(bin.rgb).zip(balance) {
                            *channel += weight * scale * (f64::from(sum) * bal);
                        }
                    }
                }
                // Java substitutes Gaussian intensity only for a sharpening kernel.
                self.smoothing
                    .taps(sx, sy, self.border)
                    .filter_map(|t| self.sample(t))
                    .map(|(weight, scale, bin)| {
                        (weight * self.white_level) * (scale * f64::from(bin.count))
                    })
                    .sum::<f64>()
            };
            let background = transformed_background_at(scene, x, y, self.width, self.height);
            if intensity <= 0.0 {
                // Java SimpleImage packs unclamped background ints when the
                // foreground is empty; high channel bits can reach their neighbors.
                let [r, g, b] = background;
                let [a, r, g, b] = ((r << 16) | (g << 8) | b).to_be_bytes();
                pixels.extend(saturate([r, g, b], self.saturation));
                if self.with_alpha {
                    pixels.push(a);
                }
                continue;
            }
            let power = crate::fast_pow::pow(intensity, self.gamma);
            let alpha = if intensity <= self.threshold {
                let fraction = intensity / self.threshold;
                (1.0 - fraction) * intensity * self.threshold_scale + fraction * power
            } else {
                power
            };
            let gamma_scale = self.vibrancy * alpha / intensity;
            let alpha_byte = (alpha * 255.0 * self.alpha_scale + 0.5) as u8;
            let composite = std::array::from_fn(|i| {
                let (channel, background) = (rgb[i], background[i]);
                // Match Java LogDensityPoint.clip(): negative values clamp to 0.0,
                // while NaN propagates into gamma correction so (int)(NaN + 0.5) == 0.
                let channel = if channel < 0.0 { 0.0 } else { channel };
                let scaled = gamma_scale * channel;
                let mixed = if self.inverse_vibrancy > 0.0 {
                    scaled + self.inverse_vibrancy * crate::fast_pow::pow(channel, self.gamma)
                } else {
                    scaled
                };
                if scene.layers[0].background_transforms.is_empty() {
                    let backdrop = (u16::from(255 - alpha_byte) * background as u16) >> 8;
                    return ((mixed + 0.5) as u8).saturating_add(backdrop as u8);
                }
                let backdrop = i32::from(255 - alpha_byte).wrapping_mul(background) >> 8;
                ((mixed + 0.5) as i32).wrapping_add(backdrop).clamp(0, 255) as u8
            });
            pixels.extend(saturate(composite, self.saturation));
            if self.with_alpha {
                pixels.push(alpha_byte);
            }
        }
    }
}

fn transformed_background_at(
    scene: &Scene,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) -> [i32; 3] {
    let mut rgb = background_at(scene, x, y, width, height).map(i32::from);
    if scene.layers[0].background_transforms.is_empty() {
        return rgb;
    }
    let size = crate::fast_sqrt::sqrt((width * width + height * height) as f64) * 0.5;
    let scale = 1.41 / scene.zoom;
    let px = (x as f64 - (width - 1) as f64 * 0.5) / size * scale;
    let py = (y as f64 - (height - 1) as f64 * 0.5) / size * scale;
    for layer in &scene.layers {
        for transform in &layer.background_transforms {
            let planes = [
                &transform.affine,
                &[1., 0., 0., 1., 0., 0.],
                &[1., 0., 0., 1., 0., 0.],
            ];
            let [mut ax, mut ay, _] = AffinePath::new(planes).apply([px, py, 0.0], planes);
            // Java caches the weight before pre variations change the affine point.
            let factor = transform
                .cellular_amount
                .map_or(1.0, |(intensity, seed, frequency)| {
                    let value = crate::weighting_field::cellular_distance2(
                        [ax, ay, 0.0],
                        seed,
                        frequency,
                        false,
                    );
                    if value.abs() > 1e-8 {
                        1.0 + value * intensity
                    } else {
                        1.0
                    }
                });
            if let Some((amount, waves)) = transform.pre_waves {
                let amount = amount * factor;
                // The enforced-pre copy is read-only; the live affine point is the accumulator.
                let [dx, dy] = waves22([ax, ay], waves, amount);
                ax += dx;
                ay += dy;
            }
            use crate::scene::BackgroundPigment;
            let color = match transform.pigment {
                BackgroundPigment::Swirl(n) => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let angle = crate::fast_atan::atan2(ay, ax);
                    let color = crate::fast_sin::sin(
                        6.0 * crate::fast_sin::cos(radius) - f64::from(n) * angle,
                    )
                    .abs();
                    let index = ((color * 254.0 + 0.5) as usize).min(255);
                    layer.palette[index].map(|v| f64::from(v) * 200.0 / 256.0)
                }
                BackgroundPigment::Spacefold { sin, cos, zoom } => {
                    // Background preparation forces ColorOnly, so no RNG is consumed.
                    spacefold([ax * zoom, ay * zoom], sin, cos, &layer.palette).map(f64::from)
                }
            };
            for (dest, value) in rgb.iter_mut().zip(color) {
                *dest = (f64::from(*dest) + value * (transform.weight * factor)) as i32;
            }
        }
    }
    rgb
}

fn spacefold(mut uv: [f64; 2], sin: f64, cos: f64, palette: &[[u8; 3]; 256]) -> [u8; 3] {
    for _ in 0..64 {
        let [x, y] = uv.map(f64::abs);
        uv = [
            (cos * x - sin * y - 0.5) * 1.03,
            (x * sin + y * cos - 0.5) * 1.03,
        ];
    }
    let [x, y] = uv.map(|v| crate::fast_sin::sin(v).abs().powf(0.3));
    let t = x * y * 1.9;
    // The pinned variation uses a decimal approximation, not TAU.
    #[allow(clippy::approx_constant)]
    let rgb = [(1.0, 0.8), (1.0, 0.9), (0.5, 0.3)].map(|(c, d)| {
        ((0.5 + 0.5 * crate::fast_sin::cos((c * t + d) * 6.28318)) * 256.0).floor() as u8
    });
    *palette
        .iter()
        .min_by_key(|color| {
            color
                .iter()
                .zip(rgb)
                .map(|(&a, b)| (i32::from(a) - i32::from(b)).pow(2))
                .sum::<i32>()
        })
        .expect("palette always has 256 colors")
}

fn background_at(scene: &Scene, x: usize, y: usize, width: usize, height: usize) -> [u8; 3] {
    if let Some(image) = &scene.background_image {
        return image.sample(x, y, width, height);
    }
    let Some(gradient) = &scene.gradient else {
        return scene.background;
    };
    crate::solid_pixels::gradient_color_at(gradient.corners, gradient.center, x, y, width, height)
}

fn scharr_log(raster: &[Bin], w: usize, h: usize, x: usize, y: usize) -> f64 {
    let lum = |dx, dy| {
        let (Some(px), Some(py)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) else {
            return 0.0;
        };
        if px >= w || py >= h {
            return 0.0;
        }
        let [r, g, b] = raster[py * w + px].rgb.map(f64::from);
        0.299 * r + 0.588 * g + 0.113 * b
    };
    let (tl, tr, bl, br) = (lum(-1, -1), lum(1, -1), lum(-1, 1), lum(1, 1));
    // Pinned Java's x derivative reads the top-right tap twice.
    let sx = 3.0 * tl - 3.0 * tr + 10.0 * lum(-1, 0) - 10.0 * tr + 3.0 * bl - 3.0 * br;
    let sy = 3.0 * tl + 10.0 * lum(0, -1) + 3.0 * tr - 3.0 * bl - 10.0 * lum(0, 1) - 3.0 * br;
    (1.0 + (sx * sx + sy * sy).sqrt()).log10()
}

fn sample_budget(
    area: usize,
    quality: usize,
    oversample: usize,
    cap: usize,
) -> Result<usize, String> {
    // Round half up after dividing by O, not O².
    area.checked_mul(quality)
        .and_then(|n| n.checked_add(oversample / 2))
        .map(|n| n / oversample)
        .filter(|&n| n <= cap)
        .ok_or_else(|| format!("sample budget exceeds {cap} iterations"))
}

pub(crate) fn sample_solid(
    scene: &Scene,
    lights: &[Option<crate::solid_shadow::LightProjection>],
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    focus: Option<crate::solid_camera::Focus>,
    camera_batch: impl FnMut(&[crate::solid_raster::CameraHit]),
    light_batch: impl FnMut(usize, &[[f64; 3]]),
    cancelled: impl Fn() -> bool,
) -> Result<StillSettings, String> {
    let [width, height] = crate::solid_still::SOLID_PREVIEW_SIZE;
    let settings = RenderRequest::new(width, height, 20, 741103597)
        .resolve(scene)?
        .settings;
    sample_solid_with_settings(
        scene,
        settings,
        lights,
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        focus,
        camera_batch,
        light_batch,
        cancelled,
    )?;
    Ok(settings)
}

pub(crate) fn sample_solid_with_settings(
    scene: &Scene,
    settings: StillSettings,
    lights: &[Option<crate::solid_shadow::LightProjection>],
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    focus: Option<crate::solid_camera::Focus>,
    mut camera_batch: impl FnMut(&[crate::solid_raster::CameraHit]),
    mut light_batch: impl FnMut(usize, &[[f64; 3]]),
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    use crate::solid_camera::{Camera, View as SolidView};
    use crate::solid_plot::{PlotPoint, Plotter};
    check_cancelled(&cancelled)?;
    let RenderRequest {
        width,
        height,
        seed,
        ..
    } = settings.request;
    let dims = [settings.raster_width, settings.raster_height];
    let view = SolidView::new(
        Camera {
            orientation: [
                scene.pitch_degrees,
                scene.yaw_degrees,
                scene.roll_degrees,
                scene.bank_degrees,
            ],
            perspective: scene.perspective,
            position: scene.camera_position,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            focus,
        },
        [width, height],
        dims,
        settings.border,
        settings.pixels_per_unit,
        scene.center,
    );
    let plotter = Plotter {
        view: &view,
        raster: dims,
        lights,
        antialias: Antialias::default(),
    };
    let mut rng = Marsaglia::seeded(seed);
    let mut orbits: Vec<_> = scene
        .layers
        .iter()
        .map(|layer| Orbit::new(layer, &mut rng, scene.preserve_z, &cancelled))
        .collect::<Result<Vec<_>, _>>()?;
    for orbit in &mut orbits {
        orbit.warm_up_cancellable(&mut rng, &cancelled);
        if let Some(err) = orbit.abort_error {
            return Err(err.into());
        }
        check_cancelled(&cancelled)?;
    }
    let layer_count = orbits.len();
    let mut cameras: Vec<Vec<crate::solid_raster::CameraHit>> = vec![Vec::new(); layer_count];
    let mut light_buffers: Vec<Vec<Vec<[f64; 3]>>> =
        vec![vec![Vec::new(); lights.len()]; layer_count];

    for (round, iteration) in (0..settings.sample_budget).step_by(layer_count).enumerate() {
        if round % 1024 == 0 {
            check_cancelled(&cancelled)?;
        }
        if iteration % 1000 == 0 {
            for orbit in &mut orbits {
                if ![orbit.state.x, orbit.state.y, orbit.state.z]
                    .iter()
                    .all(|v| v.is_finite())
                {
                    orbit.warm_up_cancellable(&mut rng, &cancelled);
                    if let Some(err) = orbit.abort_error {
                        return Err(err.into());
                    }
                    check_cancelled(&cancelled)?;
                }
            }
        }
        for ((orbit, camera), layer_lights) in
            orbits.iter_mut().zip(&mut cameras).zip(&mut light_buffers)
        {
            let layer = orbit.layer;
            if layer.density < 1.0 && rng.next() > layer.density * layer.density {
                continue;
            }
            let (_, maybe_point) = orbit.advance_cancellable(&mut rng, &cancelled);
            if let Some(err) = orbit.abort_error {
                return Err(err.into());
            }
            if let Some(point) = maybe_point {
                let world = [point.x, point.y, point.z];
                if let Some(sample) = plotter.route(
                    PlotPoint {
                        world,
                        hidden: point.hidden,
                        receive_only_shadows: false,
                    },
                    &mut rng,
                    |i, p| {
                        let light = &mut layer_lights[i];
                        light.push(p);
                        if light.len() == PLOT_BUFFER_SIZE {
                            light_batch(i, light);
                            light.clear();
                        }
                    },
                ) {
                    let rgb = plotted_color(
                        layer,
                        &Sample {
                            transform: 0,
                            point: [point.x, point.y],
                            z: point.z,
                            color: point.color,
                            palette_index: point.direct_palette_index.or_else(|| {
                                point
                                    .palette_color
                                    .filter(|_| !layer.smooth_gradient)
                                    .map(palette_index)
                            }),
                            direct_palette_index: point.direct_palette_index,
                            palette_color: point.palette_color,
                            direct_rgb: point.direct_rgb,
                            pixel: Some(sample.pixel),
                            plot_position: None,
                            color_mods: [0.0; 4],
                        },
                    )
                    .map(|channel| channel * layer.weight);
                    // The native camera sample uses material from the
                    // running orbit, not from its post-final copy.
                    camera.push(crate::solid_raster::CameraHit {
                        pixel: sample.pixel,
                        depth: sample.depth,
                        origin: world,
                        rgb,
                        material: orbit.state.material,
                        distance: sample.focus_distance,
                        receive_only: false,
                    });
                    if camera.len() == PLOT_BUFFER_SIZE {
                        camera_batch(camera);
                        camera.clear();
                    }
                }
            }
        }
    }
    check_cancelled(cancelled)?;
    for camera in &cameras {
        if !camera.is_empty() {
            camera_batch(camera);
        }
    }
    // Java cleanup intentionally drops the pending light batch.
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn sample_solid_rounds(
    scene: &Scene,
    settings: StillSettings,
    lights: &[Option<crate::solid_shadow::LightProjection>],
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    focus: Option<crate::solid_camera::Focus>,
    seed: i64,
    max_rounds: usize,
    stop_when_lights_ready: bool,
    raster: &mut crate::solid_raster::SolidRaster,
    cancelled: &impl Fn() -> bool,
) -> Result<usize, String> {
    use crate::solid_camera::{Camera, View as SolidView};
    use crate::solid_plot::{PlotPoint, Plotter};
    check_cancelled(cancelled)?;
    let RenderRequest { width, height, .. } = settings.request;
    let dims = [settings.raster_width, settings.raster_height];
    let view = SolidView::new(
        Camera {
            orientation: [
                scene.pitch_degrees,
                scene.yaw_degrees,
                scene.roll_degrees,
                scene.bank_degrees,
            ],
            perspective: scene.perspective,
            position: scene.camera_position,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            focus,
        },
        [width, height],
        dims,
        settings.border,
        settings.pixels_per_unit,
        scene.center,
    );
    let plotter = Plotter {
        view: &view,
        raster: dims,
        lights,
        antialias: Antialias::default(),
    };
    let mut rng = Marsaglia::seeded(seed);
    let mut orbits: Vec<_> = scene
        .layers
        .iter()
        .map(|layer| Orbit::new(layer, &mut rng, scene.preserve_z, cancelled))
        .collect::<Result<Vec<_>, _>>()?;
    for orbit in &mut orbits {
        orbit.warm_up_cancellable(&mut rng, cancelled);
        if let Some(err) = orbit.abort_error {
            return Err(err.into());
        }
        check_cancelled(cancelled)?;
    }
    let layer_count = orbits.len();
    let max_fanout = scene
        .layers
        .iter()
        .map(|l| l.max_subflame_fanout)
        .max()
        .unwrap_or(1)
        .max(1);
    let cancel_stride = (1024 / max_fanout).max(1);
    let mut rounds_done = 0;
    for round in 0..max_rounds {
        if round % cancel_stride == 0 {
            check_cancelled(cancelled)?;
        }
        let iteration = round * layer_count;
        if iteration % 1000 == 0 {
            for orbit in &mut orbits {
                if ![orbit.state.x, orbit.state.y, orbit.state.z]
                    .iter()
                    .all(|v| v.is_finite())
                {
                    orbit.warm_up_cancellable(&mut rng, cancelled);
                    if let Some(err) = orbit.abort_error {
                        return Err(err.into());
                    }
                    check_cancelled(cancelled)?;
                }
            }
        }
        for orbit in &mut orbits {
            let layer = orbit.layer;
            if layer.density < 1.0 && rng.next() > layer.density * layer.density {
                continue;
            }
            let (_, maybe_point) = orbit.advance_cancellable(&mut rng, cancelled);
            if let Some(err) = orbit.abort_error {
                return Err(err.into());
            }
            if max_fanout > 1 {
                check_cancelled(cancelled)?;
            }
            if let Some(point) = maybe_point {
                let world = [point.x, point.y, point.z];
                if let Some(sample) = plotter.route(
                    PlotPoint {
                        world,
                        hidden: point.hidden,
                        receive_only_shadows: false,
                    },
                    &mut rng,
                    |i, p| raster.light(i, p),
                ) {
                    let rgb = plotted_color(
                        layer,
                        &Sample {
                            transform: 0,
                            point: [point.x, point.y],
                            z: point.z,
                            color: point.color,
                            palette_index: point.direct_palette_index.or_else(|| {
                                point
                                    .palette_color
                                    .filter(|_| !layer.smooth_gradient)
                                    .map(palette_index)
                            }),
                            direct_palette_index: point.direct_palette_index,
                            palette_color: point.palette_color,
                            direct_rgb: point.direct_rgb,
                            pixel: Some(sample.pixel),
                            plot_position: None,
                            color_mods: [0.0; 4],
                        },
                    )
                    .map(|channel| channel * layer.weight);
                    raster.camera(crate::solid_raster::CameraHit {
                        pixel: sample.pixel,
                        depth: sample.depth,
                        origin: world,
                        rgb,
                        material: orbit.state.material,
                        distance: sample.focus_distance,
                        receive_only: false,
                    });
                }
            }
        }
        rounds_done += 1;
        if stop_when_lights_ready && raster.all_lights_ready() {
            break;
        }
    }
    check_cancelled(cancelled)?;
    Ok(rounds_done)
}

pub(crate) fn sample_solid_multi(
    scene: &Scene,
    settings: StillSettings,
    lights: &[Option<crate::solid_shadow::LightProjection>],
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    focus: Option<crate::solid_camera::Focus>,
    mut base_raster: crate::solid_raster::SolidRaster,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<crate::solid_raster::SolidRaster, String> {
    let threads = validate_threads(threads)?;
    let layer_count = scene.layers.len().max(1);
    let total_rounds = settings.sample_budget.div_ceil(layer_count);
    let base_seed = settings.request.seed;

    let mut remaining_rounds = total_rounds;
    let mut seed_offset = 0usize;

    // When shadow maps are active, run a deterministic warmup prefix on worker 0 until
    // every casting light locks in its DepthMap bounds (scale, offset), then clone empty
    // ready shadow maps to all workers so parallel depth merges use identical grids.
    if !base_raster.all_lights_ready() && remaining_rounds > 0 {
        let warmup_cap = remaining_rounds.min(128_000);
        let used = sample_solid_rounds(
            scene,
            settings,
            lights,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            focus,
            worker_seed(base_seed, 0),
            warmup_cap,
            true,
            &mut base_raster,
            cancelled,
        )?;
        remaining_rounds -= used;
        seed_offset = 1;
    }

    if remaining_rounds == 0 {
        return Ok(base_raster);
    }

    // If a degenerate scene still did not fill a shadow map warmup after 128k rounds,
    // finish cleanly on a single worker rather than merging uninitialized shadow maps.
    if !base_raster.all_lights_ready() {
        sample_solid_rounds(
            scene,
            settings,
            lights,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            focus,
            worker_seed(base_seed, seed_offset),
            remaining_rounds,
            false,
            &mut base_raster,
            cancelled,
        )?;
        return Ok(base_raster);
    }

    let mandelbrot_bytes = scene.mandelbrot_total_max_points.saturating_mul(24);
    let worker_bytes = base_raster
        .estimated_bytes()
        .saturating_add(mandelbrot_bytes)
        .max(1);
    let mem_cap = (MAX_TOTAL_RASTER_BYTES / worker_bytes)
        .saturating_sub(1)
        .max(1);
    let mandelbrot_cap = (64 * 1024 * 1024usize)
        .checked_div(mandelbrot_bytes)
        .map_or(usize::MAX, |n| n.max(1));
    let workers = threads
        .min(mem_cap)
        .min(mandelbrot_cap)
        .min(remaining_rounds.max(1));
    if workers == 1 {
        sample_solid_rounds(
            scene,
            settings,
            lights,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            focus,
            worker_seed(base_seed, seed_offset),
            remaining_rounds,
            false,
            &mut base_raster,
            cancelled,
        )?;
        return Ok(base_raster);
    }
    let base_rounds = remaining_rounds / workers;
    let extra_rounds = remaining_rounds % workers;
    let failed = std::sync::atomic::AtomicBool::new(false);
    let mut spawn_err: Option<String> = None;

    let worker_results: Vec<Result<crate::solid_raster::SolidRaster, String>> =
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for w in 0..workers {
                let rounds = base_rounds + usize::from(w < extra_rounds);
                let seed = worker_seed(base_seed, seed_offset + w);
                let mut local_raster = base_raster
                    .clone_empty_ready()
                    .expect("all casting lights initialized before parallel phase");
                let failed_ref = &failed;
                match std::thread::Builder::new().spawn_scoped(scope, move || {
                    let mut guard = SignalOnDrop {
                        flag: failed_ref,
                        armed: true,
                    };
                    let stop =
                        || cancelled() || failed_ref.load(std::sync::atomic::Ordering::Relaxed);
                    let res = sample_solid_rounds(
                        scene,
                        settings,
                        lights,
                        #[cfg(all(
                            any(target_os = "linux", target_os = "windows"),
                            target_arch = "x86_64"
                        ))]
                        focus,
                        seed,
                        rounds,
                        false,
                        &mut local_raster,
                        &stop,
                    );
                    if res.is_ok() || cancelled() {
                        guard.armed = false;
                    }
                    res.map(|_| local_raster)
                }) {
                    Ok(h) => handles.push(h),
                    Err(err) => {
                        failed.store(true, std::sync::atomic::Ordering::Relaxed);
                        spawn_err = Some(format!("failed to spawn solid render worker: {err}"));
                        break;
                    }
                }
            }
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err("solid render worker panicked".into()))
                })
                .collect()
        });

    check_cancelled(cancelled)?;
    if let Some(err) = spawn_err {
        return Err(err);
    }
    if let Some(err) = worker_results
        .iter()
        .filter_map(|r| r.as_ref().err())
        .find(|e| e.as_str() != "render cancelled")
        .or_else(|| worker_results.iter().find_map(|r| r.as_ref().err()))
    {
        return Err(err.clone());
    }
    for local in worker_results.into_iter().map(Result::unwrap) {
        check_cancelled(cancelled)?;
        base_raster.merge_from(&local);
    }
    check_cancelled(cancelled)?;
    Ok(base_raster)
}
