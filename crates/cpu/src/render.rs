// Sampling equations adapted from JWildfire 9.20 (Andreas Maschke and contributors, LGPL-2.1-or-later).
// This Rust port is distributed under GPL-3.0-or-later.
use crate::{
    filter::Kernel,
    marsaglia::Marsaglia,
    scene::{DrawMode, Layer, Scene, Transform, VariationKind},
};

const TABLE_SIZE: usize = 1024;
const MAX_ITERATION_ERRORS: usize = 100;
const PLOT_BUFFER_SIZE: usize = 8192;
pub const PREVIEW_SEED: i64 = 741103597;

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
    blur3d: Vec<(usize, BlurState<4>)>,
    dc_cylinder2: Vec<(usize, DcCylinder2State)>,
    radial_blur: Vec<(usize, BlurState<4>)>,
    nblur: Vec<(usize, NBlurGeometry)>,
    pre_blur: Vec<(usize, BlurState<6>)>,
    pre_blur3d: Vec<(usize, BlurState<6>)>,
    post_point_symmetry: Vec<(usize, Vec<[f64; 2]>)>,
    brownian_js: Vec<(usize, BrownianCanvas)>,
    obj_meshes: Vec<(usize, crate::obj_mesh::ObjMesh)>,
    crackle: Vec<(usize, Box<crate::crackle::CrackleCache>)>,
    truchet_ae: Vec<(usize, [f64; 4])>,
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
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
        };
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
        self.p = Point {
            hidden: false,
            palette_color: None,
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
            match plan.transforms[next].draw_mode {
                DrawMode::Hidden => continue,
                DrawMode::Stochastic(opacity) if rng.next() > opacity => continue,
                _ => {}
            }
            if !plan.final_transforms.is_empty() {
                let mut q = self.p;
                for (final_xform, state) in
                    plan.final_transforms.iter().zip(&mut self.final_variations)
                {
                    if cancelled() {
                        return;
                    }
                    q.apply_inner(final_xform, rng, state, plan.preserve_z, cancelled);
                }
                self.q = q;
            } else {
                self.q = self.p;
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
        let mut state = Self {
            affine: AffinePath::new([
                &transform.affine,
                &transform.affine_yz_zx[0],
                &transform.affine_yz_zx[1],
            ]),
            post: AffinePath::new(transform.post.each_ref()),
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
                VariationKind::DcCylinder2 { scale, .. } => {
                    state
                        .dc_cylinder2
                        .push((index, DcCylinder2State::new(scale, rng)));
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
                } => {
                    state.crackle.push((
                        index,
                        Box::new(crate::crackle::CrackleCache::new(cellsize, distort, z)),
                    ));
                }
                VariationKind::SubFlameWf { plan, .. } => {
                    let Some(sub_plan) = transform.subflames.get(plan) else {
                        return Err("invalid subflame_wf plan index".into());
                    };
                    let sub_state = SubFlameState::try_new(sub_plan, rng, cancelled)?;
                    state.subflames.push((index, sub_state));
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
                VariationKind::DcCylinder2 { scale, .. } => {
                    if let Some(st) = slot_get_mut(&mut self.dc_cylinder2, index) {
                        *st = DcCylinder2State::new(scale, rng);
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
                VariationKind::SubFlameWf { plan, .. } => {
                    if let Some(sub) = slot_get_mut(&mut self.subflames, index) {
                        if fresh_subflame {
                            sub.reset_fresh(&transform.subflames[plan], rng, cancelled);
                        } else {
                            sub.reinit_from_init(&transform.subflames[plan], rng, cancelled);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn bwrands_step(
    bw: &crate::scene::BWRands,
    vx: f64,
    vy: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    const SMALL_EPSILON: f64 = 1.0e-300;
    let linear_out = || [amount * vx, amount * vy];
    if bw.cellsize.abs() < SMALL_EPSILON {
        return linear_out();
    }
    let ix = (vx / bw.cellsize).floor() as i32;
    let iy = (vy / bw.cellsize).floor() as i32;
    let cx = (f64::from(ix) + 0.5) * bw.cellsize;
    let cy = (f64::from(iy) + 0.5) * bw.cellsize;

    let bytemix = |a: i32, b: i32| (a & 0x5A5A) ^ (b & 0xA5A5);
    let bytexim = |a: i32, b: i32| (a & 0xAAAA) ^ (b & 0x5555);
    let byteshf = |a: i32, b: i32| ((a << 8) ^ (b >> 8)) & 0xFFFF;
    let byteprimes = |a: i32, b: i32| {
        ((a.wrapping_mul(857).wrapping_sub(4)) & 0xFF00)
            ^ ((b.wrapping_neg().wrapping_mul(977).wrapping_add(8)) & 0x00FF)
    };

    let mut xx = ix ^ 0xB641;
    let mut yy = iy ^ 0x9D81;
    let xy = xx.wrapping_mul(yy).wrapping_add(bw.seed) & 0xFFFF;
    xx &= 0xFFFF;
    yy &= 0xFFFF;

    let tt = bytemix(xx, yy);
    yy = bytemix(yy, xx);
    xx = tt;
    let tt = byteshf(xx, xy);
    yy = byteshf(xy, yy);
    xx = tt;
    let tt = bytexim(xx, yy);
    yy = bytexim(yy, xx);
    xx = tt;

    let mut ssz = f64::from(xx) / 65535.0;
    ssz = bw.rmin + ssz * (1.0 - bw.rmin);
    let aan = bw.rrot * std::f64::consts::TAU * f64::from(yy) / 65535.0;

    let tt = byteprimes(xx, yy);
    yy = byteprimes(yy, xx);
    xx = tt;

    let mut loonie_chance = -f64::from(xx) / 65535.0 + bw.loonie_chance;
    let mut petals_chance = if loonie_chance < 0.0 {
        loonie_chance + bw.petals_chance
    } else {
        0.0
    };
    let n_petals = if bw.pety == 0 {
        f64::from(bw.petx)
    } else {
        f64::from(bw.petx + (yy >> 3) % (1 + bw.pety))
    };
    if loonie_chance <= petals_chance {
        loonie_chance = -1.0;
    }

    let mut lx = vx - cx;
    let mut ly = vy - cy;
    let mut vv2 = ssz * bw.r2;
    if lx * lx + ly * ly > vv2 {
        return linear_out();
    }

    if loonie_chance > 0.0 {
        let r = crate::fast_sqrt::sqrt(vv2 / (lx * lx + ly * ly) - 1.0);
        lx *= r;
        ly *= r;
        vv2 = 1.0;
    } else if petals_chance > 0.0 {
        let mut flwr = n_petals / std::f64::consts::TAU
            * (std::f64::consts::PI + crate::fast_atan::atan2(ly, lx));
        flwr -= f64::from(flwr as i32);
        flwr = (flwr - 0.5).abs() * 2.0;
        let r = crate::fast_sqrt::sqrt(lx * lx + ly * ly);
        petals_chance = rng.next();
        if petals_chance < 0.5 * (flwr + 0.5) {
            lx *= (1.0 - r) * (flwr * 1.1);
            ly *= (1.0 - r) * (flwr * 1.1);
        } else {
            vv2 = crate::fast_sqrt::sqrt(vv2);
            lx *= (vv2 - r * (1.0 - flwr)) / (r + SMALL_EPSILON);
            ly *= (vv2 - r * (1.0 - flwr)) / (r + SMALL_EPSILON);
        }
        vv2 = 1.0;
    } else {
        lx *= bw.g2;
        ly *= bw.g2;
        let r = bw.rfactor / ((lx * lx + ly * ly) / (4.0 * ssz) + 1.0);
        lx *= r;
        ly *= r;
        vv2 = crate::fast_sqrt::sqrt(ssz);
    }

    let r = vv2 * (lx * lx + ly * ly) / bw.r2;
    let theta = bw.inner_twist * (1.0 - r) + bw.outer_twist * r;
    let s = crate::fast_sin::sin(theta + aan);
    let c = crate::fast_sin::cos(theta + aan);
    let out_x = cx + c * lx + s * ly;
    let out_y = cy - s * lx + c * ly;
    [amount * out_x, amount * out_y]
}

#[allow(clippy::too_many_arguments)]
fn voron_step(
    k: f64,
    step: f64,
    num: i32,
    xseed: i32,
    yseed: i32,
    ax: f64,
    ay: f64,
    amount: f64,
) -> [f64; 2] {
    const AM: f64 = 1.0 / 2_147_483_647.0;
    let discret_noise = |x: i32| -> f64 {
        let n = (x << 13) ^ x;
        let h = n
            .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15_731).wrapping_add(789_221))
            .wrapping_add(1_376_312_589)
            & 0x7fff_ffff;
        f64::from(h) * AM
    };
    let mut rmin = 20.0;
    let mut x0 = 0.0;
    let mut y0 = 0.0;
    let m = (ax / step).floor() as i32;
    let n = (ay / step).floor() as i32;
    for i in -1..=1 {
        let m1 = m.wrapping_add(i);
        for j in -1..=1 {
            let n1 = n.wrapping_add(j);
            let k_cnt = (1.0
                + (f64::from(num)
                    * discret_noise(
                        19_i32
                            .wrapping_mul(m1)
                            .wrapping_add(257_i32.wrapping_mul(n1))
                            .wrapping_add(xseed),
                    ))
                .floor()) as i32;
            for l in 0..k_cnt {
                let px = (discret_noise(
                    l.wrapping_add(64_i32.wrapping_mul(m1))
                        .wrapping_add(15_i32.wrapping_mul(n1))
                        .wrapping_add(xseed),
                ) + f64::from(m1))
                    * step;
                let py = (discret_noise(
                    l.wrapping_add(21_i32.wrapping_mul(m1))
                        .wrapping_add(33_i32.wrapping_mul(n1))
                        .wrapping_add(yseed),
                ) + f64::from(n1))
                    * step;
                let ox = ax - px;
                let oy = ay - py;
                let r = crate::fast_sqrt::sqrt(ox * ox + oy * oy);
                if r < rmin {
                    rmin = r;
                    x0 = px;
                    y0 = py;
                }
            }
        }
    }
    [amount * (k * (ax - x0) + x0), amount * (k * (ay - y0) + y0)]
}

fn mobius_n_step(
    m: &crate::scene::MobiusN,
    ax: f64,
    ay: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let z = 4.0 * m.dist / m.power;
    // XYZPoint.getPrecalcSqrt() adds MathLib.SMALL_EPSILON (1e-300).
    let precalc_sqrt = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
    let r = crate::formula::fast_math_pow(precalc_sqrt, z);
    let alpha = crate::fast_atan::atan2(ay, ax) * m.power;
    let px = r * crate::fast_sin::cos(alpha);
    let py = r * crate::fast_sin::sin(alpha);
    let real_u = m.re[0] * px - m.im[0] * py + m.re[1];
    let imag_u = m.re[0] * py + m.im[0] * px + m.im[1];
    let real_v = m.re[2] * px - m.im[2] * py + m.re[3];
    let imag_v = m.re[2] * py + m.im[2] * px + m.im[3];
    let rad_v = real_v * real_v + imag_v * imag_v;
    let ux = (real_u * real_v + imag_u * imag_v) / rad_v;
    let uy = (imag_u * real_v - real_u * imag_v) / rad_v;
    let inv_z = 1.0 / z;
    let r2 = crate::formula::fast_math_pow(crate::fast_sqrt::sqrt(ux * ux + uy * uy), inv_z);
    let n = (m.power * rng.next()).floor();
    let alpha2 = (crate::fast_atan::atan2(uy, ux) + n * std::f64::consts::TAU) / m.power.floor();
    [
        amount * r2 * crate::fast_sin::cos(alpha2),
        amount * r2 * crate::fast_sin::sin(alpha2),
    ]
}

fn truchet_ae_step(
    tae: &crate::scene::TruchetAE,
    state: &mut [f64; 4],
    rng: &mut Marsaglia,
) -> (f64, f64, f64) {
    const AM: f64 = 1.0 / 2_147_483_647.0;
    const M_SQ3_2: f64 = 0.866_025_403_784_438_6;
    let dn1 = |x: i32| -> f64 {
        let n = x.wrapping_shl(13) ^ x;
        let v = n
            .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15_731).wrapping_add(789_221))
            .wrapping_add(1_376_312_589);
        f64::from(v & 0x7fff_ffff) * AM
    };
    let fmod2 = |num: f64, den: f64| -> f64 {
        let mut tmp = num % den;
        if tmp < 0.0 && den > 0.0 {
            tmp += den;
        }
        tmp
    };
    let jmin = |a: f64, b: f64| -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if a < b {
            a
        } else {
            b
        }
    };
    let jmax = |a: f64, b: f64| -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if a > b {
            a
        } else {
            b
        }
    };
    let [mut sx, mut sy, mut z1, mut z2] = *state;
    let i = (4.0 * rng.next()).floor() as i32;
    let mut u1 = 0.0;
    let mut v1 = 0.0;
    if (0..4).contains(&i) {
        let idx = i as usize;
        match tae.layout {
            1 => match idx {
                0 => {
                    u1 = -sx * 0.5 + 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                2 => {
                    u1 = -sx * 0.5 + 1.0;
                    v1 = -sy * 0.5 - 1.0;
                }
                _ => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = -sy * 0.5 - 1.0;
                }
            },
            2 => match idx {
                0 => {
                    u1 = sx * 0.5 + 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 - 1.0;
                }
                2 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                _ => {
                    u1 = -sx * 0.5 - 1.0;
                    v1 = -sy * 0.5 + 1.0;
                }
            },
            3 => match idx {
                0 => {
                    u1 = sx * 0.5;
                    v1 = sy * 0.5;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                2 => {
                    u1 = -sy * 0.5 - 1.0;
                    v1 = sx * 0.5 - 1.0;
                }
                _ => {
                    u1 = sy * 0.5 + 1.0;
                    v1 = -sx * 0.5 + 1.0;
                }
            },
            4 => match idx {
                0 => {
                    u1 = sx * 0.5 + 1.0;
                    v1 = sy * 0.5 + M_SQ3_2;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + M_SQ3_2;
                }
                2 => {
                    u1 = sx * 0.5;
                    v1 = sy * 0.5 - M_SQ3_2;
                }
                _ => {
                    u1 = sx * 0.5;
                    v1 = -sy * 0.5 + M_SQ3_2;
                }
            },
            _ => match idx {
                0 => {
                    u1 = sx * 0.5 + 1.0;
                    let mut j = sy * 0.5 + 1.0 + 0.7;
                    if j > 2.0 {
                        j -= 2.0;
                    }
                    v1 = j;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                2 => {
                    u1 = sx * 0.5 + 1.0;
                    v1 = sy * 0.5 - 1.0;
                }
                _ => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 - 1.0;
                }
            },
        }
        z1 = fmod2(tae.k[idx][0][0] * z1 + tae.k[idx][0][1], 1.0);
        // Upstream uses denominator 0.5 for branch 2 in every layout.
        let den_b = if idx == 2 { 0.5 } else { 1.0 };
        z2 = fmod2(tae.k[idx][1][0] * z2 + tae.k[idx][1][1], den_b);
    }
    let uu1 = tae.cosang * u1 - tae.sinang * v1;
    let vv1 = tae.sinang * u1 + tae.cosang * v1;
    let m = (uu1 / tae.step).floor() as i32;
    let n = (vv1 / tae.step).floor() as i32;
    let u = uu1 / tae.step - f64::from(m);
    let v = vv1 / tae.step - f64::from(n);
    let chance = dn1(m
        .wrapping_add(34_i32.wrapping_mul(n))
        .wrapping_add(tae.seed));
    let w = tae.width;
    let z = match tae.style {
        0 => {
            if chance > 0.5 {
                if ((v < u + 1.0 - w) && (v > u + w)) || ((v < u - w) && (v > u - 1.0 + w)) {
                    z1
                } else {
                    z2
                }
            } else if ((v < -u + 1.0 - w) && (v > -u + w))
                || ((v > -u + 1.0 + w) && (v < -u + 2.0 - w))
            {
                z1
            } else {
                z2
            }
        }
        1 => {
            let square = jmax((u - 0.5).abs(), (v - 0.5).abs()) - 0.5 * (1.0 - w);
            let cond = if chance < 0.25 {
                u > v
            } else if chance < 0.5 {
                u > 1.0 - v
            } else if chance < 0.75 {
                u < v
            } else {
                u < 1.0 - v
            };
            if (square < 0.0) ^ cond {
                z1
            } else {
                z2
            }
        }
        2 => {
            let mut cir = if chance < 0.5 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0));
                jmin(d1, crate::fast_sqrt::sqrt(u * u + v * v))
            } else {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v);
                jmin(d1, crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)))
            };
            cir = ((cir - 0.5).abs() - 0.5).abs() - 0.5 * (1.0 - w);
            if cir < 0.0 {
                z1
            } else {
                z2
            }
        }
        3 => {
            let cir = if chance < 0.333_333 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0));
                let c = jmin(d1, crate::fast_sqrt::sqrt(u * u + v * v));
                ((c - 0.5).abs() - 0.5).abs() - 0.5 * (1.0 - w)
            } else if chance < 0.666_666 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v);
                let c = jmin(d1, crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)));
                ((c - 0.5).abs() - 0.5).abs() - 0.5 * (1.0 - w)
            } else {
                0.5 * w - jmin((u - 0.5).abs(), (v - 0.5).abs())
            };
            if cir < 0.0 {
                z1
            } else {
                z2
            }
        }
        4 => {
            let square = jmax((u - 0.5).abs(), (v - 0.5).abs()) - 0.5 * (1.0 - w);
            let cond = if chance < 0.125 {
                u > v
            } else if chance < 0.25 {
                u > 1.0 - v
            } else if chance < 0.375 {
                u < v
            } else if chance < 0.5 {
                u < 1.0 - v
            } else if chance < 0.625 {
                u < 0.5
            } else if chance < 0.75 {
                v < 0.5
            } else if chance < 0.875 {
                u > 0.5
            } else {
                v > 0.5
            };
            if (square < 0.0) ^ cond {
                z1
            } else {
                z2
            }
        }
        5 => {
            let inv = (m % 2 == 0) ^ (n % 2 == 0);
            if chance < 0.5 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0));
                let mut cir = jmin(d1, crate::fast_sqrt::sqrt(u * u + v * v));
                let mut square = cir;
                cir = cir.abs() - 0.5;
                square = jmin(
                    square,
                    crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v),
                );
                square = jmin(
                    square,
                    crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)),
                );
                square = square.abs() - w;
                if (cir < 0.0) ^ (square < 0.0) ^ inv {
                    z1
                } else {
                    z2
                }
            } else {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v);
                let mut cir = jmin(d1, crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)));
                let mut square = cir;
                cir = cir.abs() - 0.5;
                square = jmin(
                    square,
                    crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0)),
                );
                square = jmin(square, crate::fast_sqrt::sqrt(u * u + v * v));
                square = square.abs() - w;
                if (cir < 0.0) ^ (square < 0.0) ^ inv {
                    z2
                } else {
                    z1
                }
            }
        }
        _ => 0.0,
    };
    sx = u1;
    sy = v1;
    *state = [sx, sy, z, z];
    (u1, v1, z)
}

fn waves2b_delta(w: crate::scene::Waves2B, ax: f64, ay: f64) -> (f64, f64) {
    let safediv = |q: f64, r: f64| if r < 1.0e-10 { 1.0 / r } else { q / r };
    let sgn = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    let csx = safediv(w.unity, w.unity + ax * ax) * w.six + w.scaleinfx;
    let csy = safediv(w.unity, w.unity + ay * ay) * w.siy + w.scaleinfy;
    let wx = crate::fast_sin::sin(
        sgn(ay) * crate::formula::fast_math_pow(ay.abs() + 1.0e-10, w.pwx) * w.freqx,
    );
    let wy = crate::fast_sin::sin(
        sgn(ax) * crate::formula::fast_math_pow(ax.abs() + 1.0e-10, w.pwy) * w.freqy,
    );
    (ax + csx * wx, ay + csy * wy)
}

// Numerical Recipes Chebyshev fit, as evaluated by JWildfire MathLib.erf.
fn xerf_component(value: f64, radius_sq: f64) -> f64 {
    if value.abs() >= 2.0 {
        return value / radius_sq;
    }
    let t = 1.0 / (1.0 + 0.5 * value.abs());
    let polynomial = [
        -0.82215223,
        1.48851587,
        -1.13520398,
        0.27886807,
        -0.18628806,
        0.09678418,
        0.37409196,
        1.00002368,
    ]
    .into_iter()
    .fold(0.17087277, |tail, coefficient| coefficient + t * tail);
    let magnitude = 1.0 - t * crate::fast_pow::exp(-value * value - 1.26551223 + t * polynomial);
    if value >= 0.0 {
        magnitude
    } else {
        -magnitude
    }
}

fn bwraps7(
    [x, y]: [f64; 2],
    cell: f64,
    space: f64,
    gain: f64,
    [inner, outer]: [f64; 2],
) -> [f64; 2] {
    if cell.abs() < 1.0e-300 {
        return [x, y];
    }
    let radius = 0.5 * (cell / (1.0 + space * space));
    let r2 = radius * radius;
    let cx = ((x / cell).floor() + 0.5) * cell;
    let cy = ((y / cell).floor() + 0.5) * cell;
    let mut u = x - cx;
    let mut v = y - cy;
    if u * u + v * v > r2 {
        return [x, y];
    }
    let g2 = gain * gain + 1.0e-6;
    let max = g2 * radius;
    let max = if max > 2.0 {
        1.0
    } else {
        max * (1.0 / (max * max / 4.0 + 1.0))
    };
    u *= g2;
    v *= g2;
    let scale = (radius / max) / ((u * u + v * v) / 4.0 + 1.0);
    u *= scale;
    v *= scale;
    let r = (u * u + v * v) / r2;
    let theta = inner * (1.0 - r) + outer * r;
    let sin = crate::fast_sin::sin(theta);
    let cos = crate::fast_sin::cos(theta);
    [cx + cos * u + sin * v, cy - sin * u + cos * v]
}

fn affine3d([x, y, z]: [f64; 3], affine: &crate::scene::Affine3D, amount: f64) -> [f64; 3] {
    let [sx, sy, sz] = affine.scale;
    let [sin_x, sin_y, sin_z] = affine.sin;
    let [cos_x, cos_y, cos_z] = affine.cos;
    let [tx, ty, tz] = affine.translate;
    // Keep Java's separate shear/no-shear evaluation order; folding the
    // rotations into a matrix would reassociate floating-point operations.
    let (cy_x, sy_x, ry, rz) = if let Some([xy, xz, yx, yz, zx, zy]) = affine.scaled_shear {
        let u = xy * y + xz * z + sx * x;
        let v = yx * x + yz * z + sy * y;
        let w = zx * x + zy * y + sz * z;
        (
            cos_y * u,
            -sin_y * u,
            cos_x * v - sin_x * w,
            sin_x * v + cos_x * w,
        )
    } else {
        (
            cos_y * sx * x,
            -sin_y * sx * x,
            cos_x * sy * y - sin_x * sz * z,
            cos_x * sz * z + sin_x * sy * y,
        )
    };
    let rx = cy_x + sin_y * rz;
    [
        amount * (cos_z * rx - sin_z * ry + tx),
        amount * (sin_z * rx + cos_z * ry + ty),
        amount * (sy_x + cos_y * rz + tz),
    ]
}

fn waves22([x, y]: [f64; 2], waves: crate::scene::Waves22, amount: f64) -> [f64; 2] {
    std::array::from_fn(|i| {
        let wave = crate::fast_sin::sin([y, x][i] * waves.frequencies[i]);
        let base = if waves.shift[i] {
            0.5 * (1.0 + wave)
        } else {
            wave
        };
        let offset = pow_signed(base, f64::from(waves.powers[i])) * waves.scales[i];
        amount * ([x, y][i] + offset)
    })
}

// Signed powers used by Hole2 and Waves22.
fn pow_signed(base: f64, exponent: f64) -> f64 {
    if exponent == 2.0 {
        return base * base;
    }
    if exponent == 0.0 || exponent == 1.0 || base > 0.0 || base.is_nan() {
        return crate::fast_pow::pow(base, exponent);
    }
    let integer = exponent == exponent.trunc();
    let odd = exponent.abs() < 9_007_199_254_740_992.0 && integer && (exponent as i64 & 1) != 0;
    if base == 0.0 {
        return if exponent < 0.0 {
            if odd {
                1.0 / base
            } else {
                f64::INFINITY
            }
        } else if odd {
            base
        } else {
            0.0
        };
    }
    if base == f64::NEG_INFINITY {
        return if exponent < 0.0 {
            if odd {
                -0.0
            } else {
                0.0
            }
        } else if odd {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if !integer {
        return f64::NAN;
    }
    let result = crate::fast_pow::pow(-base, exponent);
    if odd {
        -result
    } else {
        result
    }
}

fn complex_mag_inv(re: f64, im: f64) -> f64 {
    let mag2 = re * re + im * im;
    if mag2 < 1e-100 {
        1.0
    } else {
        1.0 / mag2
    }
}

fn java_complex_arg(y: f64, x: f64) -> f64 {
    // Java rounds back into the negative-x quadrant even when the ratio
    // is too large to retain a meaningful correction to pi/2.
    let x_high = (x.abs().to_bits() >> 32) as i32;
    let y_high = (y.abs().to_bits() >> 32) as i32;
    if x < 0.0 && x.is_finite() && y.is_finite() && ((y_high - x_high) >> 20) > 60 {
        return f64::from_bits(std::f64::consts::FRAC_PI_2.to_bits() + 1).copysign(y);
    }
    libm::atan2(y, x)
}

#[test]
fn complex_argument_keeps_java_extreme_quadrant_rounding() {
    assert_eq!(
        java_complex_arg(1e30, -1.0).to_bits(),
        0x3ff9_21fb_5444_2d19
    );
    assert_eq!(
        java_complex_arg(-1e30, -1.0).to_bits(),
        0xbff9_21fb_5444_2d19
    );
    assert_eq!(java_complex_arg(1e30, 1.0), std::f64::consts::FRAC_PI_2);
    assert_eq!(
        java_complex_arg(f64::INFINITY, -1.0),
        std::f64::consts::FRAC_PI_2
    );
}

// Complex.AtanH divides first, then takes the regularized complex log.
fn complex_atanh(re: f64, im: f64) -> [f64; 2] {
    let dr = -(re - 1.0);
    let di = -im;
    let nr = re + 1.0;
    let inv = complex_mag_inv(dr, di);
    let re = (im * di + nr * dr) * inv;
    let im = (im * dr - nr * di) * inv;
    [
        (0.5 * crate::java_log::log(re * re + im * im + 1e-20)) * 0.5,
        (0.0 + java_complex_arg(im, re)) * 0.5,
    ]
}

fn complex_radius(x: f64, y: f64) -> f64 {
    let (mut lo, mut hi) = (x.abs(), y.abs());
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if lo.is_nan() || hi.is_nan() {
        return if lo.is_infinite() || hi.is_infinite() {
            f64::INFINITY
        } else {
            f64::NAN
        };
    }
    if hi - lo == hi {
        return hi;
    }
    const BIG: f64 = f64::from_bits((1023 + 750) << 52);
    const SMALL: f64 = f64::from_bits((1023 - 750) << 52);
    let scale = if lo > f64::from_bits((1023 + 450) << 52) {
        lo *= SMALL;
        hi *= SMALL;
        BIG
    } else if hi < f64::from_bits((1023 - 450) << 52) {
        lo *= BIG;
        hi *= BIG;
        SMALL
    } else {
        1.0
    };
    scale * crate::fast_sqrt::sqrt(lo * lo + hi * hi)
}

fn curl(x: f64, y: f64, c1: f64, c2: f64, amount: f64) -> [f64; 2] {
    let re = 1.0 + c1 * x + c2 * (x * x - y * y);
    let im = c1 * y + 2.0 * c2 * x * y;
    let r = amount / (re * re + im * im);
    [(x * re + y * im) * r, (y * re - x * im) * r]
}

fn scry2_radius(x: f64, y: f64, sides: i32, star: f64, circle: f64) -> f64 {
    use crate::fast_sin::{cos, sin};
    use std::f64::consts::{FRAC_PI_2, TAU};
    let turn = TAU / f64::from(sides);
    let (sin_turn, cos_turn) = (sin(turn), cos(turn));
    let star_angle = -FRAC_PI_2 * star;
    let (sin_star, cos_star) = (sin(star_angle), cos(star_angle));
    let mut px = x;
    let mut py = y;
    let mut r = px * cos_star + py.abs() * sin_star;
    for _ in 1..sides {
        [px, py] = [px * cos_turn - py * sin_turn, px * sin_turn + py * cos_turn];
        let next = px * cos_star + py.abs() * sin_star;
        // Math.max propagates NaN, unlike f64::max.
        if r.is_nan() || next.is_nan() {
            return f64::NAN;
        }
        r = r.max(next);
    }
    let angle = FRAC_PI_2 * circle;
    r * cos(angle) + crate::fast_sqrt::sqrt(x * x + y * y) * sin(angle)
}

fn crop_axis(value: f64, min: f64, max: f64, scatter: f64, rng: &mut Marsaglia) -> f64 {
    let span = (max - min) * 0.5 * scatter;
    if value < min {
        min + rng.next() * span
    } else if value > max {
        max - rng.next() * span
    } else {
        value
    }
}

fn crop(
    point: [f64; 2],
    bounds: [f64; 4],
    scatter: f64,
    zero: bool,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let [x, y] = point;
    let [left, right, top, bottom] = bounds;
    let (xmin, xmax) = (left.min(right), left.max(right));
    let (ymin, ymax) = (top.min(bottom), top.max(bottom));
    if zero && (x < xmin || x > xmax || y < ymin || y > ymax) {
        return ([0.0, 0.0], true);
    }
    let x = crop_axis(x, xmin, xmax, scatter, rng);
    let y = crop_axis(y, ymin, ymax, scatter, rng);
    ([amount * x, amount * y], false)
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

#[cfg(test)]
#[test]
fn affine_identity_tolerance_controls_linear_path_but_not_full_translations() {
    let point = [0.25, 0.5, 0.75];
    let affine_planes = |point, planes: [[f64; 6]; 3]| {
        let planes = planes.each_ref();
        AffinePath::new(planes).apply(point, planes)
    };
    let near = [1.0, 0.0, 0.0, 1.0, 5e-9, -5e-9];
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    assert_eq!(affine_planes(point, [near, identity, identity]), point);
    let flat = [2.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    assert_eq!(affine_planes(point, [flat, near, near]), [0.5, 0.5, 0.75]);
    assert_eq!(
        affine_planes(point, [near, flat, near]),
        [0.25 + 5e-9 + 5e-9, 1.0 - 5e-9, 0.75 - 5e-9]
    );
}

#[cfg(test)]
#[test]
fn extrude_pins_strict_root_face_boundary_signed_zero_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |amount, root_face| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation {
            kind: VariationKind::Extrude { root_face },
            amount,
        }],
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let extrude_draw = |rng: &mut Marsaglia| {
        let r1 = ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
        let r2 = ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
        ((r1 ^ (r2 << 15)) & 0x0fff_ffff) as f64 / 0x0fff_ffff_u32 as f64
    };
    let mut ref_rng = Marsaglia::seeded(741103597);
    let u1 = extrude_draw(&mut ref_rng);
    let mut after_2_rng = Marsaglia::seeded(741103597);
    let _ = extrude_draw(&mut after_2_rng);
    let next_after_2 = after_2_rng.next();
    let u2 = extrude_draw(&mut ref_rng);
    let next_after_4 = ref_rng.next();

    // Strict `<`: root_face == u1 must take the 4-draw `else` branch.
    let mut rng_eq = Marsaglia::seeded(741103597);
    let xform_eq = make_xform(0.5, u1);
    let mut state_eq = VariationState::new(&xform_eq, &mut rng_eq);
    let mut p_eq = Point {
        x: 0.2,
        y: -0.3,
        z: 1.25,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p_eq.apply(&xform_eq, &mut rng_eq, &mut state_eq, true);
    assert_eq!(p_eq.z.to_bits(), (0.5 * u2).to_bits());
    assert_eq!(rng_eq.next().to_bits(), next_after_4.to_bits());

    // Strict `<`: root_face == u1.next_up() must take the 2-draw root-face branch and ignore preserve_z.
    let mut rng_gt = Marsaglia::seeded(741103597);
    let xform_gt = make_xform(0.5, u1.next_up());
    let mut state_gt = VariationState::new(&xform_gt, &mut rng_gt);
    let mut p_gt = Point {
        x: 0.2,
        y: -0.3,
        z: 1.25,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p_gt.apply(&xform_gt, &mut rng_gt, &mut state_gt, true);
    assert_eq!(p_gt.z.to_bits(), 0.5_f64.to_bits());
    assert_eq!(rng_gt.next().to_bits(), next_after_2.to_bits());

    // Signed zero: Java `pAmount < 0 ? 0 : pAmount` preserves `-0.0` bits, while `-0.45` yields `+0.0`.
    for (amount, expected_bits) in [
        (-0.0_f64, (-0.0_f64).to_bits()),
        (-0.45_f64, 0.0_f64.to_bits()),
    ] {
        let mut rng_sign = Marsaglia::seeded(741103597);
        let xform_sign = make_xform(amount, 2.0);
        let mut state_sign = VariationState::new(&xform_sign, &mut rng_sign);
        let mut p_sign = Point {
            x: 0.2,
            y: -0.3,
            z: 1.25,
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p_sign.apply(&xform_sign, &mut rng_sign, &mut state_sign, true);
        assert_eq!(p_sign.z.to_bits(), expected_bits);
    }
}

#[cfg(test)]
#[test]
fn flower_db_pins_fold_radius_stem_clamp_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |variations| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations,
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let run = |variations, input: [f64; 3], preserve_z| {
        let mut rng = Marsaglia::seeded(741103597);
        let xform = make_xform(variations);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z)
    };

    // Exact Java formula check with fold and stem_length == 0 (unclamped) vs != 0 (clamped),
    // and verify preserve_z == true does NOT add amount * az.
    let base = VariationKind::FlowerDb {
        petals: 6.0,
        petal_split: 2.3,
        petal_spread: -6.04,
        stem_thickness: 1.0,
        stem_length: 0.0,
        petal_fold_strength: 0.75,
        petal_fold_radius: 0.1,
    };
    let (x0, y0, z0) = run(
        vec![crate::scene::Variation {
            kind: base,
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        false,
    );
    let (x1, y1, z1) = run(
        vec![crate::scene::Variation {
            kind: base,
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        true,
    );
    assert_eq!(
        (x0.to_bits(), y0.to_bits(), z0.to_bits()),
        (x1.to_bits(), y1.to_bits(), z1.to_bits())
    );

    // Exact strict `>` boundary on petal_fold_radius: rnew == radius must not fold.
    let rnew = crate::fast_sqrt::sqrt(x0 * x0 + y0 * y0);
    let (_, _, z_no_fold) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 2.3,
                petal_spread: -6.04,
                stem_thickness: 1.0,
                stem_length: 0.0,
                petal_fold_strength: 0.75,
                petal_fold_radius: rnew,
            },
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        false,
    );
    assert!(z0 > z_no_fold);
    let (_, _, z_zero_strength) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 2.3,
                petal_spread: -6.04,
                stem_thickness: 1.0,
                stem_length: 0.0,
                petal_fold_strength: 0.0,
                petal_fold_radius: 0.0,
            },
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        false,
    );
    assert_eq!(z_no_fold.to_bits(), z_zero_strength.to_bits());

    // Stem clamp: when stem_length > 0 and z <= -stem_length, z clamps to -stem_length.
    let (_, _, z_clamped) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 0.0,
                petal_spread: 1.0,
                stem_thickness: 2.0,
                stem_length: 0.5,
                petal_fold_strength: 0.0,
                petal_fold_radius: 1.0,
            },
            amount: 0.1,
        }],
        [0.2, 0.3, 0.0],
        false,
    );
    assert_eq!(z_clamped.to_bits(), (-0.5_f64).to_bits());

    // Attribute order matters because rnew inspects accumulated pVarTP.x/y.
    let make_fdb_fold = || crate::scene::Variation {
        kind: VariationKind::FlowerDb {
            petals: 6.0,
            petal_split: 0.0,
            petal_spread: 1.0,
            stem_thickness: 1.0,
            stem_length: 0.0,
            petal_fold_strength: 1.5,
            petal_fold_radius: 0.2,
        },
        amount: 0.25,
    };
    let make_lin = || crate::scene::Variation {
        kind: VariationKind::Linear3D,
        amount: 1.0,
    };
    let (_, _, z_lin_first) = run(vec![make_lin(), make_fdb_fold()], [0.6, 0.4, 0.0], false);
    let (_, _, z_fdb_first) = run(vec![make_fdb_fold(), make_lin()], [0.6, 0.4, 0.0], false);
    assert_ne!(z_lin_first.to_bits(), z_fdb_first.to_bits());

    // Strict `>` vs `>=` on petal_fold_radius via signed-zero z:
    // Extrude with amount = -0.0 sets z = -0.0; FlowerDb with stem_thickness = 0.0
    // and (2/r - 1) > 0 does (-0.0) - (+0.0) = -0.0; `>=` would then add `+0.0`,
    // flipping `-0.0` to `+0.0`, while strict `>` preserves `-0.0`.
    let make_signed_zero_fold = |petal_fold_radius| {
        vec![
            crate::scene::Variation {
                kind: VariationKind::Extrude { root_face: 2.0 },
                amount: -0.0,
            },
            crate::scene::Variation {
                kind: VariationKind::FlowerDb {
                    petals: 6.0,
                    petal_split: 0.0,
                    petal_spread: 1.0,
                    stem_thickness: 0.0,
                    stem_length: 0.0,
                    petal_fold_strength: 0.75,
                    petal_fold_radius,
                },
                amount: 0.26,
            },
        ]
    };
    let (xf, yf, zf) = run(make_signed_zero_fold(0.0), [0.6, -0.8, 0.0], false);
    let exact_rnew = crate::fast_sqrt::sqrt(xf * xf + yf * yf);
    assert_ne!(zf.to_bits(), (-0.0_f64).to_bits());
    let (_, _, z_strict_gt) = run(make_signed_zero_fold(exact_rnew), [0.6, -0.8, 0.0], false);
    assert_eq!(z_strict_gt.to_bits(), (-0.0_f64).to_bits());

    // Singular stem cases: r = +0.0 -> -inf, r = -0.0 -> +inf, zero thickness -> NaN,
    // and negative stem_length clamping up to -stem_length > 0.
    let singular_var = |amount, stem_thickness, stem_length| {
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 0.0,
                petal_spread: 1.0,
                stem_thickness,
                stem_length,
                petal_fold_strength: 0.0,
                petal_fold_radius: 1.0,
            },
            amount,
        }]
    };
    let (_, _, z_pos_zero) = run(singular_var(0.0, 1.0, 0.0), [0.5, 0.5, 0.0], false);
    assert_eq!(z_pos_zero, f64::NEG_INFINITY);
    let (_, _, z_neg_zero) = run(singular_var(-0.0, 1.0, 0.0), [0.5, 0.5, 0.0], false);
    assert_eq!(z_neg_zero, f64::INFINITY);
    let (_, _, z_nan) = run(singular_var(0.0, 0.0, 0.0), [0.5, 0.5, 0.0], false);
    assert!(z_nan.is_nan());
    let (_, _, z_neg_stem) = run(singular_var(0.1, 2.0, -0.5), [0.2, 0.3, 0.0], false);
    assert_eq!(z_neg_stem.to_bits(), 0.5_f64.to_bits());
}

#[cfg(test)]
#[test]
fn glynn_sim2_pins_radius_threshold_rng_draws_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_kind = |radius: f64, thickness: f64, contrast: f64, pow: f64, phi1: f64, phi2: f64| {
        let phi10 = std::f64::consts::PI * phi1 / 180.0;
        let phi20 = std::f64::consts::PI * phi2 / 180.0;
        VariationKind::GlynnSim2 {
            radius,
            thickness,
            contrast,
            phi10,
            gamma: thickness * (2.0 * radius + thickness) / (radius + thickness),
            delta: phi20 - phi10,
            abs_pow: pow.abs(),
        }
    };
    let make_xform = |amount, kind| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation { kind, amount }],
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let run = |seed, amount, kind, input: [f64; 3], preserve_z| {
        let mut rng = Marsaglia::seeded(seed);
        let xform = make_xform(amount, kind);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, rng.next())
    };

    // Strict `<`: r == radius (1.0) takes the 1-draw `else` branch, not the 2-draw `circle` branch.
    let mut r1 = Marsaglia::seeded(741103597);
    let draw0 = r1.next();
    let after_1 = r1.next();
    let after_2 = r1.next();

    let kind = make_kind(1.0, 0.1, 0.5, -1.5, 86.28, 150.0);
    let (x_eq, y_eq, z_eq, next_eq) = run(741103597, 0.75, kind, [1.0, 0.0, 1.25], true);
    assert_eq!(next_eq.to_bits(), after_1.to_bits());
    assert_eq!(z_eq.to_bits(), (0.75_f64 * 1.25).to_bits());
    assert_eq!(x_eq.to_bits(), 0.75_f64.to_bits());
    assert_eq!(y_eq.to_bits(), 0.0_f64.to_bits());

    // Inside radius (r < 1.0): consumes 2 draws (first for radius, second for angle) and ignores preserve_z when false.
    let (x_in, y_in, z_in, next_in) = run(741103597, 0.75, kind, [0.5, 0.0, 1.25], false);
    assert_eq!(next_in.to_bits(), after_2.to_bits());
    assert_eq!(z_in.to_bits(), 0.0_f64.to_bits());
    let gamma = 0.1_f64 * (2.0 * 1.0 + 0.1) / (1.0 + 0.1);
    let phi10 = std::f64::consts::PI * 86.28 / 180.0;
    let phi20 = std::f64::consts::PI * 150.0 / 180.0;
    let rc_expected = 1.0 + 0.1 - gamma * draw0;
    let phi_expected = phi10 + (phi20 - phi10) * after_1;
    assert_eq!(
        x_in.to_bits(),
        (0.75 * (rc_expected * crate::fast_sin::cos(phi_expected))).to_bits()
    );
    assert_eq!(
        y_in.to_bits(),
        (0.75 * (rc_expected * crate::fast_sin::sin(phi_expected))).to_bits()
    );

    // Negative radius with pow=2.0 (exact alpha*alpha = 0.25) vs non-integer pow=1.5 (NaN threshold -> else branch).
    let (x_neg_even, _, _, _) = run(
        741103597,
        1.0,
        make_kind(-1.0, 0.1, 0.5, 2.0, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    // draw0 (~0.7516) > 0.5 * (-0.5)^2 (0.125) -> keeps x = 2.0.
    assert_eq!(x_neg_even.to_bits(), 2.0_f64.to_bits());
    let (x_neg_nan, _, _, _) = run(
        741103597,
        1.0,
        make_kind(-1.0, 0.1, 0.5, 1.5, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    // (-0.5)^1.5 is NaN -> `draw0 > NaN` is false -> alpha^2 * x = 0.25 * 2.0 = 0.5.
    assert_eq!(x_neg_nan.to_bits(), 0.5_f64.to_bits());

    // Outside radius (r = 2.0, alpha = 0.5, abs_pow = 0.0 -> pow = 1.0):
    // strict `>` boundary: contrast == draw0 takes the `else` (alpha^2) branch,
    // while contrast == draw0.next_down() takes the identity branch.
    let (x_le, _, _, _) = run(
        741103597,
        1.0,
        make_kind(1.0, 0.1, draw0, 0.0, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    let (x_gt, _, _, _) = run(
        741103597,
        1.0,
        make_kind(1.0, 0.1, draw0.next_down(), 0.0, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    assert_eq!(x_le.to_bits(), 0.5_f64.to_bits());
    assert_eq!(x_gt.to_bits(), 2.0_f64.to_bits());
}

#[cfg(test)]
#[test]
fn lazy_jess_pins_n2_polygon_corner_flip_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_kind = |n: i32, spin: f64, space: f64, corner: i32| {
        let n = n.max(2);
        let vertex =
            std::f64::consts::PI * f64::from(n.wrapping_sub(2)) / f64::from(2i32.wrapping_mul(n));
        let sin_vertex = crate::fast_sin::sin(vertex);
        let pie_slice = std::f64::consts::TAU / f64::from(n);
        let half_slice = pie_slice / 2.0;
        let corner_rotation = f64::from(corner.wrapping_sub(1)) * pie_slice;
        VariationKind::LazyJess {
            n,
            spin,
            space,
            vertex,
            sin_vertex,
            pie_slice,
            half_slice,
            corner_rotation,
        }
    };
    let run = |amount, kind, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z)
    };

    // n == 2 strict `<` boundary: |x| == amount takes the outer space branch; preserve_z adds amount * az.
    let k2 = make_kind(2, std::f64::consts::FRAC_PI_2, 0.5, 3);
    let (xo, yo, zo) = run(1.0, k2, [1.0, 0.0, 1.5], true);
    assert_eq!(xo.to_bits(), 1.5_f64.to_bits());
    assert_eq!(yo.to_bits(), 0.0_f64.to_bits());
    assert_eq!(zo.to_bits(), 1.5_f64.to_bits());

    // n == 2 corner flip: input inside |x| < 1.0 (0.1, 2.0) rotated by pi/2 gives x = -2.0 (|x| >= 1.0),
    // triggering the corner flip (note y -= amount * modulus * sina).
    let (xc, yc, zc) = run(1.0, k2, [0.1, 2.0, 1.5], false);
    assert_eq!(zc.to_bits(), 0.0_f64.to_bits());
    // With spin = pi/2, corner = 3 -> corner_rotation = 2*pi, rotated point flips into corner branch.
    let modulus = crate::fast_sqrt::sqrt(0.1_f64 * 0.1 + 2.0 * 2.0);
    let t1 = crate::fast_atan::atan2(2.0, 0.1) + std::f64::consts::FRAC_PI_2;
    let rx = modulus * crate::fast_sin::cos(t1);
    let ry = modulus * crate::fast_sin::sin(t1);
    let t2 = crate::fast_atan::atan2(ry, rx) - std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU;
    assert_eq!(xc.to_bits(), (modulus * crate::fast_sin::cos(t2)).to_bits());
    assert_eq!(
        yc.to_bits(),
        (-(modulus * crate::fast_sin::sin(t2))).to_bits()
    );

    // n == 4 polygon path: inside, corner flip at (0.75, 0.75) pinning recomputed modulus
    // and second amount multiply, and outer space branch at (3.0, 0.0).
    let k4 = make_kind(4, std::f64::consts::FRAC_PI_4, 0.25, 2);
    let (x4_in, y4_in, z4_in) = run(0.8, k4, [0.1, 0.2, 2.0], true);
    assert_eq!(z4_in.to_bits(), (0.8_f64 * 2.0).to_bits());
    let m_in = crate::fast_sqrt::sqrt(0.1_f64 * 0.1 + 0.2 * 0.2);
    let t_in =
        crate::fast_atan::atan2(0.2, 0.1) + std::f64::consts::FRAC_PI_4 + std::f64::consts::TAU;
    assert_eq!(
        x4_in.to_bits(),
        (0.8 * m_in * crate::fast_sin::cos(t_in)).to_bits()
    );
    assert_eq!(
        y4_in.to_bits(),
        (0.8 * m_in * crate::fast_sin::sin(t_in)).to_bits()
    );

    let (x4_flip, y4_flip, _) = run(0.8, k4, [0.75, 0.75, 0.0], false);
    let m0 = crate::fast_sqrt::sqrt(0.75_f64 * 0.75 + 0.75 * 0.75);
    let t0 =
        crate::fast_atan::atan2(0.75, 0.75) + std::f64::consts::FRAC_PI_4 + std::f64::consts::TAU;
    let rx = 0.8 * m0 * crate::fast_sin::cos(t0);
    let ry = 0.8 * m0 * crate::fast_sin::sin(t0);
    let m1 = crate::fast_sqrt::sqrt(rx * rx + ry * ry);
    let t1 = crate::fast_atan::atan2(ry, rx) - std::f64::consts::FRAC_PI_4
        + std::f64::consts::FRAC_PI_2
        + std::f64::consts::TAU;
    assert_eq!(
        x4_flip.to_bits(),
        (0.8 * m1 * crate::fast_sin::cos(t1)).to_bits()
    );
    assert_eq!(
        y4_flip.to_bits(),
        (-(0.8 * m1 * crate::fast_sin::sin(t1))).to_bits()
    );

    let (x4_out, y4_out, _) = run(0.8, k4, [3.0, 0.0, 0.0], false);
    let expected_out: f64 = 0.8 * (1.0 + 0.25 / 3.0) * 3.0;
    assert_eq!(x4_out.to_bits(), expected_out.to_bits());
    assert_eq!(y4_out.to_bits(), 0.0_f64.to_bits());
}

#[cfg(test)]
#[test]
fn fract_julia_pins_iterate_clip_z_fill_direct_color_and_powers() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_base = || crate::scene::EscapeFract {
        kind: crate::scene::EscapeFractKind::Julia {
            power: 2,
            xseed: 0.35,
            yseed: 0.09,
        },
        max_iter: 100,
        xmin: -1.0,
        xmax: 1.0,
        ymin: -1.2,
        ymax: 1.2,
        direct_color: 1,
        scalez: 1.0,
        clip_iter_min: 4,
        clip_iter_max: -5,
        max_clip_iter: 3,
        scale: 3.8,
        offsetx: 0.0,
        offsety: 0.0,
        offsetz: 0.0,
        z_fill: 0.0,
        z_logscale: 0,
        color_only: 0,
    };
    let run = |seed, amount, fj, input: [f64; 3], start_color, preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                kind: VariationKind::EscapeFract(fj),
                amount,
            }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: start_color,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, p.color, p.hidden, rng.next())
    };

    // color_only = 1 with point (3.0, 0.0): bails out on first nextIteration() (xs=9 >= 4),
    // so Java `while ((currIter++ < pMaxIter) && !bailout())` returns currIter = 2.
    let mut fj = make_base();
    fj.color_only = 1;
    fj.clip_iter_min = 0;
    fj.clip_iter_max = 0;
    fj.max_iter = 10;
    let (x0, y0, z0, c0, hidden0, _) = run(741103597, 1.0, fj, [3.0, 0.0, 5.0], 0.1, true);
    assert!(!hidden0);
    assert_eq!(x0.to_bits(), 0.0_f64.to_bits());
    assert_eq!(y0.to_bits(), 0.0_f64.to_bits());
    let expected_z: f64 = 3.8 * 1.0 * (1.0 / 10.0 * (2.0 / 10.0));
    assert_eq!(z0.to_bits(), expected_z.to_bits()); // also proves preserve_z is ignored!
    assert_eq!(c0.to_bits(), (0.1_f64 + 2.0 / 10.0).to_bits());

    // Clip hides point when iterCount <= clip_iter_min or iterCount >= max_iter + clip_iter_max.
    fj.clip_iter_min = 2;
    let (_, _, _, _, hidden_clip, _) = run(741103597, 1.0, fj, [3.0, 0.0, 0.0], 0.1, false);
    assert!(hidden_clip);
    fj.clip_iter_min = 0;
    fj.clip_iter_max = -8; // max_iter(10) + (-8) == 2 == iterCount -> inclusive upper clip hides!
    let (_, _, _, _, hidden_upper, _) = run(741103597, 1.0, fj, [3.0, 0.0, 0.0], 0.1, false);
    assert!(hidden_upper);

    // Direct color wrap (> 1.0 subtracts 1.0) and strict `z_fill > 1e-8` boundary:
    // z_fill == 1e-8 consumes 0 RNG draws; z_fill == 1e-8.next_up() consumes 1 draw; z_fill == 1.0 consumes 2 draws.
    let mut r_ref = Marsaglia::seeded(741103597);
    let draw0 = r_ref.next();
    let u_interp = r_ref.next();
    let after_2 = r_ref.next();

    let mut fj_eps = make_base();
    fj_eps.color_only = 1;
    fj_eps.clip_iter_min = 0;
    fj_eps.clip_iter_max = 0;
    fj_eps.max_iter = 10;
    fj_eps.z_fill = 1.0e-8;
    let (_, _, _, _, _, next_eps) = run(741103597, 1.0, fj_eps, [3.0, 0.0, 0.0], 0.0, false);
    assert_eq!(next_eps.to_bits(), draw0.to_bits());
    fj_eps.z_fill = 1.0e-8_f64.next_up();
    let (_, _, _, _, _, next_above) = run(741103597, 1.0, fj_eps, [3.0, 0.0, 0.0], 0.0, false);
    assert_eq!(next_above.to_bits(), u_interp.to_bits());

    let mut fj_fill = make_base();
    fj_fill.color_only = 1;
    fj_fill.clip_iter_min = 0;
    fj_fill.clip_iter_max = 0;
    fj_fill.max_iter = 10;
    fj_fill.z_fill = 1.0;
    let (_, _, z_fill_out, c_wrap, hidden_fill, next_rng) =
        run(741103597, 1.0, fj_fill, [3.0, 0.0, 0.0], 0.9, false);
    assert!(!hidden_fill);
    assert_eq!(next_rng.to_bits(), after_2.to_bits());
    assert_eq!(c_wrap.to_bits(), ((0.9_f64 + 0.2) - 1.0).to_bits());
    let z_cur = 3.8 * (0.1 * 0.2);
    let z_prev = 3.8 * (0.1 * 0.1);
    assert_eq!(
        z_fill_out.to_bits(),
        ((z_prev - z_cur) * u_interp + z_cur).to_bits()
    );

    // Powers 2..=6 at (-0.9, 0.5) with default seeds (0.35, 0.09) and max_iter=50:
    // five distinct Java escape counts (6, 5, 7, 4, 51 — where 51 pins max_iter+1 non-escape).
    for (power, expected_iters) in [(2, 6), (3, 5), (4, 7), (5, 4), (6, 51)] {
        let mut fjp = make_base();
        fjp.color_only = 1;
        fjp.clip_iter_min = 0;
        fjp.clip_iter_max = 0;
        fjp.max_iter = 50;
        fjp.kind = crate::scene::EscapeFractKind::Julia {
            power,
            xseed: 0.35,
            yseed: 0.09,
        };
        let (_, _, zp, cp, hp, _) = run(741103597, 1.0, fjp, [-0.9, 0.5, 0.0], 0.0, false);
        assert!(!hp);
        let ratio = f64::from(expected_iters) / 50.0;
        let expected_color = if ratio > 1.0 {
            (ratio - 1.0).clamp(0.0, 1.0)
        } else {
            ratio.clamp(0.0, 1.0)
        };
        assert_eq!(cp.to_bits(), expected_color.to_bits(), "power={power}");
        assert_eq!(
            zp.to_bits(),
            (3.8 * (0.1 * ratio)).to_bits(),
            "power={power}"
        );
    }
}

#[cfg(test)]
#[test]
fn fract_dragon_pins_iterate_z_logscale_clip_and_direct_color() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_base = || crate::scene::EscapeFract {
        kind: crate::scene::EscapeFractKind::Dragon {
            xseed: 1.4,
            yseed: 0.85,
        },
        max_iter: 100,
        xmin: -0.25,
        xmax: 1.2,
        ymin: -0.75,
        ymax: 0.75,
        direct_color: 1,
        scalez: 1.0,
        clip_iter_min: 0,
        clip_iter_max: 0,
        max_clip_iter: 3,
        scale: 5.0,
        offsetx: -0.5,
        offsety: 0.0,
        offsetz: 0.0,
        z_fill: 0.0,
        z_logscale: 1,
        color_only: 1,
    };
    let run = |seed, amount, fd, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                kind: VariationKind::EscapeFract(fd),
                amount,
            }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.0,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, p.color, p.hidden)
    };

    // Independent Java 9.20 reference vector: (0.5, 0.5) with default dragon seeds (1.4, 0.85)
    // and max_iter=100 escapes at currIter=61; verify exact z_logscale=1 (Temurin 8u512 Z bits
    // 0x3fb3daf3e6123db8), direct_color, and preserve_z independence.
    let expected_iters = 61i32;
    let mut fd = make_base();
    let (_, _, z_log, c_log, hidden) = run(741103597, 0.75, fd, [0.5, 0.5, 4.0], true);
    assert!(!hidden);
    let expected_z_log =
        5.0 * 0.75 * (1.0 / 10.0 * crate::java_log::log10(1.0 + f64::from(expected_iters) / 100.0));
    assert_eq!(z_log.to_bits(), expected_z_log.to_bits());
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(z_log.to_bits(), 0x3fb3_daf3_e612_3db8_u64);
    assert_eq!(
        c_log.to_bits(),
        (f64::from(expected_iters) / 100.0).to_bits()
    );

    // z_fill == 1.0 with z_logscale == 1 interpolates between log10(1 + iter/max) and log10(1 + (iter-1)/max).
    let mut r_ref = Marsaglia::seeded(741103597);
    let _draw0 = r_ref.next();
    let u_interp = r_ref.next();
    fd.z_fill = 1.0;
    let (_, _, z_log_fill, _, _) = run(741103597, 0.75, fd, [0.5, 0.5, 0.0], false);
    let prev_z_log = 5.0
        * 0.75
        * (1.0 / 10.0 * crate::java_log::log10(1.0 + f64::from(expected_iters - 1) / 100.0));
    assert_eq!(
        z_log_fill.to_bits(),
        ((prev_z_log - expected_z_log) * u_interp + expected_z_log).to_bits()
    );

    // Non-escaping fixed point (0.0, 0.0) returns max_iter + 1 (11 for max_iter=10) and is clipped by clip_iter_max=-1.
    let mut fd_fixed = make_base();
    fd_fixed.max_iter = 10;
    fd_fixed.z_logscale = 0;
    let (_, _, z_fixed, _, hidden_fixed) = run(741103597, 1.0, fd_fixed, [0.0, 0.0, 0.0], false);
    assert!(!hidden_fixed);
    assert_eq!(
        z_fixed.to_bits(),
        (5.0_f64 * (0.1 * (11.0 / 10.0))).to_bits()
    );
    fd_fixed.clip_iter_max = -1;
    let (_, _, _, _, hidden_clipped) = run(741103597, 1.0, fd_fixed, [0.0, 0.0, 0.0], false);
    assert!(hidden_clipped);
}

#[cfg(test)]
#[test]
fn fract_pearls_and_post_curl3d_pin_iterate_singular_origin_and_additive_post() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |variations, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations,
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.0,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, p.color, p.hidden)
    };

    let make_pearls = |max_iter, z_logscale| crate::scene::EscapeFract {
        kind: crate::scene::EscapeFractKind::Pearls {
            xseed: 0.0,
            yseed: -0.31,
        },
        max_iter,
        xmin: -2.0,
        xmax: 2.0,
        ymin: -2.0,
        ymax: 2.0,
        direct_color: 1,
        scalez: 5.0,
        clip_iter_min: 0,
        clip_iter_max: 0,
        max_clip_iter: 3,
        scale: 2.45,
        offsetx: 0.0,
        offsety: 0.0,
        offsetz: 0.14,
        z_fill: 0.0,
        z_logscale,
        color_only: 1,
    };

    // Near-origin (0.05, 0.0) jumps via 1/(xs+ys) on iteration 1 and escapes immediately (currIter=3):
    // iter 0 -> nextIteration sets (cx, cy) = (0, 0.31/0.05 - 0.31*0.05) = (0, 6.1845);
    // iter 1 -> xs+ys still 0.0025 < 4 -> nextIteration updates xs=0, ys=6.1845^2 >= 4;
    // iter 2 -> bailout() true -> while increments currIter to 3 and exits.
    let (_, _, z_p, c_p, h_p) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::EscapeFract(make_pearls(100, 1)),
            amount: 0.5,
        }],
        [0.05, 0.0, 2.0],
        true,
    );
    assert!(!h_p);
    assert_eq!(c_p.to_bits(), (3.0_f64 / 100.0).to_bits());
    let expected_z =
        2.45_f64 * 0.5 * (5.0 / 10.0 * crate::java_log::log10(1.0 + 3.0 / 100.0) + 0.14);
    assert_eq!(z_p.to_bits(), expected_z.to_bits());

    // Exact origin (0.0, 0.0) divides by 0 -> NaN -> bailout (NaN >= 4.0) is false -> returns max_iter + 1 (11).
    let (_, _, z_origin, _, h_origin) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::EscapeFract(make_pearls(10, 0)),
            amount: 1.0,
        }],
        [0.0, 0.0, 0.0],
        false,
    );
    assert!(!h_origin);
    assert_eq!(
        z_origin.to_bits(),
        (2.45_f64 * (0.5 * (11.0 / 10.0) + 0.14)).to_bits()
    );

    // Enforced post curl3D (priority 1) adds curl3D(pVarTP) onto pVarTP rather than replacing it
    // or reading pAffineTP.
    let make_lin = || crate::scene::Variation {
        kind: VariationKind::Linear3D,
        amount: 0.5,
    };
    let make_post_curl = || crate::scene::Variation {
        kind: VariationKind::PostCurl3D {
            cx: 0.2,
            cy: -0.3,
            cz: 0.1,
        },
        amount: 0.8,
    };
    let (px, py, pz, _, _) = run(vec![make_lin(), make_post_curl()], [1.0, -2.0, 0.5], false);
    // After Linear3D(0.5): (vx, vy, vz) = (0.5, -1.0, 0.25).
    let (vx, vy, vz) = (0.5_f64, -1.0_f64, 0.25_f64);
    let r2 = vx * vx + vy * vy + vz * vz;
    let c2 = 0.2_f64 * 0.2 + (-0.3) * (-0.3) + 0.1 * 0.1;
    let r = 0.8 / (r2 * c2 + (2.0 * 0.2) * vx - (2.0 * -0.3) * vy + (2.0 * 0.1) * vz + 1.0);
    assert_eq!(px.to_bits(), (vx + r * (vx + 0.2 * r2)).to_bits());
    assert_eq!(py.to_bits(), (vy + r * (vy - (-0.3) * r2)).to_bits());
    assert_eq!(pz.to_bits(), (vz + r * (vz + 0.1 * r2)).to_bits());

    // Post-stage attribute order: post curl3D before flatten zeroes Z, while flatten before post curl3D leaves curl3D's Z.
    let make_flat = || crate::scene::Variation {
        kind: VariationKind::Flatten,
        amount: 1.0,
    };
    let (_, _, z_curl_then_flat, _, _) = run(
        vec![make_lin(), make_post_curl(), make_flat()],
        [1.0, -2.0, 0.5],
        false,
    );
    let (_, _, z_flat_then_curl, _, _) = run(
        vec![make_lin(), make_flat(), make_post_curl()],
        [1.0, -2.0, 0.5],
        false,
    );
    assert_eq!(z_curl_then_flat.to_bits(), 0.0_f64.to_bits());
    assert_ne!(z_flat_then_curl.to_bits(), 0.0_f64.to_bits());
}

#[cfg(test)]
#[test]
fn hypertile3d2_poincare3d_ovoid3d_taurus_pin_formulas_rng_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |seed, amount, kind, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, rng.next())
    };

    // Hypertile3D2 (p=3, q=7 -> r > 0): consumes exactly 1 RNG draw and ignores preserve_z.
    let mut r_ref = Marsaglia::seeded(741103597);
    let draw0 = r_ref.next();
    let after_1 = r_ref.next();
    let pa = 2.0 * std::f64::consts::PI / 3.0;
    let qa = 2.0 * std::f64::consts::PI / 7.0;
    let r =
        -(crate::fast_sin::cos(pa) - 1.0) / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
    let cx = 1.0 / crate::fast_sqrt::sqrt(1.0 + r);
    let c2 = cx * cx;
    let ht = VariationKind::Hypertile3D2 {
        pa,
        cx,
        c2,
        c2x: 2.0 * cx,
        s2x: 1.0 + c2,
        s2y: 1.0 - c2,
        s2z: 1.0 - c2,
    };
    let (hx0, hy0, hz0, hnext0) = run(741103597, 0.8, ht, [0.4, -0.5, 0.7], false);
    let (hx1, hy1, hz1, _) = run(741103597, 0.8, ht, [0.4, -0.5, 0.7], true);
    assert_eq!(
        (hx0.to_bits(), hy0.to_bits(), hz0.to_bits()),
        (hx1.to_bits(), hy1.to_bits(), hz1.to_bits())
    );
    assert_eq!(hnext0.to_bits(), after_1.to_bits());
    let rint = ((draw0 * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
    let a = f64::from(rint) * pa;
    let r2 = 0.4_f64 * 0.4 + (-0.5) * (-0.5) + 0.7 * 0.7;
    let vr = 0.8 / (c2 * r2 + (2.0 * cx) * 0.4 + 1.0);
    let lx = 0.4 * (1.0 + c2) - cx * (-r2 - 1.0);
    let ly = -0.5 * (1.0 - c2);
    assert_eq!(
        hx0.to_bits(),
        (vr * (lx * crate::fast_sin::cos(a) + ly * crate::fast_sin::sin(a))).to_bits()
    );
    assert_eq!(
        hy0.to_bits(),
        (vr * (ly * crate::fast_sin::cos(a) - lx * crate::fast_sin::sin(a))).to_bits()
    );
    assert_eq!(hz0.to_bits(), (vr * (0.7 * (1.0 - c2))).to_bits());

    // Poincare3D: nonzero (r, a, b) with 0 RNG draws and preserve_z ignored.
    let ah = 0.3 * std::f64::consts::FRAC_PI_2;
    let bh = -0.4 * std::f64::consts::FRAC_PI_2;
    let pcx = -0.25 * crate::fast_sin::cos(ah) * crate::fast_sin::cos(bh);
    let pcy = 0.25 * crate::fast_sin::sin(ah) * crate::fast_sin::cos(bh);
    let pcz = -0.25 * crate::fast_sin::sin(bh);
    let pc2 = pcx * pcx + pcy * pcy + pcz * pcz;
    let p3d = VariationKind::Poincare3D {
        cx: pcx,
        cy: pcy,
        cz: pcz,
        c2: pc2,
        c2x: 2.0 * pcx,
        c2y: 2.0 * pcy,
        c2z: 2.0 * pcz,
        s2x: pcx * pcx - pcy * pcy - pcz * pcz + 1.0,
        s2y: pcy * pcy - pcx * pcx - pcz * pcz + 1.0,
        s2z: pcz * pcz - pcy * pcy - pcx * pcx + 1.0,
    };
    let (px0, py0, pz0, pnext) = run(741103597, 0.6, p3d, [0.4, -0.5, 0.7], false);
    let (px1, py1, pz1, _) = run(741103597, 0.6, p3d, [0.4, -0.5, 0.7], true);
    assert_eq!(pnext.to_bits(), draw0.to_bits());
    assert_eq!(
        (px0.to_bits(), py0.to_bits(), pz0.to_bits()),
        (px1.to_bits(), py1.to_bits(), pz1.to_bits())
    );
    let d = 0.6 / (pc2 * r2 - 2.0 * pcx * 0.4 - 2.0 * pcy * (-0.5) - 2.0 * pcz * 0.7 + 1.0);
    assert_eq!(
        pz0.to_bits(),
        (d * (0.7 * (pcz * pcz - pcy * pcy - pcx * pcx + 1.0)
            + pcz * (2.0 * pcy * (-0.5) + 2.0 * pcx * 0.4 - r2 - 1.0)))
            .to_bits()
    );

    // Ovoid3D: SMALL_EPSILON (1e-300) keeps exact origin finite (0, 0, 0), and scales nonzero point.
    let ov = VariationKind::Ovoid3D {
        x: 0.5,
        y: 1.25,
        z: -0.75,
    };
    let (ox0, oy0, oz0, _) = run(741103597, 1.0, ov, [0.0, 0.0, 0.0], true);
    assert_eq!(
        (ox0.to_bits(), oy0.to_bits(), oz0.to_bits()),
        (0.0_f64.to_bits(), 0.0_f64.to_bits(), 0.0_f64.to_bits())
    );
    let (ox, oy, oz, _) = run(741103597, -0.4, ov, [1.0, 2.0, 2.0], true);
    let r_ov = -0.4_f64 / (9.0 + 1.0e-300);
    assert_eq!(ox.to_bits(), (1.0 * r_ov * 0.5).to_bits());
    assert_eq!(oy.to_bits(), (2.0 * r_ov * 1.25).to_bits());
    assert_eq!(oz.to_bits(), (2.0 * r_ov * -0.75).to_bits());

    // Taurus: z += amount * (sor * cy) + ((1.0 - sor) * ay) — amount does NOT multiply (1.0 - sor) * ay.
    let tau = VariationKind::Taurus {
        r: 3.0,
        n: 5.0,
        inv: 1.5,
        sor: 0.4,
    };
    let (tx0, ty0, tz0, _) = run(741103597, 0.25, tau, [0.6, -0.8, 1.5], false);
    let (tx1, ty1, tz1, _) = run(741103597, 0.25, tau, [0.6, -0.8, 1.5], true);
    assert_eq!(
        (tx0.to_bits(), ty0.to_bits(), tz0.to_bits()),
        (tx1.to_bits(), ty1.to_bits(), tz1.to_bits())
    );
    let ir = (1.5 * 3.0) + ((1.0 - 1.5) * (3.0 * crate::fast_sin::cos(5.0 * 0.6)));
    assert_eq!(
        tx0.to_bits(),
        (0.25 * (crate::fast_sin::cos(0.6) * (ir + crate::fast_sin::sin(-0.8)))).to_bits()
    );
    assert_eq!(
        ty0.to_bits(),
        (0.25 * (crate::fast_sin::sin(0.6) * (ir + crate::fast_sin::sin(-0.8)))).to_bits()
    );
    assert_eq!(
        tz0.to_bits(),
        (0.25 * (0.4 * crate::fast_sin::cos(-0.8)) + ((1.0 - 0.4) * -0.8)).to_bits()
    );
}

#[test]
fn bubble_t3d_pins_stripes_holes_blur_exponent_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |amount, kind, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut point = Point {
            hidden: false,
            palette_color: None,
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        point.apply(&xform, &mut rng, &mut state, preserve_z);
        (point.x, point.y, point.z, rng.next())
    };
    let mut reference_rng = Marsaglia::seeded(741103597);
    let expected_rng_next = reference_rng.next();

    // Case 1: plain bubbleT3D (no stripes, no hole, exponent_z=1.0), pure 3D (preserve_z ignored), 0 RNG draws.
    let plain = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: std::f64::consts::PI,
        exponent_z: 1.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: 0.0,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: false,
        s: 0.0,
        c: 0.0,
    };
    let (px0, py0, pz0, prng) = run(0.75, plain, [0.8, -0.6, 2.5], false);
    let (px1, py1, pz1, _) = run(0.75, plain, [0.8, -0.6, 2.5], true);
    assert_eq!(prng.to_bits(), expected_rng_next.to_bits());
    assert_eq!(
        (px0.to_bits(), py0.to_bits(), pz0.to_bits()),
        (px1.to_bits(), py1.to_bits(), pz1.to_bits())
    );
    let rad: f64 = (0.8_f64 * 0.8 + (-0.6_f64) * (-0.6)) / 4.0 + 1.0; // 1.25
    assert_eq!(px0.to_bits(), (0.75_f64 * (0.8 / rad)).to_bits());
    assert_eq!(py0.to_bits(), (0.75_f64 * (-0.6 / rad)).to_bits());
    assert_eq!(pz0.to_bits(), (0.75_f64 * (2.0 / rad - 1.0)).to_bits());

    // Case 2: exponent_z > 2.0 takes the atan2(sqr(x^2 + y^2), z) branch with inv_hole=true.
    let angle = (30.0_f64 / 360.0 * std::f64::consts::TAU) / 2.0;
    let exp3 = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: angle,
        exponent_z: 3.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: std::f64::consts::PI - angle,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: true,
        s: 0.0,
        c: 0.0,
    };
    let (ex, ey, ez, _) = run(1.0, exp3, [0.8, -0.6, 0.0], false);
    assert_eq!(ex.to_bits(), (0.8_f64 / rad).to_bits());
    assert_eq!(ey.to_bits(), (-0.6_f64 / rad).to_bits());
    assert_eq!(
        ez.to_bits(),
        (2.0_f64 / crate::fast_pow::pow(rad, 3.0) - 1.0).to_bits()
    );

    // Case 3: stripes with modus_blur=0 zeros out masked stripe points.
    let ang_strip = std::f64::consts::PI / 4.0;
    let masked = VariationKind::BubbleT3D {
        number_of_stripes: 4,
        ratio_of_stripes: 0.5,
        angle_of_hole: std::f64::consts::PI,
        exponent_z: 1.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: 0.0,
        ang_strip1: 0.5 * ang_strip,
        ang_strip2: 2.0 * ang_strip,
        inv_hole: false,
        s: crate::fast_sin::sin(ang_strip),
        c: crate::fast_sin::cos(ang_strip),
    };
    // atan2(1.0, 0.1) ~= 1.471 rad; modulo 2*pi/4 = pi/2 ~= 1.5708 -> 1.471 > 0.5*pi/4 -> zeroed.
    let (mx, my, mz, _) = run(1.0, masked, [1.0, 0.1, 0.5], false);
    assert_eq!((mx, my, mz), (0.0, 0.0, 0.0));

    // Case 4: exponent_z=2 uses exact FastMath.pow(rad, 2) == rad * rad, keeping the point unmasked
    // right on the hole boundary (independent Java 9.20 reference vector).
    let hole_rad =
        std::f64::consts::PI - (93.8570124176146_f64 / 360.0 * std::f64::consts::TAU) / 2.0;
    let exp2_boundary = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: hole_rad,
        exponent_z: 2.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: std::f64::consts::PI - hole_rad,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: false,
        s: 0.0,
        c: 0.0,
    };
    let (bx, by, bz, _) = run(1.0, exp2_boundary, [0.0, 0.8, 0.0], false);
    assert_eq!(bx.to_bits(), 0.0_f64.to_bits());
    assert_eq!(by.to_bits(), 0.689655172413793_f64.to_bits());
    assert_eq!(bz.to_bits(), 0.48632580261593295_f64.to_bits());

    // Case 5: inv_hole with modus_blur=1 at (0, 20) enters inverse-hole blur on a nonzero point.
    let inv_angle = (25.0_f64 / 360.0 * std::f64::consts::TAU) / 2.0;
    let inv_blur = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: inv_angle,
        exponent_z: 1.0,
        symmetry_z: 0,
        modus_blur: 1,
        ang_hole_comp: std::f64::consts::PI - inv_angle,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: true,
        s: 0.0,
        c: 0.0,
    };
    let (ix, iy, iz, _) = run(1.0, inv_blur, [0.0, 20.0, 0.0], false);
    assert!(ix == 0.0 && iy.is_finite() && iy != 0.0 && iz.is_finite() && iz != 0.0);
}

#[test]
fn brownian_js_pins_canvas_cycling_line_dot_rng_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |kind, amount| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation { kind, amount }],
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };

    // Level 1 produces 2 segments; canvas cycles 0 -> 1 -> 0 across successive calls.
    let canvas = BrownianCanvas::new(1, 3.0, 644);
    assert_eq!(canvas.segments.len(), 2);
    assert_eq!(canvas.segments[0][0], 0.0);
    assert_eq!(canvas.segments[0][1], 0.0);
    assert_eq!(canvas.segments[0][2], canvas.segments[1][0]);
    assert_eq!(canvas.segments[0][3], canvas.segments[1][1]);
    assert_eq!(canvas.segments[1][2], 0.0);
    assert_eq!(canvas.segments[1][3], 0.0);

    // Line-only mode with preserve_z toggle: preserve_z adds amount * az (VARTYPE_2D).
    let line_kind = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: 644,
        line_thickness: 0.005,
        point_thickness: 0.03,
        line_threshold: 1.0,
        point_threshold: 1.0,
    };
    let xform = make_xform(line_kind, 0.75);
    let mut rng0 = Marsaglia::seeded(741103597);
    let mut state0 = VariationState::new(&xform, &mut rng0);
    let mut p0 = Point {
        x: 0.2,
        y: -0.3,
        z: 1.5,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p0.apply(&xform, &mut rng0, &mut state0, false);

    let mut rng1 = Marsaglia::seeded(741103597);
    let mut state1 = VariationState::new(&xform, &mut rng1);
    let mut p1 = Point {
        x: 0.2,
        y: -0.3,
        z: 1.5,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p1.apply(&xform, &mut rng1, &mut state1, true);
    assert_eq!(p0.x.to_bits(), p1.x.to_bits());
    assert_eq!(p0.y.to_bits(), p1.y.to_bits());
    assert_eq!(p0.z.to_bits(), 0.0_f64.to_bits());
    assert_eq!(p1.z.to_bits(), (0.75_f64 * 1.5).to_bits());

    // Line-only with thickness != 0 consumes 4 RNG draws (rnd + d + 2 thickness);
    // Point-only with point_thickness == 0 consumes 1 RNG draw (rnd only).
    let mut ref_rng = Marsaglia::seeded(741103597);
    for _ in 0..4 {
        let _ = ref_rng.next();
    }
    assert_eq!(rng0.next().to_bits(), ref_rng.next().to_bits());

    let dot_zero = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: 644,
        line_thickness: 0.005,
        point_thickness: 0.0,
        line_threshold: 0.0,
        point_threshold: 1.0,
    };
    let xform_dot = make_xform(dot_zero, 1.0);
    let mut rng_d = Marsaglia::seeded(741103597);
    let mut state_d = VariationState::new(&xform_dot, &mut rng_d);
    let mut pd = Point {
        x: 0.2,
        y: -0.3,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pd.apply(&xform_dot, &mut rng_d, &mut state_d, false);
    assert_eq!(pd.x.to_bits(), canvas.segments[0][0].to_bits());
    assert_eq!(pd.y.to_bits(), canvas.segments[0][1].to_bits());
    let mut ref_d = Marsaglia::seeded(741103597);
    let _ = ref_d.next();
    assert_eq!(rng_d.next().to_bits(), ref_d.next().to_bits());
    // Second call advances to segment 1; third call wraps back to segment 0.
    pd.apply(&xform_dot, &mut rng_d, &mut state_d, false);
    assert_eq!(pd.x.to_bits(), canvas.segments[1][0].to_bits());
    assert_eq!(pd.y.to_bits(), canvas.segments[1][1].to_bits());
    pd.apply(&xform_dot, &mut rng_d, &mut state_d, false);
    assert_eq!(pd.x.to_bits(), canvas.segments[0][0].to_bits());
    assert_eq!(pd.y.to_bits(), canvas.segments[0][1].to_bits());

    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for seed = i32::MIN,
    // level = 1, variation = 3.0 across 3 calls (seg 0 -> seg 1 -> wraparound seg 0).
    let min_seed_kind = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: i32::MIN,
        line_thickness: 0.005,
        point_thickness: 0.0,
        line_threshold: 0.0,
        point_threshold: 1.0,
    };
    let xform_min = make_xform(min_seed_kind, 1.0);
    let mut rng_m = Marsaglia::seeded(741103597);
    let mut state_m = VariationState::new(&xform_min, &mut rng_m);
    let mut pm = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pm.apply(&xform_min, &mut rng_m, &mut state_m, false);
    assert_eq!((pm.x.to_bits(), pm.y.to_bits()), (0, 0));
    pm.apply(&xform_min, &mut rng_m, &mut state_m, false);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        (pm.x.to_bits(), pm.y.to_bits()),
        (0xc003_c77d_6d03_ebc2, 0x3f78_4dec_5909_4abe)
    );
    assert!(pm.x != 0.0 && pm.y != 0.0);
    pm.apply(&xform_min, &mut rng_m, &mut state_m, false);
    assert_eq!((pm.x.to_bits(), pm.y.to_bits()), (0, 0));

    // Zero show weights (show_lines = show_points = 0 -> NaN thresholds) output (0, 0)
    // while advancing the canvas and consuming the single selection RNG draw.
    let zero_show = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: 644,
        line_thickness: 0.005,
        point_thickness: 0.03,
        line_threshold: f64::NAN,
        point_threshold: f64::NAN,
    };
    let xform_z = make_xform(zero_show, 1.0);
    let mut rng_z = Marsaglia::seeded(741103597);
    let mut state_z = VariationState::new(&xform_z, &mut rng_z);
    let mut pz = Point {
        x: 0.5,
        y: -0.5,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pz.apply(&xform_z, &mut rng_z, &mut state_z, false);
    assert_eq!((pz.x.to_bits(), pz.y.to_bits()), (0, 0));
    let mut ref_z = Marsaglia::seeded(741103597);
    let _ = ref_z.next();
    assert_eq!(rng_z.next().to_bits(), ref_z.next().to_bits());
}

#[test]
fn obj_mesh_wf_default_cube_pins_scale_offset_rng_and_ignores_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |amount, scale, offset, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                kind: VariationKind::ObjMeshWf { scale, offset },
                amount,
            }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut point = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        point.apply(&xform, &mut rng, &mut state, preserve_z);
        (point.x, point.y, point.z, rng.next())
    };
    let (x0, y0, z0, rng0) = run(
        0.8,
        [1.5, 0.75, 2.0],
        [0.2, -0.3, 0.5],
        [0.4, -0.6, 3.0],
        false,
    );
    let (x1, y1, z1, rng1) = run(
        0.8,
        [1.5, 0.75, 2.0],
        [0.2, -0.3, 0.5],
        [0.4, -0.6, 3.0],
        true,
    );
    assert_eq!(
        (x0.to_bits(), y0.to_bits(), z0.to_bits(), rng0.to_bits()),
        (x1.to_bits(), y1.to_bits(), z1.to_bits(), rng1.to_bits())
    );
    // Independent JWildfire 9.20 reference bits for OBJMeshWFFunc default cube.
    assert_eq!(x0.to_bits(), 0xbfe1_570c_2c32_a8d9);
    assert_eq!(y0.to_bits(), 0x3fd7_0a3d_6666_6667);
    assert_eq!(z0.to_bits(), 0xbff0_00cb_12fd_4fe0);
    let mut ref_rng = Marsaglia::seeded(741103597);
    for _ in 0..3 {
        let _ = ref_rng.next();
    }
    assert_eq!(rng0.to_bits(), ref_rng.next().to_bits());
}

#[test]
fn obj_mesh_primitive_wf_propagates_errors_cancellation_and_selector_bounds() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |primitive, subdiv_level, subdiv_smooth_passes| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation {
            amount: 1.0,
            kind: VariationKind::ObjMeshPrimitiveWf {
                primitive,
                scale: [1.0; 3],
                offset: [0.0; 3],
                subdiv_level,
                subdiv_smooth_passes,
                subdiv_smooth_lambda: 0.42,
                subdiv_smooth_mu: -0.45,
            },
        }],
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let mut rng = Marsaglia::seeded(741103597);
    // Direct Rust scene initialization propagates mandelbulb and budget errors instead of cube fallback.
    assert!(VariationState::try_new(&make_xform(24, 0, 12), &mut rng, &|| false).is_err());
    assert!(VariationState::try_new(&make_xform(25, 3, 12), &mut rng, &|| false).is_err());
    // Cancellation aborts mesh construction cleanly.
    assert_eq!(
        VariationState::try_new(&make_xform(11, 2, 12), &mut rng, &|| true)
            .err()
            .as_deref(),
        Some("render cancelled")
    );
    // XML selector FTOI boundaries, primitive_reference hex validation, mixed ordinary+final budget,
    // and smoothing work budget.
    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let with_prim = |attrs: &str| {
        base.replace(
            "linear3D=\"1\"",
            &format!("linear3D=\"0.35\" obj_mesh_primitive_wf=\"0.65\" {attrs}"),
        )
    };
    let parse_solid =
        |xml: &str| crate::solid_still::prepare(xml, crate::scene::StillContract::LINUX_CORPUS);
    assert!(parse_solid(&with_prim("obj_mesh_primitive_wf_primitive=\"23.5\"")).is_err());
    let drop_xml = with_prim("obj_mesh_primitive_wf_primitive=\"24.5\"");
    assert!(parse_solid(&drop_xml).is_ok());
    let drop_doc = roxmltree::Document::parse(&drop_xml).expect("valid xml");
    let drop_scene = crate::scene::parse_still_root(
        drop_doc.root_element(),
        crate::scene::StillContract::LINUX_CORPUS,
        true,
        |_, _| true,
    )
    .expect("drop");
    assert_eq!(
        drop_scene.layers[0]
            .transforms
            .iter()
            .flat_map(|t| &t.variations)
            .find_map(|v| match v.kind {
                VariationKind::ObjMeshPrimitiveWf { primitive, .. } => Some(primitive),
                _ => None,
            }),
        Some(25)
    );
    assert!(parse_solid(&with_prim("obj_mesh_primitive_wf_primitive=\"1e20\"")).is_ok());
    assert!(parse_solid(&with_prim("obj_mesh_primitive_wf_primitive=\"-1e20\"")).is_ok());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive_reference=\"F\""
    ))
    .is_err());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive_reference=\"GG\""
    ))
    .is_err());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive_reference=\"0aFF\""
    ))
    .is_ok());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive=\"0\" obj_mesh_primitive_wf_subdiv_level=\"4\" obj_mesh_primitive_wf_subdiv_smooth_passes=\"24\""
    ))
    .is_err());
    let mixed_budget = with_prim(
        "obj_mesh_primitive_wf_primitive=\"0\" obj_mesh_primitive_wf_subdiv_level=\"4\" obj_mesh_primitive_wf_subdiv_smooth_passes=\"0\"",
    )
    .replace(
        "</flame>",
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"0.0\" obj_mesh_primitive_wf=\"1\" obj_mesh_primitive_wf_primitive=\"25\" obj_mesh_primitive_wf_subdiv_level=\"2\" obj_mesh_primitive_wf_subdiv_smooth_passes=\"0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    assert!(parse_solid(&mixed_budget).is_err());
}

#[test]
fn parplot2d_wf_pins_solid_modes_color_modes_preserve_z_and_error_bounds() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let preset = crate::formula::parplot2d_preset(35);
    let formulas = vec![
        crate::formula::CompiledFormula::compile(preset.xformula, "u", "v").unwrap(),
        crate::formula::CompiledFormula::compile(preset.yformula, "u", "v").unwrap(),
        crate::formula::CompiledFormula::compile(preset.zformula, "u", "v").unwrap(),
    ];
    let make_xform = |solid, direct_color, color_mode, bad_idx| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation {
            amount: 0.75,
            kind: VariationKind::ParPlot2dWf {
                x_formula: if bad_idx { 9 } else { 0 },
                y_formula: 1,
                z_formula: 2,
                umin: preset.umin,
                du: preset.umax - preset.umin,
                vmin: preset.vmin,
                dv: preset.vmax - preset.vmin,
                params: preset.params,
                direct_color,
                color_mode,
                solid,
            },
        }],
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: formulas.clone(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let mut rng = Marsaglia::seeded(741103597);
    assert!(VariationState::try_new(&make_xform(1, 1, 3, true), &mut rng, &|| false).is_err());

    // solid=1 consumes 2 RNG draws and ignores preserve_z.
    let run_case = |solid, direct_color, color_mode, preserve_z| {
        let xf = make_xform(solid, direct_color, color_mode, false);
        let mut r = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut r);
        let mut pt = Point {
            x: 0.4,
            y: 0.6,
            z: 3.0,
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut r, &mut st, preserve_z);
        (pt.x, pt.y, pt.z, pt.color, r.next())
    };
    let s1_a = run_case(1, 1, 3, false);
    let s1_b = run_case(1, 1, 3, true);
    assert_eq!(
        (
            s1_a.0.to_bits(),
            s1_a.1.to_bits(),
            s1_a.2.to_bits(),
            s1_a.3.to_bits(),
            s1_a.4.to_bits()
        ),
        (
            s1_b.0.to_bits(),
            s1_b.1.to_bits(),
            s1_b.2.to_bits(),
            s1_b.3.to_bits(),
            s1_b.4.to_bits()
        )
    );
    let mut ref_rng = Marsaglia::seeded(741103597);
    let _ = ref_rng.next();
    let _ = ref_rng.next();
    assert_eq!(s1_a.4.to_bits(), ref_rng.next().to_bits());

    // solid=0 consumes 0 RNG draws and uses affine (x, y) directly.
    let s0_u = run_case(0, 1, 1, false);
    let s0_v = run_case(0, 1, 2, false);
    let s0_uv = run_case(0, 1, 3, false);
    let s0_cm = run_case(0, 1, 0, false);
    let mut ref_zero = Marsaglia::seeded(741103597);
    assert_eq!(s0_u.4.to_bits(), ref_zero.next().to_bits());
    assert!((s0_u.3 - 0.4).abs() < 1e-12);
    assert!((s0_v.3 - 0.6).abs() < 1e-12);
    assert!((s0_uv.3 - 0.24).abs() < 1e-12);
    // CM_COLORMAP with inactive colormap preserves incoming color (clamped to [0, 1]).
    assert_eq!(s0_cm.3.to_bits(), 0.25_f64.to_bits());
    // direct_color <= 0 leaves incoming color untouched, negative solid still draws 2 RNGs.
    let s_neg_nodc = run_case(-1, 0, 1, false);
    assert_eq!(s_neg_nodc.3.to_bits(), 0.25_f64.to_bits());
    assert_eq!(s_neg_nodc.4.to_bits(), s1_a.4.to_bits());
    // Zero-width u/v bounds preserve NaN through color clamp.
    let mut zero_xf = make_xform(0, 1, 1, false);
    if let VariationKind::ParPlot2dWf { ref mut du, .. } = zero_xf.variations[0].kind {
        *du = 0.0;
    }
    let mut r_nan = Marsaglia::seeded(741103597);
    let mut st_nan = VariationState::new(&zero_xf, &mut r_nan);
    let mut pt_nan = Point {
        x: 0.4,
        y: 0.6,
        z: 0.0,
        color: 0.25,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt_nan.apply(&zero_xf, &mut r_nan, &mut st_nan, false);
    assert!(pt_nan.color.is_nan());
    // Non-UTF-8 hex in discarded xformula/preset_id_reference succeeds when preset_id >= 0,
    // reversed bounds swap cleanly, and aggregate scene plot op budget fails closed.
    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid =
        |xml: &str| crate::solid_still::prepare(xml, crate::scene::StillContract::LINUX_CORPUS);
    let non_utf8_preset = base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" parplot2d_wf=\"0.65\" parplot2d_wf_preset_id=\"35\" parplot2d_wf_xformula=\"FF\" parplot2d_wf_preset_id_reference=\"FF\" parplot2d_wf_umin=\"2.0\" parplot2d_wf_umax=\"-2.0\"",
    );
    assert!(parse_solid(&non_utf8_preset).is_ok());
    let heavy_expr = std::iter::repeat_n("sin(u)", 120)
        .collect::<Vec<_>>()
        .join("+");
    let heavy_hex: String = heavy_expr.bytes().map(|b| format!("{b:02X}")).collect();
    let final_heavy = format!(
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"0.0\" parplot2d_wf=\"1\" parplot2d_wf_umin=\"0\" parplot2d_wf_umax=\"1\" parplot2d_wf_vmin=\"0\" parplot2d_wf_vmax=\"1\" parplot2d_wf_xformula=\"{heavy_hex}\" parplot2d_wf_yformula=\"{heavy_hex}\" parplot2d_wf_zformula=\"{heavy_hex}\" coefs=\"1 0 0 1 0 0\" />\n"
    );
    let over_budget = base.replace("</flame>", &(final_heavy.repeat(3) + "</flame>"));
    assert!(parse_solid(&over_budget).is_err());
}

#[test]
fn polarplot3d_and_yplot3d_pin_empty_formula_modes_and_bounds() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |kind, formulas| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation { amount: 0.8, kind }],
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: formulas,
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let mut rng = Marsaglia::seeded(741103597);
    // Out-of-bounds formula indices propagate errors from VariationState::try_new.
    assert!(VariationState::try_new(
        &make_xform(
            VariationKind::PolarPlot3dWf {
                formula: Some(0),
                tmin: -1.0,
                dt: 2.0,
                umin: -1.0,
                du: 2.0,
                rmin: -2.0,
                dr: 4.0,
                cylindrical: 0,
                params: [0.0; 6],
                direct_color: 1,
                color_mode: 2,
            },
            Vec::new(),
        ),
        &mut rng,
        &|| false,
    )
    .is_err());
    assert!(VariationState::try_new(
        &make_xform(
            VariationKind::YPlot3dWf {
                formula: Some(0),
                xmin: -1.0,
                dx: 2.0,
                ymin: -1.0,
                dy: 2.0,
                zmin: -2.0,
                dz: 4.0,
                params: [0.0; 6],
                direct_color: 1,
                color_mode: 3,
            },
            Vec::new(),
        ),
        &mut rng,
        &|| false,
    )
    .is_err());

    // Empty formula (None) is a pure no-op consuming 0 RNG draws for both variations.
    for kind in [
        VariationKind::PolarPlot3dWf {
            formula: None,
            tmin: -1.0,
            dt: 2.0,
            umin: -1.0,
            du: 2.0,
            rmin: -2.0,
            dr: 4.0,
            cylindrical: 0,
            params: [0.0; 6],
            direct_color: 1,
            color_mode: 2,
        },
        VariationKind::YPlot3dWf {
            formula: None,
            xmin: -1.0,
            dx: 2.0,
            ymin: -1.0,
            dy: 2.0,
            zmin: -2.0,
            dz: 4.0,
            params: [0.0; 6],
            direct_color: 1,
            color_mode: 3,
        },
    ] {
        let xf = make_xform(kind, Vec::new());
        let mut r = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut r);
        let mut pt = Point {
            x: 0.4,
            y: 0.6,
            z: 1.2,
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut r, &mut st, true);
        let mut ref_r = Marsaglia::seeded(741103597);
        assert_eq!(r.next().to_bits(), ref_r.next().to_bits());
        assert_eq!((pt.x, pt.y, pt.z, pt.color), (0.0, 0.0, 0.0, 0.25));
    }

    // PolarPlot3dWf default color_mode (e.g. 99) leaves color unchanged, whereas YPlot3dWf
    // default color_mode falls back to CM_Z.
    let f_polar = crate::formula::CompiledFormula::compile("1.0", "t", "u").unwrap();
    let xf_polar = make_xform(
        VariationKind::PolarPlot3dWf {
            formula: Some(0),
            tmin: 0.0,
            dt: 2.0,
            umin: 0.0,
            du: 2.0,
            rmin: -2.0,
            dr: 4.0,
            cylindrical: 1,
            params: [0.0; 6],
            direct_color: 1,
            color_mode: 99,
        },
        vec![f_polar],
    );
    let mut r = Marsaglia::seeded(741103597);
    let mut st = VariationState::new(&xf_polar, &mut r);
    let mut pt = Point {
        x: 0.0,
        y: 0.0,
        z: 3.0,
        color: 0.3,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt.apply(&xf_polar, &mut r, &mut st, true);
    assert_eq!(pt.color.to_bits(), 0.3_f64.to_bits());

    // YPlot3dWf unknown color_mode (99) falls back to CM_Z (3).
    let run_yplot_cm = |color_mode| {
        let f = crate::formula::CompiledFormula::compile("x+z", "x", "z").unwrap();
        let xf = make_xform(
            VariationKind::YPlot3dWf {
                formula: Some(0),
                xmin: -1.0,
                dx: 2.0,
                ymin: -1.0,
                dy: 2.0,
                zmin: -2.0,
                dz: 4.0,
                params: [0.0; 6],
                direct_color: 1,
                color_mode,
            },
            vec![f],
        );
        let mut r = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut r);
        let mut p = Point {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.3,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xf, &mut r, &mut st, false);
        p.color.to_bits()
    };
    assert_eq!(run_yplot_cm(99), run_yplot_cm(3));

    // XML reader cases: empty vs whitespace-only formula, nonnegative preset overriding
    // non-UTF-8 formula resource, and missing referenced PolarPlot param without preset.
    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid =
        |xml: &str| crate::solid_still::prepare(xml, crate::scene::StillContract::LINUX_CORPUS);
    let polar_empty = base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" polarplot3d_wf=\"0.65\" polarplot3d_wf_tmin=\"-1\" polarplot3d_wf_tmax=\"1\" polarplot3d_wf_umin=\"-1\" polarplot3d_wf_umax=\"1\" polarplot3d_wf_cylindrical=\"0\" polarplot3d_wf_formula=\"\"",
    );
    assert!(parse_solid(&polar_empty).is_ok());
    assert!(parse_solid(&polar_empty.replace(
        "polarplot3d_wf_formula=\"\"",
        "polarplot3d_wf_formula=\"20\""
    ))
    .is_err());
    let yplot_empty = base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" yplot3d_wf=\"0.65\" yplot3d_wf_xmin=\"-1\" yplot3d_wf_xmax=\"1\" yplot3d_wf_ymin=\"-1\" yplot3d_wf_ymax=\"1\" yplot3d_wf_formula=\"\"",
    );
    assert!(parse_solid(&yplot_empty).is_ok());
    assert!(parse_solid(
        &yplot_empty.replace("yplot3d_wf_formula=\"\"", "yplot3d_wf_formula=\"20\"")
    )
    .is_err());
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" polarplot3d_wf=\"0.65\" polarplot3d_wf_preset_id=\"6\" polarplot3d_wf_formula=\"FF\"",
    ))
    .is_ok());
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" yplot3d_wf=\"0.65\" yplot3d_wf_preset_id=\"3\" yplot3d_wf_formula=\"FF\"",
    ))
    .is_ok());
    // "param_a+t" in hex = 706172616D5F612B74; missing param_a fails closed without preset_id.
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" polarplot3d_wf=\"0.65\" polarplot3d_wf_tmin=\"-1\" polarplot3d_wf_tmax=\"1\" polarplot3d_wf_umin=\"-1\" polarplot3d_wf_umax=\"1\" polarplot3d_wf_cylindrical=\"0\" polarplot3d_wf_formula=\"706172616D5F612B74\"",
    ))
    .is_err());
}

#[test]
fn waves2b_pins_normal_post_safediv_sgn_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |variations, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations,
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xform, &mut rng);
        let mut pt = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xform, &mut rng, &mut st, preserve_z);
        (pt.x, pt.y, pt.z)
    };
    let w = crate::scene::Waves2B {
        freqx: 1.75,
        freqy: 2.25,
        pwx: 1.3,
        pwy: -0.8,
        six: 2.0 - 0.5,
        scaleinfx: 0.5,
        siy: 0.75 - 1.5,
        scaleinfy: 1.5,
        unity: 1.2,
    };
    // Match independent Java 9.20 reference bits (normal + preserve_z; note Point::apply starts var at 0).
    let (nx, ny, nz) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::Waves2B(w),
            amount: 0.65,
        }],
        [0.4, -0.6, 1.5],
        true,
    );
    assert_eq!((nx + 0.1).to_bits(), 0xbfe235d57d88ba5d, "waves2b normal x");
    assert_eq!((ny - 0.2).to_bits(), 0xbff3092fd26d1af0, "waves2b normal y");
    assert_eq!((nz + 0.3).to_bits(), 0x3ff4666666666667, "waves2b normal z");

    // safediv branch (unity = -0.5 < 1e-10) + sgn(-0.0) == +1.0.
    let w_safe = crate::scene::Waves2B {
        freqx: 1.5,
        freqy: 2.5,
        pwx: 1.0,
        pwy: 1.0,
        six: 1.0,
        scaleinfx: 1.0,
        siy: -0.75,
        scaleinfy: 1.5,
        unity: -0.5,
    };
    let (sx, sy, sz) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::Waves2B(w_safe),
            amount: 0.5,
        }],
        [0.0, -0.0, 2.0],
        true,
    );
    assert_eq!(
        [sx.to_bits(), sy.to_bits(), sz.to_bits()],
        [0xbdd49da7e361ce4c, 0x3df9c511dc3a41e0, 0x3ff0000000000000]
    );

    // Enforced post waves2b (priority 1) snapshots pVarTP before updating x/y/z and respects preserve_z.
    let post_vars = || {
        vec![
            crate::scene::Variation {
                kind: VariationKind::Linear3D,
                amount: 0.5,
            },
            crate::scene::Variation {
                kind: VariationKind::PostWaves2B(w),
                amount: 0.65,
            },
        ]
    };
    let (px0, py0, pz0) = run(post_vars(), [0.8, -1.2, 3.0], false);
    let (px1, py1, pz1) = run(post_vars(), [0.8, -1.2, 3.0], true);
    assert_eq!(
        (px0.to_bits(), py0.to_bits()),
        (px1.to_bits(), py1.to_bits())
    );
    // Linear3D(0.5) turns [0.8, -1.2, 3.0] -> [0.4, -0.6, 1.5]; post waves2b adds (nx, ny, 0.65*1.5).
    assert_eq!(px0.to_bits(), (0.4 + nx).to_bits());
    assert_eq!(py0.to_bits(), (-0.6 + ny).to_bits());
    assert_eq!(pz0.to_bits(), 1.5_f64.to_bits());
    assert_eq!(pz1.to_bits(), (1.5_f64 + 0.65 * 1.5).to_bits());
}

#[test]
fn small_solid_batch_pins_java_reference_bits() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |variations| Transform {
        draw_mode: DrawMode::Normal,
        diffuse_color: false,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations,
        affine_weight: None,
        simplex_amount: None,
        cellular_color: None,
        cubic_color: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
    };
    let run_once = |variations, input: [f64; 3], preserve_z| {
        let xform = make_xform(variations);
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xform, &mut rng);
        let mut pt = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xform, &mut rng, &mut st, preserve_z);
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()]
    };

    // 1. spherical3D_wf non-regular exponent + inverted (invert=2 -> subtract).
    assert_eq!(
        run_once(
            vec![crate::scene::Variation {
                kind: VariationKind::Spherical3DWf {
                    invert: true,
                    exponent: 3.5,
                    regular_form: false,
                },
                amount: 0.75,
            }],
            [0.4, -0.6, 0.8],
            false,
        ),
        [0xbfcd9dc11c6b74df, 0x3fd63650d55097a7, 0xbfdd9dc11c6b74df]
    );

    // 2. waves3_wf sin/cos + exp damping + preserve_z (true vs false).
    let w3_var = || {
        vec![crate::scene::Variation {
            kind: VariationKind::Waves3Wf(crate::scene::Waves3Wf {
                scalex: 0.4,
                scaley: -0.3,
                freqx: 2.1,
                freqy: -1.7,
                use_cos_x: false,
                use_cos_y: true,
                damping_x: crate::fast_ejulia::exp(0.35),
                damping_y: crate::fast_ejulia::exp(-0.25),
            }),
            amount: 0.6,
        }]
    };
    let w3_pz1 = run_once(w3_var(), [0.4, -0.6, 0.8], true);
    let w3_pz0 = run_once(w3_var(), [0.4, -0.6, 0.8], false);
    assert_eq!(
        w3_pz1,
        [0x3fe8eaeb50d93800, 0xbfd62b0e42313df9, 0x3fdeb851eb851eb8]
    );
    assert_eq!(w3_pz0, [w3_pz1[0], w3_pz1[1], 0.0_f64.to_bits()]);

    // 3. waves2_3D normal + enforced post (priority 1).
    let w23_bits = run_once(
        vec![crate::scene::Variation {
            kind: VariationKind::Waves23D {
                freq: 3.2,
                scale: 0.85,
            },
            amount: 0.55,
        }],
        [0.4, -0.6, 0.8],
        false,
    );
    assert_eq!(
        w23_bits,
        [0xbfcc1181b05ab950, 0x3fbe2ce2f62c6d08, 0x3fd2bf87f8a2bcf5]
    );
    let post_w23 = run_once(
        vec![
            crate::scene::Variation {
                kind: VariationKind::Linear3D,
                amount: 1.0,
            },
            crate::scene::Variation {
                kind: VariationKind::PostWaves23D {
                    freq: 3.2,
                    scale: 0.85,
                },
                amount: 0.55,
            },
        ],
        [0.4, -0.6, 0.8],
        false,
    );
    assert_eq!(
        post_w23,
        [
            (0.4 + f64::from_bits(w23_bits[0])).to_bits(),
            (-0.6 + f64::from_bits(w23_bits[1])).to_bits(),
            (0.8 + f64::from_bits(w23_bits[2])).to_bits(),
        ]
    );

    // 4. post_curl3D replaces pVarTP with amount-scaled coefficients and -c2y sign.
    assert_eq!(
        run_once(
            vec![
                crate::scene::Variation {
                    kind: VariationKind::Linear3D,
                    amount: 1.0,
                },
                crate::scene::Variation {
                    kind: VariationKind::NativePostCurl3D {
                        cx: 0.3,
                        cy: -0.4,
                        cz: 0.5,
                    },
                    amount: 0.7,
                },
            ],
            [0.4, -0.6, 0.8],
            false,
        ),
        [0x3fd892dc9917cb77, 0xbfe1a7b9611a7b96, 0x3fe7060475a91171]
    );

    // 5. pre_blur3D 4 consecutive steps from seed 741103597 (pins the Java & 5 slot mask).
    let pb_xform = make_xform(vec![
        crate::scene::Variation {
            kind: VariationKind::PreBlur3D,
            amount: 0.5,
        },
        crate::scene::Variation {
            kind: VariationKind::Linear3D,
            amount: 1.0,
        },
    ]);
    let mut rng = Marsaglia::seeded(741103597);
    let mut st = VariationState::new(&pb_xform, &mut rng);
    let mut pt = Point {
        x: 0.25,
        y: -0.5,
        z: 0.75,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    for _ in 0..4 {
        pt.apply(&pb_xform, &mut rng, &mut st, false);
    }
    assert_eq!(
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
        [0x3fe7faed6a07a3cd, 0xbfe304735e492075, 0x3fd08b76c6f201d2]
    );

    // 6. ztranslate adds amount to z regardless of preserve_z.
    assert_eq!(
        run_once(
            vec![crate::scene::Variation {
                kind: VariationKind::ZTranslate,
                amount: -1.25,
            }],
            [0.4, -0.6, 0.8],
            false,
        ),
        [0.0_f64.to_bits(), 0.0_f64.to_bits(), (-1.25_f64).to_bits()]
    );

    // 7. Tools.FTOI flag rounding and independent per-instance PreBlur3D buffers.
    let xml = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "")
        .replace(
            "linear3D=\"1\"",
            "spherical3D_wf=\"0.5\" spherical3D_wf_invert=\"-1.6\" spherical3D_wf_exponent=\"2.000000005\" waves3_wf=\"0.5\" waves3_wf_use_cos_x=\"2\" waves3_wf_use_cos_y=\"0.6\" waves3_wf_dampx=\"1e-9\"",
        );
    let doc = roxmltree::Document::parse(&xml).expect("valid xml");
    let parsed = crate::scene::parse_still_root(
        doc.root_element(),
        crate::scene::StillContract::LINUX_CORPUS,
        true,
        |k, _| k.starts_with("sld_"),
    )
    .expect("valid solid small-batch xml");
    let vars = &parsed.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::Spherical3DWf { .. }))
        })
        .expect("transform with spherical3D_wf")
        .variations;
    assert!(matches!(
        vars[0].kind,
        VariationKind::Spherical3DWf {
            invert: true,
            regular_form: true,
            ..
        }
    ));
    assert!(matches!(
        vars[1].kind,
        VariationKind::Waves3Wf(crate::scene::Waves3Wf {
            use_cos_x: false,
            use_cos_y: true,
            damping_x,
            ..
        }) if damping_x == 1.0
    ));
    let two_pb = make_xform(vec![
        crate::scene::Variation {
            kind: VariationKind::PreBlur3D,
            amount: 0.4,
        },
        crate::scene::Variation {
            kind: VariationKind::PreBlur3D,
            amount: 0.3,
        },
        crate::scene::Variation {
            kind: VariationKind::Linear3D,
            amount: 1.0,
        },
    ]);
    let mut rng_two = Marsaglia::seeded(741103597);
    let st_two = VariationState::new(&two_pb, &mut rng_two);
    assert_eq!(st_two.pre_blur3d.len(), 2);
    assert_ne!(st_two.pre_blur3d[0].1.draws, st_two.pre_blur3d[1].1.draws);
}

#[test]
fn subflame_wf_pins_java_bits_nested_color_modes_refuse_and_guards() {
    let hex_encode = |s: &str| -> String {
        let mut out = String::with_capacity(s.len() * 2);
        for b in s.as_bytes() {
            out.push_str(&format!("{b:02X}"));
        }
        out
    };
    let pal = "000000".repeat(256);
    let inner_leaf = format!(
        "<flame name=\"leaf\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" preserve_z=\"1\" oversample=\"1\" filter=\"0.4\" quality=\"1\" background=\"0 0 0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.01\">\n  <xform weight=\"0.6\" color=\"0.2\" symmetry=\"0.3\" opacity=\"0.5\" linear3D=\"0.7\" spherical=\"0.3\" coefs=\"0.8 -0.2 0.2 0.8 0.1 -0.15\" />\n  <xform weight=\"0.4\" color=\"0.8\" symmetry=\"-0.2\" opacity=\"0.0\" linear3D=\"1.0\" coefs=\"0.5 0.0 0.0 0.5 -0.2 0.25\" />\n  <xform weight=\"0.5\" color=\"0.65\" symmetry=\"0.1\" linear3D=\"0.5\" ztranslate=\"0.3\" coefs=\"0.7 0.1 -0.1 0.7 0.15 0.05\" />\n  <finalxform weight=\"0.0\" color=\"0.9\" symmetry=\"0.0\" linear3D=\"0.85\" coefs=\"1 0 0 1 0.05 -0.05\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let inner_leaf_hex = hex_encode(&inner_leaf);
    let inner_nested = format!(
        "<flame name=\"mid\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" preserve_z=\"0\" new_linear=\"1\" oversample=\"1\" filter=\"0.4\" quality=\"1\" background=\"0 0 0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.01\">\n  <xform weight=\"0.7\" color=\"0.3\" symmetry=\"0.2\" subflame_wf=\"1.0\" subflame_wf_scale=\"0.75\" subflame_wf_angle=\"25.0\" subflame_wf_offset_x=\"0.1\" subflame_wf_offset_y=\"-0.2\" subflame_wf_offset_z=\"0.05\" subflame_wf_colorscale_z=\"0.3\" subflame_wf_color_mode=\"0\" subflame_wf_flame=\"{inner_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n  <xform weight=\"0.3\" color=\"0.7\" symmetry=\"0.0\" linear3D=\"0.6\" coefs=\"0.6 0.1 -0.1 0.6 0.0 0.1\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let inner_nested_hex = hex_encode(&inner_nested);

    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_"),
        )
    };

    // 1. Pin single-level 5th iteration against Java 9.20 reference bits (including pAmount=2.5 ignored,
    //    scale/angle/offset/colorscale_z, CM_DIRECT, hidden+stochastic skips, and finalxform DIFFUSION default).
    let single_xml = base.replace(
        "linear3D=\"1\"",
        &format!(
            "subflame_wf=\"2.5\" subflame_wf_fx_priority=\"0\" subflame_wf_scale=\"1.35\" subflame_wf_angle=\"37.5\" subflame_wf_offset_x=\"0.25\" subflame_wf_offset_y=\"-0.4\" subflame_wf_offset_z=\"0.15\" subflame_wf_colorscale_z=\"0.6\" subflame_wf_color_mode=\"0\" subflame_wf_flame=\"{inner_leaf_hex}\""
        ),
    );
    let isolate_subflame = |scene: &mut Scene| {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = scene.layers[0]
            .transforms
            .iter_mut()
            .find(|t| {
                t.variations
                    .iter()
                    .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
            })
            .expect("subflame transform");
        xf.variations
            .retain(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }));
        xf.affine = identity;
        xf.affine_yz_zx = [identity, identity];
        xf.post = [identity, identity, identity];
    };
    let mut single_scene = parse_solid(&single_xml).expect("valid single subflame");
    isolate_subflame(&mut single_scene);
    let xf_single = single_scene.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .expect("subflame transform");
    let mut rng = Marsaglia::seeded(741103597);
    let mut st = VariationState::new(xf_single, &mut rng);
    let mut last_bits = [0u64; 4];
    for _ in 0..5 {
        let mut pt = Point {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(xf_single, &mut rng, &mut st, false);
        last_bits = [
            pt.x.to_bits(),
            pt.y.to_bits(),
            pt.z.to_bits(),
            pt.color.to_bits(),
        ];
    }
    assert_eq!(
        last_bits,
        [
            0x3fffacbe001ad012,
            0x3fd8e9ef56aeb90a,
            0x3ff3f53710c64367,
            0x3fe5ce6ecfcee780,
        ]
    );

    // Verify pAmount=1.0 produces the exact same bits as pAmount=2.5, and CM_OFF keeps outer color.
    let mut single_amt1 =
        parse_solid(&single_xml.replace("subflame_wf=\"2.5\"", "subflame_wf=\"1.0\""))
            .expect("valid single amt=1");
    isolate_subflame(&mut single_amt1);
    let xf_amt1 = single_amt1.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .unwrap();
    let mut rng1 = Marsaglia::seeded(741103597);
    let mut st1 = VariationState::new(xf_amt1, &mut rng1);
    let mut pt1 = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.25,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: true,
    };
    for _ in 0..5 {
        pt1.x = 0.0;
        pt1.y = 0.0;
        pt1.z = 0.0;
        pt1.color = 0.25;
        pt1.hidden = true;
        pt1.apply(xf_amt1, &mut rng1, &mut st1, false);
    }
    assert_eq!(
        [
            pt1.x.to_bits(),
            pt1.y.to_bits(),
            pt1.z.to_bits(),
            pt1.color.to_bits(),
        ],
        last_bits
    );
    // !q.doHide clears outer hidden flag.
    assert!(!pt1.hidden);

    // 2. Pin nested depth-2 subflame (with new_linear="1" overriding preserve_z) over 3 steps.
    let nested_xml = base.replace(
        "linear3D=\"1\"",
        &format!(
            "subflame_wf=\"1.0\" subflame_wf_fx_priority=\"0\" subflame_wf_scale=\"0.9\" subflame_wf_angle=\"-20.0\" subflame_wf_offset_x=\"-0.1\" subflame_wf_offset_y=\"0.3\" subflame_wf_offset_z=\"-0.05\" subflame_wf_colorscale_z=\"0.25\" subflame_wf_color_mode=\"0\" subflame_wf_flame=\"{inner_nested_hex}\""
        ),
    );
    let mut nested_scene = parse_solid(&nested_xml).expect("valid nested subflame");
    isolate_subflame(&mut nested_scene);
    let xf_nested = nested_scene.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .unwrap();
    assert!(xf_nested.subflames[0].preserve_z);
    let mut rng_n = Marsaglia::seeded(741103597);
    let mut st_n = VariationState::new(xf_nested, &mut rng_n);
    let mut nested_bits = [0u64; 4];
    for _ in 0..3 {
        let mut pt = Point {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.5,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(xf_nested, &mut rng_n, &mut st_n, false);
        nested_bits = [
            pt.x.to_bits(),
            pt.y.to_bits(),
            pt.z.to_bits(),
            pt.color.to_bits(),
        ];
    }
    assert_eq!(
        nested_bits,
        [
            0x3fc39317a7ba3f9b,
            0xbf9fab62bfdf92f0,
            0x3fe665b99b1e9a52,
            0x3fe631e6e75baeee,
        ]
    );

    // Verify CM_OFF vs CM_DIRECT in isolation (identical geometry, differing only in color_mode).
    let mut single_off = parse_solid(&single_xml.replace(
        "subflame_wf_color_mode=\"0\"",
        "subflame_wf_color_mode=\"-1\"",
    ))
    .expect("valid single CM_OFF");
    isolate_subflame(&mut single_off);
    let xf_off = single_off.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .unwrap();
    let mut rng_off = Marsaglia::seeded(741103597);
    let mut st_off = VariationState::new(xf_off, &mut rng_off);
    let mut pt_off = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.25,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    for _ in 0..5 {
        pt_off.x = 0.0;
        pt_off.y = 0.0;
        pt_off.z = 0.0;
        pt_off.color = 0.25;
        pt_off.apply(xf_off, &mut rng_off, &mut st_off, false);
    }
    assert_eq!(
        [pt_off.x.to_bits(), pt_off.y.to_bits(), pt_off.z.to_bits()],
        [last_bits[0], last_bits[1], last_bits[2]]
    );
    assert_ne!(pt_off.color.to_bits(), last_bits[3]);

    // 3. NaN/Inf recovery pins exact Java 9.20 bits (reinit_existing + reset_fresh), and cancellation aborts init.
    st_n.subflames[0].1.p.x = f64::NAN;
    let mut pt_rec = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt_rec.apply(xf_nested, &mut rng_n, &mut st_n, false);
    assert_eq!(
        [
            pt_rec.x.to_bits(),
            pt_rec.y.to_bits(),
            pt_rec.z.to_bits(),
            pt_rec.color.to_bits(),
        ],
        [
            0x3fb62cd614ffdb22,
            0xbfb68facfeee045c,
            0x3fe5fe2494dc140c,
            0x3fe56ab4a03d8d14,
        ]
    );
    assert!(VariationState::try_new(xf_nested, &mut rng_n, &|| true).is_err());

    // 4. Depth limit: depth 3 accepted, depth 4 rejected; fail-closed guards (including adjacent >< tags).
    let mut chain = "<flame name=\"d\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>".to_string();
    for _ in 0..2 {
        let h = hex_encode(&chain);
        chain = format!(
            "<flame name=\"d\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{h}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
        );
    }
    let depth3_hex = hex_encode(&chain);
    let depth3_xml = base.replace(
        "linear3D=\"1\"",
        &format!("subflame_wf=\"1\" subflame_wf_flame=\"{depth3_hex}\""),
    );
    assert!(parse_solid(&depth3_xml).is_ok());
    let depth4_hex = hex_encode(&format!(
        "<flame name=\"d4\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{depth3_hex}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
    ));
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        &format!("subflame_wf=\"1\" subflame_wf_flame=\"{depth4_hex}\""),
    ))
    .is_err());

    // Motion curves (snake_case & camelCase), bgxform, non-flame root, adjacent >< tags,
    // invalid palette / <color> child, multiplicative step fanout, retained mesh budget,
    // node budget, color_mode outside {-1,0}, sequence != 0.
    let bad_curve = hex_encode(
        "<flame name=\"b\" cam_zoom_curve_enabled=\"true\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let bad_camel_curve = hex_encode(
        "<flame name=\"b\" camZoomCurve_enabled=\"true\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let bad_bg = hex_encode(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <bgxform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let bad_root = hex_encode(
        "<flames>\n  <flame name=\"b\">\n    <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  </flame>\n</flames>",
    );
    let bad_adjacent = hex_encode(
        "<flame name=\"b\"><xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" /></flame>",
    );
    let bad_palette = hex_encode(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">ZZ</palette>\n</flame>",
    );
    let entity_pal = format!("&#x30;{}", &pal[1..]);
    let bad_palette_entity = hex_encode(&format!(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{entity_pal}</palette>\n</flame>"
    ));
    let bad_color_tag = hex_encode(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <color index=\"0\" rgb=\"0 0 0\" />\n</flame>",
    );
    // Out-of-range primitive fallback cube (12 faces) at subdiv_level 5 (12,288 faces) * 41 = 503,808 > 500,000.
    let mut fallback_prims = String::from("<flame name=\"fb\">\n");
    for _ in 0..41 {
        fallback_prims.push_str(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" obj_mesh_primitive_wf=\"1\" obj_mesh_primitive_wf_primitive=\"999\" obj_mesh_primitive_wf_subdiv_level=\"5\" coefs=\"1 0 0 1 0 0\" />\n",
        );
    }
    fallback_prims.push_str("</flame>");
    let bad_fallback_mesh = hex_encode(&fallback_prims);
    // Two nested stochastic/hidden layers multiply 1000 * 1000 > MAX_SUBFLAME_STEP_FANOUT.
    let bad_fanout = hex_encode(&format!(
        "<flame name=\"f\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" opacity=\"0.5\" subflame_wf=\"1\" subflame_wf_flame=\"{inner_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
    ));
    // 10 sibling depth-2 subflames (each reinit_fanout = 1,890) inside a depth-1 parent push
    // recovery warm-up + 43 * 1,935 = 102,105 > MAX_SUBFLAME_STEP_FANOUT (100,000), while staying
    // within depth 3 and MAX_SUBFLAME_NODES (21 <= 64).
    let tiny_leaf_hex = hex_encode(
        "<flame name=\"l\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let mid_leaf_hex = hex_encode(&format!(
        "<flame name=\"m2\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{tiny_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
    ));
    let mut sibling_reinit = String::from("<flame name=\"sib\">\n");
    for _ in 0..10 {
        sibling_reinit.push_str(&format!(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{mid_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n"
        ));
    }
    sibling_reinit.push_str("</flame>");
    let bad_sibling_reinit_fanout = hex_encode(&sibling_reinit);
    // Unsubdivided primitive 25 (12,384 faces) repeated 41 times exceeds 500,000 retained faces.
    let mut many_prims = String::from("<flame name=\"m\">\n");
    for _ in 0..41 {
        many_prims.push_str(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" obj_mesh_primitive_wf=\"1\" obj_mesh_primitive_wf_primitive=\"25\" coefs=\"1 0 0 1 0 0\" />\n",
        );
    }
    many_prims.push_str("</flame>");
    let bad_mesh_budget = hex_encode(&many_prims);
    // 65 subflame nodes (1 parent + 64 children) exceeds MAX_SUBFLAME_NODES = 64.
    let mut many_nodes = String::from("<flame name=\"n\">\n");
    for _ in 0..64 {
        many_nodes.push_str(&format!(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{tiny_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n"
        ));
    }
    many_nodes.push_str("</flame>");
    let bad_node_budget = hex_encode(&many_nodes);
    for bad in [
        base.replace("linear3D=\"1\"", "subflame_wf=\"1\""),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_curve}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_camel_curve}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_bg}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_root}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_adjacent}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_palette}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_palette_entity}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_color_tag}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_fallback_mesh}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_fanout}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_sibling_reinit_fanout}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_mesh_budget}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_node_budget}\""),
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_color_mode=\"-2\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_color_mode=\"1\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_color_mode=\"-99\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_color_mode=\"99\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_flame_is_sequence=\"1\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_flame_is_sequence=\"2\"",
        ),
    ] {
        assert!(parse_solid(&bad).is_err());
    }
}

#[test]
fn mod_color_and_enforced_post_priorities_pin_java_bits_and_guards() {
    let run_post = |post_kind: VariationKind, amount: f64, preserve_z: bool| -> [u64; 3] {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = Transform {
            draw_mode: crate::scene::DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![
                crate::scene::Variation {
                    kind: VariationKind::Linear3D,
                    amount: 0.5,
                },
                crate::scene::Variation {
                    kind: post_kind,
                    amount,
                },
            ],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: 0.4,
            y: -0.6,
            z: 0.8,
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, preserve_z);
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()]
    };

    // 1. Pin all 6 enforced post-priority variations against Temurin 8 / JWildfire 9.20 bits.
    let w2 = VariationKind::PostWaves2 {
        sx: 0.3,
        sy: -0.2,
        fx: 2.5,
        fy: 1.7,
    };
    assert_eq!(
        run_post(w2, 0.7, true),
        [0x3fc93292a5362170, 0xbfe1d063c1d25b06, 0x3fe5c28f5c28f5c2]
    );
    assert_eq!(
        run_post(w2, 0.7, false),
        [0x3fc93292a5362170, 0xbfe1d063c1d25b06, 0x3fd999999999999a]
    );

    let mob = VariationKind::PostMobius {
        coeffs: [1.2, -0.3, 0.4, 0.25, -0.2, 0.5, 0.9, -0.15],
    };
    assert_eq!(
        run_post(mob, 0.65, true),
        [0x3fe1b0e2ec0e554c, 0xbfda6cf1bcb0b21a, 0x3fe51eb851eb851f]
    );
    assert_eq!(
        run_post(mob, 0.65, false),
        [0x3fe1b0e2ec0e554c, 0xbfda6cf1bcb0b21a, 0x3fd999999999999a]
    );
    // Zero denominator in PostMobius returns early without applying preserve_z.
    let mob_zero = VariationKind::PostMobius {
        coeffs: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    };
    assert_eq!(
        run_post(mob_zero, 0.65, true),
        [
            (0.2_f64).to_bits(),
            (-0.3_f64).to_bits(),
            (0.4_f64).to_bits()
        ]
    );

    assert_eq!(
        run_post(VariationKind::PostLinear3D, 0.75, false),
        [0x3fd6666666666667, 0xbfe0cccccccccccc, 0x3fe6666666666667]
    );
    assert_eq!(
        run_post(
            VariationKind::PostBlob3D {
                low: 0.25,
                high: 1.35,
                waves: 5.0,
            },
            0.6,
            false
        ),
        [0x3fd3ca2aee73d251, 0xbfddaf4065adbb7a, 0x3fdc1f776927af4b]
    );

    let pa = 2.0 * std::f64::consts::PI / 3.0;
    let qa = 2.0 * std::f64::consts::PI / 7.0;
    let r =
        -(crate::fast_sin::cos(pa) - 1.0) / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
    let cx = 1.0 / crate::fast_sqrt::sqrt(1.0 + r);
    let c2 = cx * cx;
    let ht_post = VariationKind::PostHypertile3D2 {
        pa,
        cx,
        c2,
        c2x: 2.0 * cx,
        s2x: 1.0 + c2,
        s2y: 1.0 - c2,
        s2z: 1.0 - c2,
    };
    assert_eq!(
        run_post(ht_post, 0.8, false),
        [0x3fc57d6c116f4819, 0x3fc2d9693e2c4810, 0x3fe527b2f0213b10]
    );
    // Verify PostHypertile3D2 consumes exactly 1 RNG draw (no trailing draw).
    {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = Transform {
            draw_mode: crate::scene::DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![
                crate::scene::Variation {
                    kind: VariationKind::Linear3D,
                    amount: 0.5,
                },
                crate::scene::Variation {
                    kind: ht_post,
                    amount: 0.8,
                },
            ],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: 0.4,
            y: -0.6,
            z: 0.8,
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, false);
        let mut ref_rng = Marsaglia::seeded(741103597);
        let _draw0 = ref_rng.next();
        assert_eq!(rng.next().to_bits(), ref_rng.next().to_bits());
    }

    let sp = VariationKind::PostSplits {
        x: 0.35,
        y: -0.25,
        lshear: 0.12,
        rshear: -0.18,
        ushear: 0.22,
        dshear: -0.09,
    };
    assert_eq!(
        run_post(sp, 0.55, true),
        [0x3fe1a9fbe76c8b44, 0xbfdb4bc6a7ef9db2, 0x3fe3d70a3d70a3d8]
    );
    assert_eq!(
        run_post(sp, 0.55, false),
        [0x3fe1a9fbe76c8b44, 0xbfdb4bc6a7ef9db2, 0x3fd999999999999a]
    );

    // 2. Parser & fail-closed guards for mod_* color effects and enforced post-priority overrides.
    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_"),
        )
    };
    let ordinary = include_str!("../../../fixtures/translation-only.flame");
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };

    // Valid shadow-free solid with all 8 mod_* attributes + all 6 post-priority overrides.
    let valid_mod = base.replace(
        "linear3D=\"1\"",
        "mod_gamma=\"0.5\" mod_gamma_speed=\"-0.2\" mod_contrast=\"0.3\" mod_contrast_speed=\"0.1\" mod_saturation=\"-0.4\" mod_saturation_speed=\"0.2\" mod_hue=\"0.15\" mod_hue_speed=\"-0.1\" linear3D=\"1\"",
    );
    assert!(parse_solid(&valid_mod).is_ok());

    for (var, extra) in [
        (
            "waves2",
            "waves2=\"0.5\" waves2_fx_priority=\"1\" waves2_scalex=\"0.2\" waves2_freqx=\"2.0\"",
        ),
        (
            "mobius",
            "mobius=\"0.5\" mobius_fx_priority=\"1\" mobius_re_a=\"1.0\" mobius_re_d=\"1.0\"",
        ),
        ("linear3D", "linear3D=\"0.5\" linear3D_fx_priority=\"1\""),
        (
            "blob3D",
            "blob3D=\"0.5\" blob3D_fx_priority=\"1\" blob3D_low=\"0.2\" blob3D_high=\"1.0\" blob3D_waves=\"4.0\"",
        ),
        (
            "hypertile3D2",
            "hypertile3D2=\"0.5\" hypertile3D2_fx_priority=\"1\" hypertile3D2_p=\"3\" hypertile3D2_q=\"7\"",
        ),
        (
            "splits",
            "splits=\"0.5\" splits_fx_priority=\"1\" splits_x=\"0.2\" splits_y=\"0.1\"",
        ),
    ] {
        let ok_xml = base.replace(
            "linear3D=\"1\"",
            &format!("spherical3D=\"1\" {extra}"),
        );
        assert!(parse_solid(&ok_xml).is_ok(), "expected ok for post {var}");
        // FAST and SMOOTH shadows are admitted; BOGUS shadow type, weighted xform, non-canonical quotes, priority -1 / 2, and ordinary scenes must reject.
        assert!(parse_solid(&ok_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"FAST\""
        ))
        .is_ok());
        assert!(parse_solid(&ok_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"SMOOTH\""
        ))
        .is_ok());
        assert!(parse_solid(&ok_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\""
        ))
        .is_err());
        assert!(parse_solid(&ok_xml.replace(
            "spherical3D=\"1\"",
            "wfield_type=\"VALUE_NOISE\" spherical3D=\"1\""
        ))
        .is_err());
        assert!(parse_solid(&ok_xml.replace("_fx_priority=\"1\"", "_fx_priority='1'")).is_err());
        assert!(parse_solid(&ok_xml.replace("_fx_priority=\"1\"", "_fx_priority=\"-1\"")).is_err());
        assert!(parse_solid(&ok_xml.replace("_fx_priority=\"1\"", "_fx_priority=\"2\"")).is_err());
        let ord_xml = if var == "linear3D" {
            ordinary.replace(
                "linear3D=\"0.75\"",
                "linear3D=\"0.75\" linear3D_fx_priority=\"1\"",
            )
        } else {
            ordinary.replace("linear3D=\"0.75\"", &format!("linear3D=\"0.75\" {extra}"))
        };
        assert!(parse_ordinary(&ord_xml).is_ok());
        assert!(parse_ordinary(&ord_xml.replace("_fx_priority=\"1\"", "_fx_priority=\"2\"")).is_err());
    }
    // Non-zero mod_gamma succeeds on FAST, SMOOTH, and ordinary scenes, and fails on BOGUS, non-canonical solid (including signed zero), and non-finite.
    assert!(parse_solid(&valid_mod.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" sld_render_shadow_type=\"FAST\""
    ))
    .is_ok());
    assert!(parse_solid(&valid_mod.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" sld_render_shadow_type=\"SMOOTH\""
    ))
    .is_ok());
    assert!(parse_solid(&valid_mod.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\""
    ))
    .is_err());
    assert!(parse_solid(&valid_mod.replace("mod_gamma=\"0.5\"", "mod_gamma='0.5'")).is_err());
    assert!(
        parse_solid(&base.replace("linear3D=\"1\"", "mod_gamma='-0.0' linear3D=\"1\"")).is_err()
    );
    assert!(parse_solid(&valid_mod.replace("mod_gamma=\"0.5\"", "mod_gamma=\"NaN\"")).is_err());
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "mod_gamma=\"0.5\" linear3D=\"0.75\"")
    )
    .is_ok());
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "mod_gamma=\"NaN\" linear3D=\"0.75\"")
    )
    .is_err());
}

#[test]
fn ordinary_color_mods_pin_java_bits_and_prefinal_semantics() {
    let base = [
        210.0 * 200.0 / 256.0,
        95.0 * 200.0 / 256.0,
        40.0 * 200.0 / 256.0,
    ];
    let bits = |rgb: [f64; 3]| [rgb[0].to_bits(), rgb[1].to_bits(), rgb[2].to_bits()];
    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for DefaultRenderIterationState.transformPlotColor.
    let g = transform_plot_color(base, [0.85, 0.0, 0.0, 0.0]);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        bits(g),
        [0x4080556a93989ecf, 0x406d8e5f5438bdd8, 0x4058e3ae97c3fe2f]
    );
    assert!((g[0] - 522.6770393298592).abs() < 1e-10);
    assert_eq!(
        bits(transform_plot_color(base, [0.0, -0.6, 0.0, 0.0])),
        [0x4063980000000000, 0x4055380000000000, 0x4049400000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.0, 0.0, 0.75, 0.0])),
        [0x406ade1000000000, 0x404cdb4000000000, 0xc0317b8000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.0, 0.0, 0.0, 0.35])),
        [0x403f000000000000, 0x4064800000000000, 0x4055c00000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.0, 0.0, 0.0, -0.8])),
        [0x4064800000000000, 0x403f000000000000, 0x403f000000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.65, 0.4, -0.35, 0.25])),
        [0x405f000000000000, 0x406fe00000000000, 0x4061000000000000]
    );
    assert_eq!(
        bits(transform_plot_color([0.0; 3], [0.85, 0.0, 0.0, 0.0])),
        [0, 0, 0]
    );
    // Exact Java Math.pow (fdlibm + 1^inf == NaN) and HSL early-return saturation parity:
    let c1 = transform_plot_color(
        [
            106.0 * 200.0 / 256.0,
            194.0 * 200.0 / 256.0,
            46.0 * 200.0 / 256.0,
        ],
        [0.65, -9.151_391_432_205_003e-6, 0.0, 0.0],
    );
    assert_eq!(
        bits(c1),
        [0x4068caeeefffffff, 0x4076b0094c8ef9dc, 0x405584ad3f343f49]
    );
    assert_eq!((c1[0] as f32).to_bits(), 0x43465777);
    let c2 = transform_plot_color(
        [
            4.0 * 200.0 / 256.0,
            244.0 * 200.0 / 256.0,
            164.0 * 200.0 / 256.0,
        ],
        [0.0, 0.0, -0.999_999_995, -0.8],
    );
    assert_eq!(c2, [128.0, 128.0, 127.0]);
    let c3 = transform_plot_color([1.0, 1.0, 1.0], [4.2, 0.0, 0.0, 0.0]);
    assert!(c3.iter().all(|v| v.is_nan()));

    // Ordinary fail-closed XML spelling, chaos spacing, and subflame embedded-root checks.
    let tr = include_str!("../../../fixtures/translation-only.flame");
    assert!(crate::scene::parse(
        &tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" extrude='0.4'")
    )
    .is_err());
    assert!(crate::scene::parse(
        &tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" extrude=\"&#48;.4\"")
    )
    .is_err());
    let pal = "FF402020FF402040FF".repeat(85) + "FF4020";
    let bad_sf_root = format!(
        "<flame name=\"bad\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" sld_render_enabled=\"1\" sld_render_shadowmap_size=\"bad\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let bad_sf_hex: String = bad_sf_root.bytes().map(|b| format!("{b:02X}")).collect();
    assert!(crate::scene::parse(&tr.replace(
        "linear3D=\"0.75\"",
        &format!("linear3D=\"0.5\" subflame_wf=\"0.5\" subflame_wf_flame=\"{bad_sf_hex}\"")
    ))
    .is_err());
    let gm_sf_root = format!(
        "<flame name=\"gm\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" gradient_map=\"C:\\missing.png\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let gm_sf_hex: String = gm_sf_root.bytes().map(|b| format!("{b:02X}")).collect();
    assert!(crate::scene::parse(&tr.replace(
        "linear3D=\"0.75\"",
        &format!("linear3D=\"0.5\" subflame_wf=\"0.5\" subflame_wf_flame=\"{gm_sf_hex}\"")
    ))
    .is_err());
    // Hidden-subflame retry cancellation completes promptly.
    let hidden_sf = format!(
        "<flame name=\"hid\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" opacity=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let hidden_hex: String = hidden_sf.bytes().map(|b| format!("{b:02X}")).collect();
    let hidden_scene = crate::scene::parse(&tr.replace(
        "linear3D=\"0.75\"",
        &format!("linear3D=\"0.5\" subflame_wf=\"0.5\" subflame_wf_flame=\"{hidden_hex}\""),
    ))
    .expect("hidden subflame parses");
    let calls = std::cell::Cell::new(0usize);
    let res = RenderRequest::from_scene(&hidden_scene, 32, 32, 10, PREVIEW_SEED)
        .resolve(&hidden_scene)
        .unwrap()
        .render_cancellable(|| {
            let n = calls.get() + 1;
            calls.set(n);
            n >= 4
        });
    assert_eq!(res.err().as_deref(), Some("render cancelled"));
    assert!(
        calls.get() <= 32,
        "cancellation stalled: {} checks",
        calls.get()
    );

    // Final xform color modifiers must NOT alter transformPlotColor(p), which reads pre-final `p`.
    let base_xml = include_str!("../../../fixtures/white-level.flame");
    let with_final_plain = base_xml.replace(
        "</flame>",
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"1.0\" linear3D=\"1.0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let with_final_mod = base_xml.replace(
        "</flame>",
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"1.0\" mod_gamma=\"1.5\" mod_contrast=\"0.8\" mod_saturation=\"0.8\" mod_hue=\"0.4\" linear3D=\"1.0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let s1 = crate::scene::parse(&with_final_plain).expect("plain final");
    let s2 = crate::scene::parse(&with_final_mod).expect("mod final");
    let r1 = RenderRequest::from_scene(&s1, 48, 36, 4, PREVIEW_SEED)
        .resolve(&s1)
        .unwrap()
        .render()
        .unwrap();
    let r2 = RenderRequest::from_scene(&s2, 48, 36, 4, PREVIEW_SEED)
        .resolve(&s2)
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(
        r1, r2,
        "finalxform mod_* must not alter transformPlotColor(p)"
    );
}

#[test]
fn nblur_full_and_indexed_multi_instance_pin_java_bits_and_guards() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    #[allow(clippy::too_many_arguments)]
    let run_nblur = |edges: i32,
                     stripes: i32,
                     ratio_stripes: f64,
                     mut hole: f64,
                     circle: bool,
                     linear: bool,
                     equal: bool,
                     mut exact_calc: bool,
                     mut highlight: f64,
                     amount: f64,
                     preserve_z: bool| {
        if circle {
            exact_calc = false;
            highlight = 0.1;
        } else {
            highlight = highlight.max(0.1);
        }
        if hole > 0.95 && exact_calc && !circle {
            hole = 0.95;
        }
        let xf = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                amount,
                kind: VariationKind::NBlur {
                    edges: edges.max(3),
                    stripes,
                    ratio_stripes: ratio_stripes.clamp(0.0, 2.0),
                    hole: hole.clamp(0.0, 1.0),
                    circle,
                    linear,
                    equal,
                    exact_calc,
                    highlight,
                },
            }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut out = [0u64; 3];
        for _ in 0..4 {
            let mut p = Point {
                x: 0.3,
                y: -0.4,
                z: 1.25,
                color: 0.5,
                palette_color: None,
                material: 0.0,
                color_mods: [0.0; 4],
                hidden: false,
            };
            p.apply(&xf, &mut rng, &mut st, preserve_z);
            out = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
        }
        (out, rng.next().to_bits())
    };
    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for NBlurFunc.
    assert_eq!(
        run_nblur(3000, 0, 1.0, 0.2, false, true, true, false, 1.0, 0.85, true),
        (
            [0xbfe41442bba162c3, 0x3fdf851ec619f551, 0x3ff100009c62aac5],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(6, 3, 1.4, 0.15, false, true, true, false, 1.2, 0.75, false),
        (
            [0xbfc320389c6576db, 0x3fe38149b6f769b0, 0x0000000000000000],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(5, 4, 0.55, 0.2, false, false, false, false, 0.8, 0.6, true),
        (
            [0xbfc1880eea37ff99, 0xbfdb72e20373c246, 0x3fe8000000000000],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(7, -3, 1.4, 0.1, false, true, true, false, 1.5, 0.9, false),
        (
            [0xbfcde6f04b2abc1e, 0x3fe8fa07100a3750, 0x0000000000000000],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(8, -4, 0.5, 0.25, false, true, false, false, 0.5, 0.7, true),
        (
            [0xbfc352886ada17d9, 0x3fe3ba124f210dbf, 0x3fee4e9658bfa304],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(5, 2, 1.3, 0.99, false, true, true, true, 1.0, 1.1, true),
        (
            [0x3fdb4e22f2798419, 0xbfea1c08acf10395, 0x3ff721d5d2bdd233],
            0x3fdd35e9f63a6bd4
        )
    );
    assert_eq!(
        run_nblur(5, -2, 0.7, 0.4, true, true, false, true, 2.0, 0.8, false),
        (
            [0xbfcb02c488868f99, 0xbfe6b918e6f9d2e4, 0x0000000000000000],
            0x3fed70df6d7ae1bf
        )
    );

    // Multi-instance #N# variation parsing, per-instance parameter binding, state isolation, and fail-closed guards.
    let base = include_str!("../../../fixtures/translation-only.flame");
    let multi = base.replace(
        "linear3D=\"0.75\"",
        "nBlur=\"0.4\" nBlur_numEdges=\"5\" nBlur_numStripes=\"2\" \
         nBlur#1#=\"0.35\" nBlur#1#_numEdges=\"8\" nBlur#1#_numStripes=\"-3\" \
         pre_blur=\"0.1\" pre_blur#1#=\"0.2\" \
         post_point_crop=\"1\" post_point_crop_x_offset=\"0.1\" post_point_crop_x_width=\"0.2\" post_point_crop_point_crop_enable=\"1\" \
         post_point_crop#1#=\"1\" post_point_crop#1#_y_offset=\"-0.1\" post_point_crop#1#_y_width=\"0.2\" post_point_crop#1#_point_crop_enable=\"1\" \
         waves2=\"0.2\" waves2_scalex=\"0.1\" waves2#1#=\"0.15\" waves2#1#_scalex=\"0.3\" waves2#1#_fx_priority=\"1\"",
    );
    let scene = crate::scene::parse(&multi).expect("valid multi-instance #N# scene");
    let vars = &scene.layers[0].transforms[0].variations;
    let nblurs: Vec<_> = vars
        .iter()
        .filter_map(|v| match v.kind {
            VariationKind::NBlur { edges, stripes, .. } => Some((edges, stripes)),
            _ => None,
        })
        .collect();
    assert_eq!(nblurs, vec![(5, 2), (8, -3)]);
    let mut rng = Marsaglia::seeded(741103597);
    let st = VariationState::new(&scene.layers[0].transforms[0], &mut rng);
    assert_eq!(st.nblur.len(), 2);
    assert_eq!(st.pre_blur.len(), 2);
    assert_eq!(st.point_crop_previous.len(), 2);
    assert_ne!(st.pre_blur[0].1.draws, st.pre_blur[1].1.draws);

    // Solid scene with #N# indexed variations also parses cleanly.
    let solid_base = include_str!("../../../fixtures/solid-waves22.flame");
    let solid_multi = solid_base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.6\" linear3D#1#=\"0.4\" linear3D#1#_fx_priority=\"1\"",
    );
    assert!(
        crate::solid_still::prepare(&solid_multi, crate::scene::StillContract::LINUX_CORPUS)
            .is_ok()
    );

    // Primary-over-alias precedence and indexed fallback to unindexed nb_* aliases.
    let prec_xml = base.replace(
        "linear3D=\"0.75\"",
        "linear3D=\"0.2\" nBlur=\"0.4\" nBlur_numEdges=\"7\" nb_numEdges=\"5\" nBlur#1#=\"0.3\" nb_numStripes=\"-2\" nb_ratioStripes=\"0\" nb_ratioHole=\"-0.5\"",
    );
    let prec_scene = crate::scene::parse(&prec_xml).expect("primary-over-alias + indexed fallback");
    assert!(matches!(
        prec_scene.layers[0].transforms[0].variations[1].kind,
        VariationKind::NBlur {
            edges: 7,
            stripes: -2,
            ratio_stripes,
            hole,
            ..
        } if ratio_stripes == 0.0 && hole == 0.0
    ));
    assert!(matches!(
        prec_scene.layers[0].transforms[0].variations[2].kind,
        VariationKind::NBlur {
            edges: 5,
            stripes: -2,
            ratio_stripes,
            hole,
            ..
        } if ratio_stripes == 0.0 && hole == 0.0
    ));

    // Negative stripes in-place reinit flips neg_stripes to false (matching Java NBlurFunc.init),
    // while fresh_subflame reinit restores neg_stripes to true.
    let neg_xf = &prec_scene.layers[0].transforms[0];
    let mut neg_rng = Marsaglia::seeded(42);
    let mut neg_st = VariationState::new(neg_xf, &mut neg_rng);
    assert!(neg_st.nblur[0].1.neg_stripes);
    neg_st.reinit(neg_xf, &mut neg_rng, false, &|| false);
    assert!(!neg_st.nblur[0].1.neg_stripes);
    neg_st.reinit(neg_xf, &mut neg_rng, true, &|| false);
    assert!(neg_st.nblur[0].1.neg_stripes);

    // Indexed eclipse + eclipse#1# with active weighting field succeeds.
    let ecl_xml = base.replace(
        "linear3D=\"0.75\"",
        "wfield_type=\"VALUE_NOISE\" wfield_var_param1_var_name=\"eclipse\" wfield_var_param1_param_name=\"shift\" wfield_var_param1_intensity=\"0.5\" eclipse=\"0.5\" eclipse_shift=\"0.2\" eclipse#1#=\"0.4\" eclipse#1#_shift=\"-0.3\"",
    );
    assert!(crate::scene::parse(&ecl_xml).is_ok());

    // Reserved marker text in comments, CDATA, or flame name does not collide with attribute names.
    let safe_marker_xml = base
        .replace("name=\"", "name=\"__rwf_idx_9__ ")
        .replace("</flame>", "<!-- __rwf_idx_1__ --></flame>");
    assert!(crate::scene::parse(&safe_marker_xml).is_ok());

    // Solid nBlur cancellation terminates promptly during warm-up/sampling.
    let solid_nblur = solid_base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.2\" nBlur=\"0.8\" nBlur_numEdges=\"1000\" nBlur_exactCalc=\"1\" nBlur_ratioHole=\"0.95\"",
    );
    let cancel_err = crate::solid_still::render_solid_preview(&solid_nblur, || true);
    assert!(cancel_err.is_err());

    // Per-transform variation count cap fails closed.
    let mut many = String::from("linear3D=\"0.1\"");
    for idx in 1..=130 {
        many.push_str(&format!(" linear3D#{idx}#=\"0.01\""));
    }
    assert!(crate::scene::parse(&base.replace("linear3D=\"0.75\"", &many)).is_err());

    // Fail-closed guards for malformed #N# syntax, orphans, reserved tokens, non-canonical quoting, and indexed non-variations.
    for bad in [
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#=\"0.2\" linear3D#1#_bogus=\"1\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#=\"0.2\" linear3D#1#=\"0.3\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" nBlur#1#_numEdges=\"5\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#_fx_priority=\"1\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D##=\"0.2\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#abc#=\"0.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1=\"0.2\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#extra=\"0.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1#_='0.2'"),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1#='0.2'"),
        base.replace("linear3D=\"0.75\"", "linear3D='0.75' linear3D#1#=\"0.2\""),
        base.replace("<xform ", "<xform\n ")
            .replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1#=\"0.2\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#=\"&#48;.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" weight#1#=\"0.5\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" nBlur_numEdges#1#=\"5\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D__rwf_idx_1__=\"0.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" nb_numEdges=\"5\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" nBlur=\"0.5\" nBlur_circumCircle=\"1\" nBlur_exactCalc=\"bogus\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" nBlur=\"0.5\" nBlur_circumCircle=\"1\" nBlur_highlightEdges=\"NaN\"",
        ),
    ] {
        assert!(
            crate::scene::parse(&bad).is_err(),
            "expected err for: {bad}"
        );
    }
}

#[test]
fn off_dof_crackle_and_linear_pin_java_bits_and_guards() {
    let run_var = |kind: VariationKind, amount: f64, preserve_z: bool| -> ([u64; 3], u64) {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = Transform {
            draw_mode: crate::scene::DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: 0.4,
            y: -0.6,
            z: 0.8,
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, preserve_z);
        (
            [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
            rng.next().to_bits(),
        )
    };

    // 1. Pin CrackleFunc (cached cell, uncached |XCv|>10 cell, zero-cellsize early return,
    //    and CPU ignoring preserve_z) + LinearFunc (preserve_z on/off) against Java 9.20 bits.
    assert_eq!(
        run_var(
            VariationKind::Crackle {
                cellsize: 0.35,
                power: 0.25,
                distort: 0.75,
                scale: 0.9,
                z: 0.4,
            },
            0.8,
            true,
        ),
        (
            [0xbfc9a34849e6bb4d, 0xbfe571c089837eb0, 0x0000000000000000],
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_var(
            VariationKind::Crackle {
                cellsize: 0.03,
                power: 0.3,
                distort: 1.1,
                scale: 1.2,
                z: -0.5,
            },
            0.65,
            true,
        ),
        (
            [0xbfc622cbedd19b3b, 0xbfe19146eea8e7f2, 0x0000000000000000],
            0x3feb0239a9f60473,
        )
    );
    // Zero cellsize returns early with 0 RNG draws.
    assert_eq!(
        run_var(
            VariationKind::Crackle {
                cellsize: 0.0,
                power: 0.2,
                distort: 0.0,
                scale: 1.0,
                z: 0.0,
            },
            0.8,
            true,
        ),
        (
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000],
            0x3fe80d55fb701aac,
        )
    );
    // LinearFunc respects preserve_z and draws 0 RNGs.
    assert_eq!(
        run_var(VariationKind::Linear, 0.75, true),
        (
            [0x3fd3333333333334, 0xbfdccccccccccccc, 0x3fe3333333333334],
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_var(VariationKind::Linear, 0.75, false),
        (
            [0x3fd3333333333334, 0xbfdccccccccccccc, 0x0000000000000000],
            0x3fe80d55fb701aac,
        )
    );

    // 2. Parser & fail-closed guards for OFF-shadow DOF shapes/param1, legacy/new DOF, crackle, and linear.
    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_") || k.starts_with("post_bokeh_"),
        )
    };
    let ordinary = include_str!("../../../fixtures/translation-only.flame");
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };

    // Valid OFF-shadow DOF shapes + crackle + linear.
    let rect_xml = base.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" cam_dof=\"0.2\" new_dof=\"1\" cam_dof_shape=\"RECT\" cam_dof_param1=\"0.6\"",
    );
    assert!(parse_solid(&rect_xml).is_ok());
    let clover_xml = base.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" cam_dof=\"0.2\" new_dof=\"1\" cam_dof_shape=\"CLOVERLEAF\"",
    );
    assert!(parse_solid(&clover_xml).is_ok());
    let sine_xml = base.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" cam_dof=\"0.2\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_param1=\"1.8\"",
    );
    assert!(parse_solid(&sine_xml).is_ok());
    let crackle_xml = base.replace(
        "linear3D=\"1\"",
        "crackle=\"0.8\" crackle_cellsize=\"0.4\" crackle_power=\"0.2\" crackle_distort=\"0.5\" crackle_scale=\"1.0\" crackle_z=\"0.1\" linear=\"0.2\"",
    );
    assert!(parse_solid(&crackle_xml).is_ok());

    // Fail-closed rejections: unsupported DOF shape, cam_dof_param1 on BUBBLE/CLOVERLEAF/FAST,
    // non-canonical DOF attrs, crackle/linear on FAST/ordinary/weighted/non-canonical/bad priority/orphan param.
    for bad in [
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape=\"STARBLUR\"",
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_param1=\"0.5\"",
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape=\"CLOVERLEAF\" cam_dof_param1=\"0.5\"",
        ),
        rect_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
        ),
        rect_xml.replace("cam_dof_shape=\"RECT\"", "cam_dof_shape='RECT'"),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof='-0.0'",
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape='BUBBLE'",
        ),
        crackle_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
        ),
        crackle_xml.replace(
            "crackle=\"0.8\"",
            "wfield_type=\"VALUE_NOISE\" crackle=\"0.8\"",
        ),
        crackle_xml.replace("crackle=\"0.8\"", "crackle='0.8'"),
        crackle_xml.replace(
            "crackle=\"0.8\"",
            "crackle=\"0.8\" crackle_fx_priority=\"1\"",
        ),
        crackle_xml.replace("linear=\"0.2\"", "linear=\"0.2\" linear_fx_priority=\"1\""),
        base.replace("linear3D=\"1\"", "linear3D=\"1\" crackle_cellsize=\"0.5\""),
    ] {
        assert!(parse_solid(&bad).is_err(), "expected err for: {bad}");
    }
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "crackle=\"0.5\" linear3D=\"0.75\"")
    )
    .is_ok());
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "linear=\"0.5\" linear3D=\"0.75\"")
    )
    .is_ok());
    assert!(parse_ordinary(&ordinary.replace(
        "linear3D=\"0.75\"",
        "crackle=\"0.5\" crackle_fx_priority=\"1\" linear3D=\"0.75\""
    ))
    .is_err());
    assert!(
        parse_ordinary(&ordinary.replace("size=\"", "cam_dof_shape=\"STARBLUR\" size=\"")).is_err()
    );
}

#[test]
fn ordinary_dof_and_ecollide_wedge_epispiral_pin_java_bits_and_guards() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run_var = |kind: VariationKind, amount: f64, preserve_z: bool| -> ([[u64; 3]; 4], u64) {
        let xf = Transform {
            draw_mode: DrawMode::Normal,
            diffuse_color: false,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            affine_weight: None,
            simplex_amount: None,
            cellular_color: None,
            cubic_color: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let pts = [
            [0.3, -0.4, 1.25],
            [-0.7, 0.55, -0.8],
            [0.0, 0.0, 0.5],
            [1.2, -0.9, 0.3],
        ];
        let mut outs = [[0u64; 3]; 4];
        for (slot, [px, py, pz]) in outs.iter_mut().zip(pts) {
            let mut p = Point {
                x: px,
                y: py,
                z: pz,
                color: 0.5,
                palette_color: None,
                material: 0.0,
                color_mods: [0.0; 4],
                hidden: false,
            };
            p.apply(&xf, &mut rng, &mut st, preserve_z);
            *slot = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
        }
        (outs, rng.next().to_bits())
    };
    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for all 4 inputs (incl. origin) of eCollide, wedge, epispiral.
    assert_eq!(
        run_var(VariationKind::ECollide { num: 5, a: 0.35 }, 0.85, true),
        (
            [
                [0x3fac9ae6b7a74d52, 0xbfd69aa95dc98bd2, 0x3ff1000000000000],
                [0xbfd97fec8fe6c79f, 0x3fe0ec8ce5635c5a, 0xbfe5c28f5c28f5c3],
                [0xbfc7bbe66b3f6783, 0x0000000000000000, 0x3fdb333333333333],
                [0x3fe1bb00a6cb3a11, 0xbff06347957b2acc, 0x3fd051eb851eb852],
            ],
            0x3fe80d55fb701aac
        )
    );
    assert_eq!(
        run_var(VariationKind::ECollide { num: 1, a: 0.0 }, 0.7, false).0[3],
        [0x3feae147ae147ae1, 0xbfe428f5c28f5c2a, 0x0000000000000000]
    );
    assert_eq!(
        run_var(
            VariationKind::Wedge {
                angle: 1.2,
                hole: 0.25,
                count: 3,
                swirl: -0.4,
            },
            0.8,
            true,
        ),
        (
            [
                [0xbfb0f45ac53fb1fe, 0xbfe3152a3ae775be, 0x3ff0000000000000],
                [0xbfddbb165e22e0f8, 0x3fe91ef5938799d2, 0xbfe47ae147ae147c],
                [0x3fc999999999999a, 0x81576d95ae132426, 0x3fd999999999999a],
                [0xbfcc9738d709ad93, 0xbff61cf1e00bef0d, 0x3fceb851eb851eb8],
            ],
            0x3fe80d55fb701aac
        )
    );
    assert_eq!(
        run_var(
            VariationKind::Wedge {
                angle: std::f64::consts::PI * 0.5,
                hole: 0.0,
                count: 1,
                swirl: 0.1,
            },
            0.6,
            false,
        )
        .0[3],
        [0x3fead9870b609541, 0xbfd4d5f76400a374, 0x0000000000000000]
    );
    assert_eq!(
        run_var(
            VariationKind::Epispiral {
                n: 5.5,
                thickness: 0.35,
                holes: -0.5,
            },
            0.75,
            true,
        ),
        (
            [
                [0x3fe138216ca0b73a, 0xbfe6f581e62b9ef7, 0x3fee000000000000],
                [0xbfe518731d6a0f61, 0x3fe09335e0410c15, 0xbfe3333333333334],
                [0x3fe28a5b632847ea, 0x0000000000000000, 0x3fd8000000000000],
                [0x3fc66c66e58478e5, 0xbfc0d14d2c235aad, 0x3fcccccccccccccc],
            ],
            0x3feb0239a9f60473
        )
    );
    assert_eq!(
        run_var(
            VariationKind::Epispiral {
                n: 4.0,
                thickness: 0.0,
                holes: 1.2,
            },
            0.9,
            false,
        )
        .0[3],
        [0xbffb7c7a2a3a1516, 0x3ff49d5b9fab8fd2, 0x0000000000000000]
    );

    // Verify parsed eCollide_num clamps <= 0 to 1.
    let base_tr = include_str!("../../../fixtures/translation-only.flame");
    for num_val in ["0", "-5"] {
        let sc = crate::scene::parse(&base_tr.replace(
            "linear3D=\"0.75\"",
            &format!("eCollide=\"0.5\" eCollide_num=\"{num_val}\""),
        ))
        .expect("clamped eCollide_num");
        assert!(matches!(
            sc.layers[0].transforms[0].variations[0].kind,
            VariationKind::ECollide { num: 1, .. }
        ));
    }

    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for ordinary active camera DOF.
    let run_dof = |attrs: &str| -> ([u64; 2], u64) {
        let xml = base_tr
            .replace("size=\"160 120\"", "size=\"800 600\"")
            .replace(" rotate=\"13\"", "")
            .replace(
                " cam_pos_x=\"0.19\" cam_pos_y=\"-0.11\" cam_pos_z=\"0.21\"",
                "",
            )
            .replace(
                "center=\"0 0\"",
                &format!("center=\"0 0\" cam_persp=\"0.25\" {attrs}"),
            );
        let mut scene = crate::scene::parse(&xml).expect("valid ordinary DOF scene");
        scene.pitch_degrees = 20.0;
        scene.yaw_degrees = -15.0;
        let view = View::new(
            &scene,
            [160, 120],
            [160, 120],
            0,
            50.0,
            Antialias::default(),
            [scene.yaw_degrees, scene.bank_degrees],
        );
        let mut rng = Marsaglia::seeded(741103597);
        let prj = view
            .project([0.65, -0.45, -0.35], Some(&mut rng), &|| false)
            .expect("projected inside view");
        ([prj[0].to_bits(), prj[1].to_bits()], rng.next().to_bits())
    };
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    {
        assert_eq!(
            run_dof("cam_dof=\"0.4\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.2\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.3\" cam_dof_fade=\"1.0\" cam_xfocus=\"0.1\" cam_yfocus=\"-0.1\" cam_zfocus=\"0.2\""),
            ([0x40025f48e40cc4a6, 0x3ff0f58fd532ae1f], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.5\" new_dof=\"0\" cam_dof_shape=\"BUBBLE\" cam_dof_scale=\"1.0\" cam_dof_fade=\"0.0\" cam_zpos=\"0.6\""),
            ([0x400231479da6d81a, 0x3ff091d64ce7ca7c], 0x3fec20edfc3841dc)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.4\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.15\" cam_dof_exponent=\"3.368\" cam_dof_scale=\"1.2\" cam_dof_fade=\"1.0\""),
            ([0x40025cc321c4fa2c, 0x3ff0fa5bb4a03e8f], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"RECT\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_rotate=\"35.0\" cam_dof_fade=\"1.0\" cam_dof_param1=\"0.67\""),
            ([0x4002332fd36111ad, 0x3ff17b752ace4a22], 0x3fe1891b15a31236)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"CLOVERLEAF\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_rotate=\"-25.0\" cam_dof_fade=\"0.0\""),
            ([0x40021186485720f7, 0x3ff12942764f6252], 0x3feb0239a9f60473)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\" cam_dof_param1=\"1.4\""),
            ([0x4002401f668073ce, 0x3ff130d0905bc177], 0x3fe1891b15a31236)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"0.0\" cam_dof_param1=\"1.0\""),
            ([0x4002307f147a65ab, 0x3ff12b0030e2dcf1], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"NBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_rotate=\"20.0\" cam_dof_fade=\"1.0\" cam_dof_param1=\"5\" cam_dof_param2=\"-2\" cam_dof_param3=\"1.3\" cam_dof_param4=\"0.2\" cam_dof_param5=\"0\""),
            ([0x4002326842c7f289, 0x3ff0ff90b9d194e3], 0x3feb0239a9f60473)
        );
        // Zero exponent, negative exponent, and negative SineBlur power (clamped to 0.0).
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.1\" cam_dof_exponent=\"0.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\""),
            ([0x400230501bdda9fd, 0x3ff14ee0407b0c21], 0x3fe80d55fb701aac)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.1\" cam_dof_exponent=\"-2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\""),
            ([0x40026a1da7b78c44, 0x3ff0e0f7956fdc2b], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\" cam_dof_param1=\"-1.5\""),
            ([0x400230501bdda9fd, 0x3ff14ee0407b0c21], 0x3fe1891b15a31236)
        );
        // Pin x87 1-ULP half_power boundary (d2 = 0x1.c7bda76013b2ap-1): x87=0x3fee30d54d178d98 vs sqrt=...8d99.
        let x87_dist = crate::java_half_power::half_power(f64::from_bits(0x3fec_7bda_7601_3b2a));
        let sqrt_dist = f64::from_bits(0x3fec_7bda_7601_3b2a).sqrt();
        assert_eq!(x87_dist.to_bits(), 0x3fee_30d5_4d17_8d98);
        assert_eq!(sqrt_dist.to_bits(), 0x3fee_30d5_4d17_8d99);
        let mut boundary_area = x87_dist / (1.0 - 1.0 / 2.25);
        while boundary_area - boundary_area / 2.25 < x87_dist {
            boundary_area = boundary_area.next_up();
        }
        assert!(x87_dist <= boundary_area - boundary_area / 2.25);
        assert!(sqrt_dist > boundary_area - boundary_area / 2.25);
        let boundary_xml = base_tr
            .replace(" rotate=\"13\"", "")
            .replace(
                " cam_pos_x=\"0.19\" cam_pos_y=\"-0.11\" cam_pos_z=\"0.21\"",
                "",
            )
            .replace(
                "center=\"0 0\"",
                &format!(
                    "center=\"0 0\" cam_dof=\"0.5\" new_dof=\"1\" cam_dof_area=\"{boundary_area:.17}\" cam_dof_exponent=\"2.0\" cam_dof_fade=\"1.0\""
                ),
            );
        let b_scene = crate::scene::parse(&boundary_xml).expect("boundary dof scene");
        let b_view = View::new(
            &b_scene,
            [160, 120],
            [160, 120],
            0,
            50.0,
            Antialias::default(),
            [0.0, 0.0],
        );
        let mut b_rng = Marsaglia::seeded(741103597);
        let expected_first = Marsaglia::seeded(741103597).next().to_bits();
        let px = f64::from_bits(0x3fe5_2b70_e471_cd45);
        let py = f64::from_bits(0x3f89_8027_4706_9380);
        let pz = f64::from_bits(0x3fe5_8575_0541_da38);
        assert!(b_view
            .project([px, py, pz], Some(&mut b_rng), &|| false)
            .is_some());
        assert_eq!(
            b_rng.next().to_bits(),
            expected_first,
            "x87 half_power boundary must skip blur and consume zero RNG draws"
        );
        // Pre-roll NaN (q.isNaN()) is rejected, while post-roll Inf * 0.0 NaN maps to pixel (0, 0).
        let inf_xml = base_tr
            .replace(" rotate=\"13\"", "")
            .replace(
                " cam_pos_x=\"0.19\" cam_pos_y=\"-0.11\" cam_pos_z=\"0.21\"",
                "",
            )
            .replace(
                "center=\"0 0\"",
                "center=\"0 0\" cam_dof=\"0.5\" new_dof=\"1\" cam_dof_area=\"0.1\" cam_dof_exponent=\"0.0\" cam_dof_fade=\"1.0\"",
            );
        let inf_scene = crate::scene::parse(&inf_xml).expect("inf dof scene");
        let inf_view = View::new(
            &inf_scene,
            [160, 120],
            [160, 120],
            0,
            50.0,
            Antialias::default(),
            [0.0, 0.0],
        );
        let mut inf_rng = Marsaglia::seeded(741103597);
        assert!(
            inf_view
                .project([f64::NAN, 0.0, 0.0], Some(&mut inf_rng), &|| false)
                .is_none(),
            "pre-roll NaN must be rejected"
        );
        assert_eq!(
            inf_view.plot_pixel([2.0, 0.0, 0.0], &mut inf_rng, &|| false),
            Some([0, 0]),
            "post-roll Inf * 0.0 NaN must map to pixel (0, 0) matching Java"
        );
    }

    // Fail-closed guards for ordinary DOF (incl. canonical quoting/entities) and eCollide/wedge/epispiral.
    for bad in [
        base_tr.replace("size=\"", "cam_dof=\"0.3\" cam_dof_fade=\"0.5\" size=\""),
        base_tr.replace("size=\"", "cam_dof='0.3' size=\""),
        base_tr.replace("size=\"", "cam_dof=\"&#48;.3\" size=\""),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"STARBLUR\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"BUBBLE\" cam_dof_param1=\"0.5\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"RECT\" cam_dof_param2=\"1\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"NBLUR\" cam_dof_param1=\"16385\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"NBLUR\" cam_dof_param2=\"1025\" size=\"",
        ),
        base_tr.replace("size=\"", "de_filter_radius=\"NaN\" size=\""),
        base_tr.replace("size=\"", "de_radius=\"1.0\" size=\""),
        base_tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" eCollide_num=\"3\""),
        base_tr.replace("linear3D=\"0.75\"", "eCollide='0.5'"),
        base_tr.replace("linear3D=\"0.75\"", "eCollide=\"&#48;.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" eCollide=\"0.5\" eCollide_fx_priority=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" eCollide=\"0.5\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" wedge_swirl=\"0.2\""),
        base_tr.replace("linear3D=\"0.75\"", "wedge='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" wedge=\"0.5\" wedge_fx_priority=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" wedge=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" epispiral_holes=\"2\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "epispiral='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" epispiral=\"0.5\" epispiral_fx_priority=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" epispiral=\"0.5\"",
        ),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn pr3_legacy_attrs_post_smartcrop_and_ztrio_pin_java_bits_and_guards() {
    let make_pt = |x, y, z, color| Point {
        x,
        y,
        z,
        color,
        palette_color: None,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };

    let base_tr = include_str!("../../../fixtures/translation-only.flame");
    let parse_first_xf = |attrs: &str| {
        let xml = base_tr.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
        let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
        let mut xf = sc.layers.remove(0).transforms.remove(0);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        xf
    };

    // 1. Pinned Java 9.20 (Temurin 8u512-b09) reference bits for parsed pre_ztranslate, zcone, zscale.
    {
        let mut rng = Marsaglia::seeded(12345);
        let xf = parse_first_xf("pre_ztranslate=\"-0.65\" zcone=\"0.85\" zscale=\"-1.3\"");
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = make_pt(-0.75, 1.25, 0.4, 0.3);
        p.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(p.z.to_bits(), 0x3ff90675e53f17e3_u64);
        assert_eq!(rng.next().to_bits(), 0x3fd44f67e3a89ed0_u64);
    }

    // 2. Pinned Java 9.20 bits for parsed post_smartcrop polygon mode (roundstr, roundwidth, distortion, edge, scatter, offset)
    //    plus the java_log::log vs fast_pow::log distinguishing case ((2, 8, 0.4), power=5, distortion=1.3).
    {
        let mut rng = Marsaglia::seeded(54321);
        let xf = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"0.9\" post_smartcrop_power=\"5\" \
             post_smartcrop_radius=\"0.6\" post_smartcrop_roundstr=\"0.35\" \
             post_smartcrop_roundwidth=\"1.4\" post_smartcrop_distortion=\"1.25\" \
             post_smartcrop_edge=\"0.15\" post_smartcrop_scatter=\"0.25\" \
             post_smartcrop_offset=\"0.08\" post_smartcrop_cropmode=\"1\" post_smartcrop_static=\"2\"",
        );
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = make_pt(1.2, -0.8, 0.5, 0.7);
        p.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(st.abort_error, None);
        assert_eq!(p.x.to_bits(), 0x3fe6805ddd96b733_u64);
        assert_eq!(p.y.to_bits(), 0xbfde007d27739eed_u64);
        assert_eq!(p.z.to_bits(), 0x3fdccccccccccccd_u64);
        assert_eq!(rng.next().to_bits(), 0x3fcecd83093d9b06_u64);

        let mut rng_log = Marsaglia::seeded(1);
        let xf_log = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"1\" post_smartcrop_power=\"5\" \
             post_smartcrop_distortion=\"1.3\"",
        );
        let mut st_log = VariationState::new(&xf_log, &mut rng_log);
        let mut p_log = make_pt(2.0, 8.0, 0.4, 0.0);
        p_log.apply(&xf_log, &mut rng_log, &mut st_log, false);
        assert_eq!(st_log.abort_error, None);
        assert_eq!(p_log.x.to_bits(), 0x3fd33dbf6f1a2377_u64);
    }

    // 3. Pinned Java 9.20 bits for parsed post_smartcrop cropmode=2 stateful carry,
    //    multi-instance #1# state isolation, shared alias fallback, reinit reset, and NaN geometry abort.
    {
        let mut rng = Marsaglia::seeded(11223);
        let xf = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"0.75\" post_smartcrop_power=\"4\" \
             post_smartcrop_radius=\"1\" post_smartcrop_cropmode=\"2\" post_smartcrop_static=\"-1\"",
        );
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p1 = make_pt(0.3, 0.4, -0.2, 0.85);
        p1.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(p1.color.to_bits(), 0x3feb333333333333_u64);
        let mut p2 = make_pt(2.0, 1.5, 0.4, 0.2);
        p2.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(p2.x.to_bits(), 0x3fcccccccccccccc_u64);
        assert_eq!(p2.y.to_bits(), 0x3fd3333333333334_u64);
        assert_eq!(p2.z.to_bits(), 0xbfc3333333333334_u64);
        assert_eq!(p2.color.to_bits(), 0x3feb333333333333_u64);
        // Reinit resets carry state back to zero.
        st.reinit(&xf, &mut rng, false, &|| false);
        let mut p3 = make_pt(2.0, 1.5, 0.4, 0.2);
        p3.apply(&xf, &mut rng, &mut st, false);
        assert_eq!([p3.x, p3.y, p3.z, p3.color], [0.0, 0.0, 0.0, 0.0]);

        // Indexed-only post_smartcrop#1#/#2#: #1# uses its own radius=2 (inside -> stores carry),
        // #2# inherits shared post_scrop_radius=0.5 (outside -> recalls its own isolated zero carry, not #1#'s).
        let xf_idx = parse_first_xf(
            "linear3D=\"1\" post_smartcrop#1#=\"1\" post_smartcrop#1#_radius=\"2\" \
             post_smartcrop#1#_power=\"4\" post_smartcrop#1#_cropmode=\"2\" post_smartcrop#1#_static=\"-1\" \
             post_smartcrop#2#=\"1\" post_scrop_radius=\"0.5\" post_smartcrop#2#_power=\"4\" \
             post_smartcrop#2#_cropmode=\"2\" post_smartcrop#2#_static=\"-1\"",
        );
        let mut st_idx = VariationState::new(&xf_idx, &mut rng);
        let mut pi = make_pt(0.8, 0.0, 0.1, 0.6);
        pi.apply(&xf_idx, &mut rng, &mut st_idx, false);
        assert_eq!(st_idx.smart_crop_previous[0].1, [0.8, 0.0, 0.1, 0.6]);
        assert_eq!(st_idx.smart_crop_previous[1].1, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!([pi.x, pi.y, pi.z, pi.color], [0.0, 0.0, 0.0, 0.0]);

        // Finite parameters producing NaN geometry (roundstr=1, roundwidth=0 on +X axis) fail closed.
        let xf_nan = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"1\" post_smartcrop_power=\"4\" \
             post_smartcrop_roundstr=\"1\" post_smartcrop_roundwidth=\"0\"",
        );
        let mut st_nan = VariationState::new(&xf_nan, &mut rng);
        let mut p_nan = make_pt(1.0, 0.0, 0.0, 0.0);
        p_nan.apply(&xf_nan, &mut rng, &mut st_nan, false);
        assert_eq!(
            st_nan.abort_error,
            Some("post_smartcrop produced non-finite crop geometry")
        );
    }

    // 4. Legacy root de_filter_radius, ordinary-then-final xform antialias_amount/radius override semantics, and fail-closed guards.
    let with_de = base_tr.replace("size=\"", "de_filter_radius=\"7\" size=\"");
    assert!(crate::scene::parse(&with_de).is_ok());

    let with_xform_aa = base_tr.replace(
        "linear3D=\"0.75\"",
        "antialias_amount=\"0.75\" antialias_radius=\"0.36\" linear3D=\"0.75\"",
    );
    let sc_aa = crate::scene::parse(&with_xform_aa).unwrap();
    assert_eq!(sc_aa.antialias.amount, 0.75);
    assert_eq!(sc_aa.antialias.radius, 0.36);
    // Finalxform placed BEFORE ordinary xform still wins in Java ordinary-then-final order.
    let interleaved_aa = base_tr
        .replacen(
            "<xform ",
            "<finalxform antialias_amount=\"0.75\" antialias_radius=\"0.36\" color=\"0\" symmetry=\"1\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/>\n  <xform ",
            1,
        )
        .replacen(
            "linear3D=\"0.75\"",
            "antialias_amount=\"0.4\" antialias_radius=\"0.2\" linear3D=\"0.75\"",
            1,
        );
    let sc_inter = crate::scene::parse(&interleaved_aa).unwrap();
    assert_eq!(sc_inter.antialias.amount, 0.75);
    assert_eq!(sc_inter.antialias.radius, 0.36);

    let with_zero_aa = base_tr.replace(
        "linear3D=\"0.75\"",
        "antialias_amount=\"0\" antialias_radius=\"-0.5\" linear3D=\"0.75\"",
    );
    let sc_zero = crate::scene::parse(&with_zero_aa).unwrap();
    assert_eq!(sc_zero.antialias.amount, 0.25);
    assert_eq!(sc_zero.antialias.radius, 0.5);

    for bad in [
        base_tr.replace("size=\"", "de_filter_radius='7' size=\""),
        base_tr.replace("size=\"", "de_filter_radius=\"NaN\" size=\""),
        base_tr.replace("size=\"", "de_filter_radius=\"7\" size='160 120' name='x' ignore=\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "antialias_amount='0.75' linear3D=\"0.75\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "antialias_radius=\"NaN\" linear3D=\"0.75\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_scrop_power=\"5\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "linear3D=\"0.5\" post_smartcrop='1'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D='0.75' zcone=\"0.5\" bubble=\"0.25\"",
        ),
        base_tr
            .replacen("<xform ", "<xform\t", 1)
            .replacen("linear3D=\"0.75\"", "zcone=\"0.5\"", 1),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" post_smartcrop=\"1\" post_smartcrop_power=\"10\" post_smartcrop_roundstr=\"1e308\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" post_smartcrop=\"1\" post_smartcrop_fx_priority=\"0\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "zcone='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" zcone=\"0.5\" zcone_fx_priority=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" zcone=\"0.5\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "zscale='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" zscale=\"0.5\" zscale_fx_priority=\"1\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "pre_ztranslate='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" pre_ztranslate=\"0.5\" pre_ztranslate_fx_priority=\"0\"",
        ),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn pr4_compact_deterministic_vars_pin_java_bits_and_guards() {
    let base_tr = include_str!("../../../fixtures/translation-only.flame");
    let run_case = |attrs: &str, input: [f64; 3], preserve_z: bool, seed: i64| -> ([u64; 3], u64) {
        let xml = base_tr.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
        let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
        let mut xf = sc.layers.remove(0).transforms.remove(0);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(seed);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.0,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xf, &mut rng, &mut st, preserve_z);
        assert_eq!(st.abort_error, None);
        (
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            rng.next().to_bits(),
        )
    };

    // Pinned Temurin 8u512-b09 JWildfire 9.20 reference bits across all 10 PR 4 variations.
    type Pr4Case<'a> = (&'a str, [f64; 3], bool, i64, [u64; 3], u64);
    let cases: &[Pr4Case<'_>] = &[
        (
            "bTransform=\"0.85\" bTransform_rotate=\"0.35\" bTransform_power=\"3\" bTransform_move=\"-0.2\" bTransform_split=\"0.15\"",
            [0.45, -0.7, 0.3],
            true,
            1001,
            [0x3ff04ff33b65c246_u64, 0xc00963554229112a_u64, 0x3fd051eb851eb852_u64],
            0x3fedd0044c3ba009_u64,
        ),
        (
            "bTransform=\"0.85\" bTransform_rotate=\"0.35\" bTransform_power=\"3\" bTransform_move=\"-0.2\" bTransform_split=\"0.15\"",
            [-0.45, 0.7, -0.2],
            false,
            1002,
            [0xbfcdd525e0f4c194_u64, 0x3fc10ab25affa4e8_u64, 0x0000000000000000_u64],
            0x3fd616e5702c2dcb_u64,
        ),
        (
            "loonie=\"1.5\"",
            [0.4, -0.5, 0.25],
            true,
            1003,
            [0x3ff45649b4c5820d_u64, 0xbff96bdc21f6e290_u64, 0x3fd8000000000000_u64],
            0x3fda4e7e0ab49cfc_u64,
        ),
        (
            "loonie=\"0.5\"",
            [0.8, -0.6, 0.25],
            false,
            1004,
            [0x3fd999999999999a_u64, 0xbfd3333333333333_u64, 0x0000000000000000_u64],
            0x3fe6f300fb2de602_u64,
        ),
        (
            "loonie=\"1.2\"",
            [0.0, 0.0, 0.3],
            true,
            1005,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fd70a3d70a3d70a_u64],
            0x3fc3cafc132795f8_u64,
        ),
        (
            "eyefish=\"0.9\"",
            [-0.6, 0.8, -0.4],
            true,
            1006,
            [0xbfe147ae147ae148_u64, 0x3fe70a3d70a3d70b_u64, 0xbfd70a3d70a3d70b_u64],
            0x3fef2780fbbe4f02_u64,
        ),
        (
            "eyefish=\"0.9\"",
            [0.0, 0.0, 0.5],
            false,
            1007,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x0000000000000000_u64],
            0x3fba0e07de341c10_u64,
        ),
        (
            "rays=\"0.7\"",
            [0.55, -0.35, 0.2],
            true,
            1008,
            [0xc01feae0580ad94b_u64, 0x4009ace437f021a2_u64, 0x3fc1eb851eb851eb_u64],
            0x3fea70c94034e192_u64,
        ),
        (
            "rays=\"0.7\"",
            [0.0, 0.0, -0.1],
            false,
            1009,
            [0x7e278574bcee3750_u64, 0x0000000000000000_u64, 0x0000000000000000_u64],
            0x3fceb0deb03d61bd_u64,
        ),
        (
            "bSwirl=\"0.8\" bSwirl_in=\"0.25\" bSwirl_out=\"-0.4\"",
            [0.6, -0.5, 0.35],
            true,
            1010,
            [0x3fdcf4d8e4dad29b_u64, 0xbfd6c43879ab0ff8_u64, 0x3fd1eb851eb851eb_u64],
            0x3fe06f7f03a0defe_u64,
        ),
        (
            "sphericalN=\"0.95\" sphericalN_power=\"3.7\" sphericalN_dist=\"1.4\"",
            [-0.45, 0.85, 0.25],
            true,
            1012,
            [0xbfde0b0e5c6e9a7b_u64, 0x3fec5fc673bdcac7_u64, 0x3fce666666666666_u64],
            0x3fdebe05e03d7c0c_u64,
        ),
        (
            "sphericalN#1#=\"0.95\" SphericalN_Power=\"3.7\" SphericalN_Dist=\"1.4\"",
            [-0.45, 0.85, 0.25],
            true,
            1012,
            [0xbfde0b0e5c6e9a7b_u64, 0x3fec5fc673bdcac7_u64, 0x3fce666666666666_u64],
            0x3fdebe05e03d7c0c_u64,
        ),
        (
            "sphericalN=\"0.95\" sphericalN_power=\"3.7\" sphericalN_dist=\"1.4\"",
            [0.0, 0.0, 0.25],
            true,
            1013,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fce666666666666_u64],
            0x3fbb2c75203658ea_u64,
        ),
        (
            "whorl=\"1.2\" whorl_inside=\"0.3\" whorl_outside=\"-0.45\"",
            [0.4, -0.3, 0.5],
            true,
            1014,
            [0x3fe2c21bac892522_u64, 0xbfc0613afb3b725c_u64, 0x3fe3333333333333_u64],
            0x3f49fc0a0033f814_u64,
        ),
        (
            "whorl=\"0.4\" whorl_inside=\"0.3\" whorl_outside=\"-0.45\"",
            [0.4, -0.3, 0.5],
            false,
            1015,
            [0xbfc354fb5e59477e_u64, 0xbfc0c830b7044ae4_u64, 0x0000000000000000_u64],
            0x3febec3f0277d87e_u64,
        ),
        (
            "shredlin=\"0.9\" shredlin_xdistance=\"0.75\" shredlin_xwidth=\"0.4\" shredlin_ydistance=\"1.25\" shredlin_ywidth=\"-0.6\"",
            [1.1, -0.8, 0.35],
            true,
            1016,
            [0x3ff00e5604189375_u64, 0xbfddf3b645a1cac1_u64, 0x3fd428f5c28f5c29_u64],
            0x3fd05c01fc20b804_u64,
        ),
        (
            "shredlin=\"0.9\" shredlin_xdistance=\"0.75\" shredlin_xwidth=\"0.4\" shredlin_ydistance=\"1.25\" shredlin_ywidth=\"-0.6\"",
            [-1.6, 0.4, -0.2],
            false,
            1017,
            [0xbff96a7ef9db22d1_u64, 0x3fe5e353f7ced918_u64, 0x0000000000000000_u64],
            0x3fe3b7bf01e76f7e_u64,
        ),
        (
            "eMotion=\"0.8\" eMotion_move=\"0.45\" eMotion_rotate=\"-0.6\"",
            [0.7, 0.5, 0.25],
            true,
            1018,
            [0x3fe86989c0a3e885_u64, 0x3fa2858aeb0106ef_u64, 0x3fc999999999999a_u64],
            0x3fe06280fea0c502_u64,
        ),
        (
            "eMotion=\"0.8\" eMotion_move=\"0.45\" eMotion_rotate=\"-0.6\"",
            [-0.3, -0.2, -0.4],
            false,
            1019,
            [0xbfe882d1ac27dad4_u64, 0xbfd687ee8bbb2f92_u64, 0x0000000000000000_u64],
            0x3fd7067e02ae0cfc_u64,
        ),
        (
            "butterfly=\"0.85\"",
            [-0.6, 0.45, 0.3],
            true,
            1020,
            [0xbfd46e0590d261fa_u64, 0x3fdea508593b92f8_u64, 0x3fd051eb851eb852_u64],
            0x3fe89700ff312e02_u64,
        ),
        (
            "butterfly=\"0.85\"",
            [0.0, 0.0, 0.3],
            false,
            1021,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x0000000000000000_u64],
            0x3fba75f80634ebf0_u64,
        ),
    ];
    for &(attrs, input, pz, seed, exp_xyz, exp_next) in cases {
        let (xyz, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "xyz mismatch for {attrs} at {input:?}");
        assert_eq!(next, exp_next, "rng mismatch for {attrs} at {input:?}");
    }

    // shredlin overwrites (assigns) pVarTP.x and pVarTP.y rather than adding, while still adding preserve_z.
    let (shred_over, _) = run_case(
        "linear3D=\"2\" shredlin=\"0.9\" shredlin_xdistance=\"0.75\" shredlin_xwidth=\"0.4\" shredlin_ydistance=\"1.25\" shredlin_ywidth=\"-0.6\"",
        [1.1, -0.8, 0.35],
        true,
        1016,
    );
    assert_eq!(shred_over[0], 0x3ff00e5604189375_u64);
    assert_eq!(shred_over[1], 0xbfddf3b645a1cac1_u64);
    assert_eq!(shred_over[2], (2.0_f64 * 0.35 + 0.9 * 0.35).to_bits());

    // whorl adds SMALL_EPSILON (1e-300) in getPrecalcSqrt(): pin (0, 0) at amount=1 and equality boundary amount=1e-300.
    let (whorl_zero, _) = run_case("whorl=\"1\"", [0.0, 0.0, 0.25], true, 1);
    assert_eq!(
        whorl_zero,
        [
            0x01a552b75f6a7b41_u64,
            0x01711d968c609ae7_u64,
            0x3fd0000000000000_u64,
        ]
    );
    let (whorl_eq, _) = run_case("whorl=\"1e-300\"", [0.0, 0.0, 0.25], true, 1);
    assert!(f64::from_bits(whorl_eq[0]).is_nan());
    assert!(f64::from_bits(whorl_eq[1]).is_nan());
    assert_eq!(whorl_eq[2], 0x01856e1fc2f8f359_u64);

    // bSwirl with temp == 0 early return leaves nonzero accumulator (including Z with preserve_z=true) untouched.
    let (bs_early, _) = run_case(
        "linear3D=\"1\" bSwirl=\"0.8\" bSwirl_in=\"0\" bSwirl_out=\"-15707961968.266365\"",
        [1.0e-10, 1.0, 0.35],
        true,
        1,
    );
    assert_eq!(
        bs_early,
        [
            0x3ddb7cdfd9d7bdbb_u64,
            0x3ff0000000000000_u64,
            0x3fd6666666666666_u64,
        ]
    );

    // bSwirl with tau == 0 and in != 0 produces NaN denominator (non-zero) and still adds preserve_z.
    let (bs_zero, _) = run_case(
        "bSwirl=\"0.8\" bSwirl_in=\"0.25\" bSwirl_out=\"-0.4\"",
        [0.0, 0.5, 0.35],
        true,
        1011,
    );
    assert!(f64::from_bits(bs_zero[0]).is_nan());
    assert!(f64::from_bits(bs_zero[1]).is_nan());
    assert_eq!(bs_zero[2], 0x3fd1eb851eb851eb_u64);

    // Primary sphericalN_power and sphericalN_dist override legacy SphericalN_Power/SphericalN_Dist aliases.
    let (sp_prim, _) = run_case(
        "sphericalN=\"0.95\" sphericalN_power=\"3.7\" SphericalN_Power=\"9\" sphericalN_dist=\"1.4\" SphericalN_Dist=\"9\"",
        [-0.45, 0.85, 0.25],
        true,
        1012,
    );
    assert_eq!(
        sp_prim,
        [
            0xbfde0b0e5c6e9a7b_u64,
            0x3fec5fc673bdcac7_u64,
            0x3fce666666666666_u64
        ]
    );

    // PostSmartCrop passes incoming non-finite XY through without aborting (allowing 1000-iter orbit recovery).
    let (sc_nonfin, _) = run_case(
        "linear3D=\"1\" post_smartcrop=\"1\" post_smartcrop_power=\"4\" post_smartcrop_radius=\"1\"",
        [f64::NAN, 0.0, 0.1],
        false,
        1,
    );
    assert!(f64::from_bits(sc_nonfin[0]).is_nan());

    // Early indexed-instance cap boundary: 128 accepted, 129 rejected.
    let loonie_128: String = (1..=128)
        .map(|i| format!("loonie#{i}#=\"0.01\""))
        .collect::<Vec<_>>()
        .join(" ");
    let loonie_129: String = (1..=129)
        .map(|i| format!("loonie#{i}#=\"0.01\""))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(crate::scene::parse(&base_tr.replacen(
        "linear3D=\"0.75\" bubble=\"0.25\"",
        &loonie_128,
        1
    ))
    .is_ok());
    assert!(crate::scene::parse(&base_tr.replacen(
        "linear3D=\"0.75\" bubble=\"0.25\"",
        &loonie_129,
        1
    ))
    .is_err());

    // Fail-closed guards (including JWildfire scanner delimiter edge cases).
    let explicit_close_sibling = base_tr
        .replacen("linear3D=\"0.75\"", "sphericalN=\"0.5\"", 1)
        .replacen(
            "linear3D=\"1\" post=\"1 0 0 1 0.00000001 0\" />",
            "linear3D=\"1\" post=\"1 0 0 1 0.00000001 0\"></xform>",
            1,
        );
    for bad in [
        explicit_close_sibling,
        base_tr.replace(
            "linear3D=\"0.75\"",
            "name=\"hello/>world\" sphericalN=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" bTransform_power=\"3\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" SphericalN_Power=\"4\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "sphericalN#1#=\"1\" SphericalN_Power#1#=\"4\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "loonie=\"0.5\" loonie_fx_priority=\"1\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "eyefish='0.5'"),
        base_tr.replace("linear3D=\"0.75\"", "linear3D='0.75' rays=\"0.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" bSwirl=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "whorl=\"0.5\" whorl_fx_priority=\"-1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "shredlin=\"0.5\" shredlin_xdistance=\"NaN\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "eMotion=\"0.5\" eMotion_rotate=\"Infinity\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "butterfly=\"0.5\" butterfly_fx_priority=\"1\"",
        ),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn pr5_post_pre_julia_complex_pin_java_bits_and_guards() {
    let base_tr = include_str!("../../../fixtures/translation-only.flame");
    let run_case =
        |attrs: &str, input: [f64; 3], preserve_z: bool, seed: i64| -> ([u64; 3], bool, u64) {
            let xml = base_tr.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
            let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
            let mut xf = sc.layers.remove(0).transforms.remove(0);
            let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            xf.affine = id;
            xf.affine_yz_zx = [id, id];
            xf.post = [id, id, id];
            xf.color = 0.0;
            xf.symmetry = 1.0;
            let mut rng = Marsaglia::seeded(seed);
            let mut st = VariationState::new(&xf, &mut rng);
            let mut p = Point {
                x: input[0],
                y: input[1],
                z: input[2],
                color: 0.0,
                palette_color: None,
                material: 0.0,
                color_mods: [0.0; 4],
                hidden: false,
            };
            p.apply(&xf, &mut rng, &mut st, preserve_z);
            assert_eq!(st.abort_error, None);
            (
                [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
                p.hidden,
                rng.next().to_bits(),
            )
        };

    // Pinned Temurin 8u512-b09 JWildfire 9.20 reference bits across all 10 PR 5 variations.
    type Pr5Case<'a> = (&'a str, [f64; 3], bool, i64, [u64; 3], bool, u64);
    let cases: &[Pr5Case<'_>] = &[
        (
            "julia3Dz=\"0.85\" julia3Dz_power=\"3\"",
            [0.6, -0.8, 0.35],
            true,
            2001,
            [0xbfc728ba0fc4cf4c_u64, 0x3fea939f9879cd08_u64, 0x3fb962fc962fc963_u64],
            false,
            0x3fdcc8b458399169_u64,
        ),
        (
            "julia3Dz=\"0.85\" julia3Dz_power=\"-2\"",
            [-0.4, 0.5, -0.2],
            false,
            2002,
            [0xbfdd731c079c1e7c_u64, 0x3feea3077e145766_u64, 0xbfc53c04deece9f9_u64],
            false,
            0x3fc180dda02301bb_u64,
        ),
        (
            "linear3D=\"1\" post_rblur=\"0.9\" post_rblur_strength=\"0.65\" post_rblur_offset=\"0.3\" post_rblur_center_x=\"0.15\" post_rblur_center_y=\"-0.25\"",
            [0.8, 0.5, 0.2],
            true,
            2003,
            [0x3fdedf1738d43546_u64, 0x3fe42fdd3dc838a9_u64, 0x3fc999999999999a_u64],
            false,
            0x3fe869b749b0d36f_u64,
        ),
        (
            "linear3D=\"1\" post_rblur=\"0.9\" post_rblur_strength=\"0.65\" post_rblur_offset=\"0.3\" post_rblur_center_x=\"0.15\" post_rblur_center_y=\"-0.25\"",
            [0.2, -0.2, 0.2],
            true,
            2004,
            [0x3fc70a3d70a3d70b_u64, 0xbfc70a3d70a3d70b_u64, 0x3fc999999999999a_u64],
            false,
            0x3fd032db132065b6_u64,
        ),
        (
            "linear3D=\"1\" post_curl=\"0.85\" post_curl_c1=\"0.35\" post_curl_c2=\"-0.2\"",
            [-0.5, 0.7, 0.4],
            true,
            2005,
            [0xbfcec202d93ffbb7_u64, 0x3febee7cd8a0a3c2_u64, 0x3fd999999999999a_u64],
            false,
            0x3fa9741f5432e83f_u64,
        ),
        (
            "pre_circlecrop=\"0.9\" pre_circlecrop_radius=\"0.75\" pre_circlecrop_x=\"0.1\" pre_circlecrop_y=\"-0.15\" pre_circlecrop_scatter_area=\"0.4\" pre_circlecrop_zero=\"1\" linear3D=\"1\"",
            [1.2, 0.5, 0.3],
            true,
            2006,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fd3333333333333_u64],
            true,
            0x3fdee3fb703dc7f7_u64,
        ),
        (
            "pre_circlecrop=\"0.9\" pre_circlecrop_radius=\"0.75\" pre_circlecrop_x=\"0.1\" pre_circlecrop_y=\"-0.15\" pre_circlecrop_scatter_area=\"0.4\" pre_circlecrop_zero=\"1\" linear3D=\"1\"",
            [0.2, -0.1, 0.3],
            true,
            2007,
            [0x3fc851eb851eb852_u64, 0xbfbae147ae147ae2_u64, 0x3fd3333333333333_u64],
            false,
            0x3fedc970b43b92e1_u64,
        ),
        (
            "pre_circlecrop=\"0.9\" pre_circlecrop_radius=\"0.75\" pre_circlecrop_x=\"0.1\" pre_circlecrop_y=\"-0.15\" pre_circlecrop_scatter_area=\"0.4\" pre_circlecrop_zero=\"0\" linear3D=\"1\"",
            [1.2, 0.5, 0.3],
            true,
            2008,
            [0x3fe899e4e8f172dc_u64, 0x3fcf6270d77734c1_u64, 0x3fd3333333333333_u64],
            false,
            0x3fd60a3e402c147c_u64,
        ),
        (
            "julian2=\"0.85\" julian2_power=\"3\" julian2_dist=\"1.2\" julian2_a=\"0.9\" julian2_b=\"-0.2\" julian2_c=\"0.3\" julian2_d=\"1.1\" julian2_e=\"0.15\" julian2_f=\"-0.25\"",
            [0.5, -0.7, 0.3],
            true,
            2009,
            [0x3feb7f97706d7b6f_u64, 0xbfd054d00a66f0a6_u64, 0x3fd051eb851eb852_u64],
            false,
            0x3fcefdc9d03dfb94_u64,
        ),
        (
            "linear3D=\"1\" post_log_tile2=\"0.8\" post_log_tile2_spreadx=\"1.5\" post_log_tile2_spready=\"2.5\" post_log_tile2_spreadz=\"0.75\"",
            [0.4, -0.6, 0.25],
            true,
            2010,
            [0x3fd47ae147ae147c_u64, 0x400c28f5c28f5c2a_u64, 0x3fc999999999999a_u64],
            false,
            0x3fda52d28934a5a5_u64,
        ),
        (
            "cpow=\"0.9\" cpow_r=\"1.25\" cpow_i=\"-0.35\" cpow_power=\"2.5\"",
            [-0.5, 0.8, 0.3],
            true,
            2011,
            [0x3ff286e610bdee50_u64, 0xbfcb8cdae442be4c_u64, 0x3fd147ae147ae148_u64],
            false,
            0x3fe2b7aa64256f55_u64,
        ),
        (
            "log=\"0.85\"",
            [-0.6, 0.8, 0.35],
            true,
            2012,
            [0x0000000000000000_u64, 0x3ffe1d4c4690c373_u64, 0x3fd30a3d70a3d70a_u64],
            false,
            0x3fab0fe090361fc1_u64,
        ),
        (
            "polar2=\"0.9\"",
            [0.45, -0.75, 0.25],
            true,
            2013,
            [0x3fe7d88647c2266a_u64, 0xbfa3a559e425f659_u64, 0x3fcccccccccccccd_u64],
            false,
            0x3fed96be08fb2d7c_u64,
        ),
        (
            "flux=\"0.8\" flux_spread=\"0.45\"",
            [0.35, -0.65, 0.4],
            true,
            2014,
            [0x3ffb5451a5dac414_u64, 0xbffdf088c08e9a31_u64, 0x3fd47ae147ae147c_u64],
            false,
            0x3fca0e07de341c10_u64,
        ),
    ];
    for &(attrs, input, pz, seed, exp_xyz, exp_hide, exp_next) in cases {
        let (xyz, hidden, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "xyz mismatch for {attrs} at {input:?}");
        assert_eq!(hidden, exp_hide, "hidden mismatch for {attrs} at {input:?}");
        assert_eq!(next, exp_next, "rng mismatch for {attrs} at {input:?}");
    }

    // Edge cases: non-unit log separating java_log vs fast_pow, near-pole post_curl (+1e-300),
    // negative-power cpow (floor vs trunc), julia3Dz origin & i32::MIN, julian2 negative & i32::MIN,
    // omitted post_rblur_center_y (default 1.0), chained pre_circlecrop hide->unhide, staged post_circlecrop hide,
    // and FastMath.round negative half-tie + log(0) behavior.
    let edge_cases: &[Pr5Case<'_>] = &[
        (
            "log=\"0.85\"",
            [0.83, 0.9, 0.35],
            true,
            3001,
            [0x3fc60473ed6fa813_u64, 0x3fe6767a968274bd_u64, 0x3fd30a3d70a3d70a_u64],
            false,
            0x3fd08f7a23a11ef4_u64,
        ),
        (
            "linear3D=\"1\" post_curl=\"1\" post_curl_c1=\"-1\" post_curl_c2=\"0\"",
            [1.0, 0.0, 0.2],
            true,
            3002,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fc999999999999a_u64],
            false,
            0x3febd282eeb7a506_u64,
        ),
        (
            "cpow=\"0.9\" cpow_r=\"1.25\" cpow_i=\"-0.35\" cpow_power=\"-2.5\"",
            [-0.5, 0.8, 0.3],
            true,
            3003,
            [0x3fb6e3b652b827c9_u64, 0x3fe5d22939fa4a9f_u64, 0x3fd147ae147ae148_u64],
            false,
            0x3fe96fcce432df9a_u64,
        ),
        (
            "julia3Dz=\"0.85\" julia3Dz_power=\"-2147483648\"",
            [0.6, -0.8, 0.35],
            true,
            3005,
            [0xbf9633daeea4583b_u64, 0xbfeb30ef2900ab71_u64, 0x3de30a3d70a3d70a_u64],
            false,
            0x3fd832ac88306559_u64,
        ),
        (
            "julian2=\"0.85\" julian2_power=\"-3\" julian2_dist=\"1.2\"",
            [0.5, -0.7, 0.3],
            true,
            3006,
            [0xbfc7b8861e38e51d_u64, 0xbfec45ea9f896096_u64, 0x3fd051eb851eb852_u64],
            false,
            0x3feedda7d83dbb50_u64,
        ),
        (
            "julian2=\"0.85\" julian2_power=\"-2147483648\" julian2_dist=\"1.2\"",
            [0.5, -0.7, 0.3],
            true,
            3007,
            [0xbfeb24242e5d939a_u64, 0x3fac9b25b2224a73_u64, 0x3fd051eb851eb852_u64],
            false,
            0x3fdcbb8d2839771a_u64,
        ),
        (
            "linear3D=\"1\" post_rblur=\"0.9\" post_rblur_strength=\"0.65\" post_rblur_offset=\"0.3\" post_rblur_center_x=\"0.15\"",
            [0.8, 0.5, 0.2],
            true,
            3008,
            [0x3fe4570273b3cfaf_u64, 0x3fcd5e4832749afe_u64, 0x3fc999999999999a_u64],
            false,
            0x3fe9f1f0ceb3e3e2_u64,
        ),
        (
            "pre_circlecrop=\"1\" pre_circlecrop_radius=\"0.5\" pre_circlecrop_zero=\"1\" \
             pre_circlecrop#1#=\"0.9\" pre_circlecrop#1#_radius=\"1\" pre_circlecrop#1#_x=\"0.2\" pre_circlecrop#1#_zero=\"1\" \
             linear3D=\"1\"",
            [1.0, 0.0, 0.3],
            true,
            3009,
            [0x3f947ae147ae1478_u64, 0x0000000000000000_u64, 0x3fd3333333333333_u64],
            false,
            0x3fd3434e1d26869c_u64,
        ),
    ];
    for &(attrs, input, pz, seed, exp_xyz, exp_hide, exp_next) in edge_cases {
        let (xyz, hidden, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "edge xyz mismatch for {attrs} at {input:?}");
        assert_eq!(
            hidden, exp_hide,
            "edge hidden mismatch for {attrs} at {input:?}"
        );
        assert_eq!(next, exp_next, "edge rng mismatch for {attrs} at {input:?}");
    }

    // julia3Dz at exact origin (0, 0, 0.3): x=0, y=0, z=NaN.
    let (j3z_orig, _, j3z_orig_next) = run_case(
        "julia3Dz=\"0.85\" julia3Dz_power=\"3\"",
        [0.0, 0.0, 0.3],
        true,
        3004,
    );
    assert_eq!(j3z_orig[0], 0);
    assert_eq!(j3z_orig[1], 0);
    assert!(f64::from_bits(j3z_orig[2]).is_nan());
    assert_eq!(j3z_orig_next, 0x3fcaaced403559da_u64);

    // Staged hide interaction: pre_circlecrop keeps point visible (inside radius 2), then post_circlecrop hides it (outside radius 0.5).
    let (staged_xyz, staged_hide, _) = run_case(
        "pre_circlecrop=\"1\" pre_circlecrop_radius=\"2\" pre_circlecrop_zero=\"1\" \
         linear3D=\"1\" post_circlecrop=\"1\" post_circlecrop_radius=\"0.5\" post_circlecrop_zero=\"1\"",
        [1.0, 0.0, 0.2],
        false,
        3010,
    );
    assert!(staged_hide);
    assert_eq!([staged_xyz[0], staged_xyz[1]], [0, 0]);

    // FastMath.round semantics used by post_log_tile2: half-ties round toward +inf (-0.5 -> 0, -1.5 -> -1)
    // and log(0) saturates to i64::MIN as f64.
    let fast_round = |val: f64| ((val + 0.5).floor() as i64) as f64;
    assert_eq!(fast_round(-0.5), 0.0);
    assert_eq!(fast_round(-1.5), -1.0);
    assert_eq!(fast_round(crate::java_log::log(0.0)), i64::MIN as f64);

    // julian2 with power=0 early-returns before consuming RNG or adding preserve_z.
    let (jn2_zero, _, jn2_next) = run_case(
        "linear3D=\"1\" julian2=\"0.85\" julian2_power=\"0\"",
        [0.5, -0.7, 0.3],
        true,
        2009,
    );
    let mut ref_rng = Marsaglia::seeded(2009);
    assert_eq!(
        jn2_zero,
        [0.5_f64.to_bits(), (-0.7_f64).to_bits(), 0.3_f64.to_bits()]
    );
    assert_eq!(jn2_next, ref_rng.next().to_bits());

    // Fail-closed guards (including comment-hidden scanner markers and indexed-instance isolation).
    for bad in [
        base_tr
            .replacen(
                "<xform ",
                "<!-- <xform weight=\"7\" linear3D=\"1\" /> -->\n  <xform ",
                1,
            )
            .replacen("linear3D=\"0.75\"", "log=\"0.5\"", 1),
        base_tr.replace("linear3D=\"0.75\"", "julia3Dz=\"0.5\""),
        base_tr.replace("linear3D=\"0.75\"", "julia3Dz=\"0.5\" julia3Dz_power=\"0\""),
        base_tr.replace("linear3D=\"0.75\"", "julian2=\"0.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "julian2=\"0.5\" julian2_power=\"3\" julian2#1#=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_curl#1#_c1=\"0.2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "flux#1#=\"0.5\" flux#1#_fx_priority=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" linear3D=\"0.75\" post_log_tile2#1#=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_rblur=\"1\" post_rblur_fx_priority=\"0\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_curl_c1=\"0.2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" pre_circlecrop=\"1\" pre_circlecrop_fx_priority=\"0\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"VALUE_NOISE\" linear3D=\"0.75\" post_log_tile2=\"1\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "cpow='0.5'"),
        base_tr.replace("linear3D=\"0.75\"", "linear3D='0.75' log=\"0.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "polar2=\"0.5\" polar2_fx_priority=\"1\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "flux=\"0.5\" flux_spread=\"NaN\""),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn longtail_solid_batch_pins_java_bits_and_guards() {
    let base = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_") || k.starts_with("post_bokeh_"),
        )
    };
    let ordinary = include_str!("../../../fixtures/translation-only.flame");
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };

    let run_xml = |attrs: &str, preserve_z: bool, input: [f64; 3]| -> ([u64; 3], u64, u64) {
        let xml = base
            .replace(
                "preserve_z=\"1\"",
                if preserve_z {
                    "preserve_z=\"1\""
                } else {
                    "preserve_z=\"0\""
                },
            )
            .replacen("linear3D=\"1\"", attrs, 1);
        let mut scene = parse_solid(&xml).unwrap_or_else(|e| panic!("failed parsing {attrs}: {e}"));
        let mut xf = scene.layers.remove(0).transforms.remove(2);
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = identity;
        xf.affine_yz_zx = [identity, identity];
        xf.post = [identity, identity, identity];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.25,
            palette_color: None,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, preserve_z);
        (
            [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
            pt.color.to_bits(),
            rng.next().to_bits(),
        )
    };

    // 1. Pin all 10 PR 3 variations (15 modes/priorities) bit-for-bit against JWildfire 9.20.
    assert_eq!(
        run_xml(
            "bwrands=\"0.8\" bwrands_cellsize=\"1.0\" bwrands_loonie_chance=\"1.0\" bwrands_petals_chance=\"0.0\" bwrands_inner_twist=\"0.3\" bwrands_outer_twist=\"-0.2\"",
            true,
            [0.45, 0.55, 0.8],
        ),
        (
            [0x3fe6490288bb62d5, 0x3fe32ca69bc97327, 0x3fe47ae147ae147c],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "bwrands=\"0.8\" bwrands_cellsize=\"1.0\" bwrands_loonie_chance=\"0.0\" bwrands_petals_chance=\"1.0\" bwrands_minpetals=\"4\" bwrands_maxpetals=\"9\"",
            true,
            [0.45, 0.55, 0.8],
        ),
        (
            [0x3fe565be6e674ba7, 0x3fe16baae726476c, 0x3fe47ae147ae147c],
            0x3fd0000000000000,
            0x3fec20edfc3841dc,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" bwrands=\"0.7\" bwrands_fx_priority=\"1\" bwrands_cellsize=\"1.0\" bwrands_loonie_chance=\"0.0\" bwrands_petals_chance=\"0.0\" bwrands_gain=\"1.5\" bwrands_space=\"0.2\"",
            true,
            [0.9, 1.1, 0.8],
        ),
        (
            [0x3feca32d83ab8ec4, 0x3fee6eb2dd845076, 0x3fe5c28f5c28f5c2],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "juliascope=\"0.85\" juliascope_power=\"3\" juliascope_dist=\"1.25\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0xbfe1d9d6f6ef9399, 0xbfdf49a5d57c41e1, 0x3fe5c28f5c28f5c3],
            0x3fd0000000000000,
            0x3fec20edfc3841dc,
        )
    );
    assert_eq!(
        run_xml(
            "voron=\"0.4\" voron_k=\"2.75\" voron_step=\"0.51\" voron_num=\"3\" voron_xseed=\"5\" voron_yseed=\"7\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc7f915bba46d0d, 0xbfc39a3d6f24e6a5, 0x3fd47ae147ae147c],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" voron=\"0.4\" voron_fx_priority=\"1\" voron_k=\"2.75\" voron_step=\"0.51\" voron_num=\"3\" voron_xseed=\"5\" voron_yseed=\"7\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fd0e88206223352, 0xbfe06f8046d9b3fe, 0x3fe1eb851eb851ec],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "dc_cube=\"0.75\" dc_cube_c1=\"0.15\" dc_cube_c2=\"0.28\" dc_cube_c3=\"0.35\" dc_cube_c4=\"0.45\" dc_cube_c5=\"0.55\" dc_cube_c6=\"0.65\" dc_cube_x=\"1.2\" dc_cube_y=\"0.8\" dc_cube_z=\"1.5\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3feccccccccccccc, 0x3fd35334c1d9d99d, 0x3feb4a17777e942f],
            0x3fd1eb851eb851ec,
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_xml(
            "split=\"0.7\" split_xsize=\"0.45\" split_ysize=\"0.65\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fd1eb851eb851eb, 0xbfdae147ae147ae1, 0x3fe1eb851eb851eb],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "hypertile3D1=\"0.78\" hypertile3D1_p=\"4\" hypertile3D1_q=\"5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc06e0f476c941b, 0xbfe81374b7d47665, 0x3fd06e0ebcd98f0e],
            0x3fd0000000000000,
            0x3fec20edfc3841dc,
        )
    );
    assert_eq!(
        run_xml(
            "bubble2=\"-0.412\" bubble2_x=\"1.2\" bubble2_y=\"0.9\" bubble2_z=\"0.35\"",
            false,
            [0.4, -0.6, -0.8],
        ),
        (
            [0xbfc39f691d62ec53, 0x3fc61356410f49df, 0x3fe205f347b975bb],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.9\" pre_wave3D_wf_fx_priority=\"-1\" pre_wave3D_wf_axis=\"2\" pre_wave3D_wf_wavelen=\"0.6\" pre_wave3D_wf_phase=\"0.25\" pre_wave3D_wf_damping=\"0.05\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd84aa359b131b8, 0x3fd999999999999a],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.9\" pre_wave3D_wf_fx_priority=\"-1\" pre_wave3D_wf_axis=\"3\" pre_wave3D_wf_wavelen=\"0.6\" pre_wave3D_wf_phase=\"0.25\" pre_wave3D_wf_damping=\"0.05\" pre_wave3D_wf_centre_x=\"0.1\" pre_wave3D_wf_centre_y=\"-0.2\" pre_wave3D_wf_centre_z=\"0.15\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fd2403d5aeb210a, 0xbfda77c946064e2e, 0x3fe2b486bc1852b9],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.948\" pre_wave3D_wf_fx_priority=\"1\" pre_wave3D_wf_axis=\"2\" pre_wave3D_wf_wavelen=\"2.78\" pre_wave3D_wf_phase=\"0.0\" pre_wave3D_wf_damping=\"0.01\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd3333333333333, 0x3fd999999999999a],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "curl_sp=\"1.0\" curl_sp_pow=\"0.94\" curl_sp_c1=\"-0.01\" curl_sp_c2=\"0.03\" curl_sp_sx=\"0.1\" curl_sp_sy=\"-0.05\" curl_sp_dc=\"0.4\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fe0722fe18b8e19, 0xbfe55fffbd1d54a4, 0x3ff0329b196a48cc],
            0x3fd20cdeb5150f9e,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "post_zscale_wf=\"0.9\" post_zscale_wf_fx_priority=\"0\" post_zscale_wf_ztranslate=\"0.25\" linear3D=\"0.5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd3333333333333, 0x3fe4cccccccccccd],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "post_zscale_wf=\"0.9\" post_zscale_wf_fx_priority=\"1\" post_zscale_wf_ztranslate=\"0.25\" linear3D=\"0.5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd3333333333333, 0x3fe3851eb851eb86],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    // Zero wavelength in pre_wave3D_wf canonicalizes NaN to Java's positive quiet NaN (0x7ff8...).
    assert_eq!(
        run_xml(
            "pre_wave3D_wf=\"0.9\" pre_wave3D_wf_fx_priority=\"-1\" pre_wave3D_wf_axis=\"2\" pre_wave3D_wf_wavelen=\"0.0\" pre_wave3D_wf_phase=\"0.0\" pre_wave3D_wf_damping=\"0.0\" linear3D=\"0.5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0x7ff8000000000000, 0x3fd999999999999a],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    // bwrands with preserve_z=false leaves accumulated -0.0 untouched (matching Java).
    assert_eq!(
        run_xml(
            "post_zscale_wf=\"-0.0\" post_zscale_wf_ztranslate=\"-0.0\" bwrands=\"0.8\" bwrands_cellsize=\"1.0\"",
            false,
            [0.45, 0.55, 0.8],
        )
        .0[2],
        (-0.0_f64).to_bits()
    );

    // 2. Fail-closed guards: juliascope missing/zero power, bad priorities, FAST/ordinary/weighted/non-canonical/orphan params.
    for bad in [
        base.replacen("linear3D=\"1\"", "juliascope=\"0.5\"", 1),
        base.replacen(
            "linear3D=\"1\"",
            "juliascope=\"0.5\" juliascope_power=\"0\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.5\" pre_wave3D_wf_fx_priority=\"0\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "bwrands=\"0.5\" bwrands_fx_priority=\"-1\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "voron=\"0.5\" voron_fx_priority=\"-1\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "dc_cube=\"0.5\" dc_cube_fx_priority=\"1\"",
            1,
        ),
        base.replacen("linear3D=\"1\"", "split=\"0.5\" split_fx_priority=\"1\"", 1),
        base.replacen(
            "linear3D=\"1\"",
            "hypertile3D1=\"0.5\" hypertile3D1_fx_priority=\"1\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "bubble2=\"0.5\" bubble2_fx_priority=\"1\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "curl_sp=\"0.5\" curl_sp_fx_priority=\"1\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "post_zscale_wf=\"0.5\" post_zscale_wf_fx_priority=\"-1\"",
            1,
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
        )
        .replacen("linear3D=\"1\"", "bwrands=\"0.5\"", 1),
        base.replacen(
            "linear3D=\"1\"",
            "wfield_type=\"VALUE_NOISE\" voron=\"0.5\"",
            1,
        ),
        base.replacen("linear3D=\"1\"", "dc_cube='0.5'", 1),
        base.replacen("linear3D=\"1\"", "linear3D=\"1\" curl_sp_pow=\"1.2\"", 1),
    ] {
        assert!(parse_solid(&bad).is_err(), "expected err for: {bad}");
    }
    for ordinary_ok in [
        "bwrands=\"0.5\"",
        "juliascope=\"0.5\" juliascope_power=\"2\"",
        "voron=\"0.5\"",
        "dc_cube=\"0.5\"",
        "split=\"0.5\"",
        "hypertile3D1=\"0.5\"",
        "bubble2=\"0.5\"",
        "pre_wave3D_wf=\"0.5\"",
        "curl_sp=\"0.5\"",
        "post_zscale_wf=\"0.5\"",
    ] {
        assert!(
            parse_ordinary(&ordinary.replace(
                "linear3D=\"0.75\"",
                &format!("{ordinary_ok} linear3D=\"0.75\"")
            ))
            .is_ok(),
            "expected ordinary ok for: {ordinary_ok}"
        );
    }
}

#[test]
fn shadowed_3d_cluster_pins_java_bits_and_guards() {
    let base = include_str!("../../../fixtures/solid-waves22.flame");
    let ordinary = include_str!("../../../fixtures/translation-only.flame");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_") || k.starts_with("post_bokeh_"),
        )
    };
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };
    let eval_steps = |var_attrs: &str,
                      seed: i64,
                      pz: bool,
                      init_col: f64,
                      steps: usize|
     -> Vec<([u64; 3], u64, u64)> {
        let xml = base
            .replace(
                "preserve_z=\"1\"",
                if pz {
                    "preserve_z=\"1\""
                } else {
                    "preserve_z=\"0\""
                },
            )
            .replacen("linear3D=\"1\"", var_attrs, 1);
        let mut scene =
            parse_solid(&xml).unwrap_or_else(|e| panic!("parse failed for {var_attrs}: {e}"));
        let mut t = scene.layers.remove(0).transforms.remove(2);
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        t.affine = [0.8, -0.2, 0.3, 0.9, 0.15, -0.25];
        t.affine_yz_zx = [identity, identity];
        t.post = [identity, identity, identity];
        t.color = 0.0;
        t.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&t, &mut rng);
        state.affine = AffinePath::Identity;
        let mut out = Vec::with_capacity(steps);
        for _ in 0..steps {
            let mut pt = Point {
                hidden: false,
                palette_color: None,
                x: 0.3,
                y: -0.4,
                z: 0.5,
                color: init_col,
                material: 0.0,
                color_mods: [0.0; 4],
            };
            pt.apply(&t, &mut rng, &mut state, pz);
            let next = rng.next().to_bits();
            out.push((
                [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
                pt.color.to_bits(),
                next,
            ));
        }
        out
    };

    // 1. mobiq
    let mobiq_out = eval_steps(
        r#"mobiq="0.85" mobiq_qat="1.1" mobiq_qax="0.2" mobiq_qay="-0.3" mobiq_qaz="0.4" mobiq_qbt="-0.1" mobiq_qbx="0.5" mobiq_qby="0.2" mobiq_qbz="-0.2" mobiq_qct="0.3" mobiq_qcx="-0.4" mobiq_qcy="0.1" mobiq_qcz="0.25" mobiq_qdt="0.9" mobiq_qdx="0.15" mobiq_qdy="-0.2" mobiq_qdz="0.35""#,
        103,
        true,
        0.0,
        1,
    );
    assert_eq!(
        mobiq_out[0],
        (
            [0x3fd54dc2cf307fb8, 0xbfb8b9c0f077f513, 0x3fdd9e847565083b],
            0,
            0x3fca3f0067347e01
        )
    );

    // 2. mobius3D_with_inverse (normalize=1 and normalize=0, 2 draws each)
    let m3d_n1 = eval_steps(
        r#"mobius3D_with_inverse="0.65" mobius3D_with_inverse_a_re="1.8" mobius3D_with_inverse_a_im="0.2" mobius3D_with_inverse_aj="-0.1" mobius3D_with_inverse_ak="0.15" mobius3D_with_inverse_b_re="0.3" mobius3D_with_inverse_b_im="-0.9" mobius3D_with_inverse_bj="0.2" mobius3D_with_inverse_bk="-0.05" mobius3D_with_inverse_c_re="-0.2" mobius3D_with_inverse_c_im="-0.8" mobius3D_with_inverse_cj="0.15" mobius3D_with_inverse_ck="0.1" mobius3D_with_inverse_d_re="0.4" mobius3D_with_inverse_d_im="0.3" mobius3D_with_inverse_dj="-0.2" mobius3D_with_inverse_dk="0.05" mobius3D_with_inverse_normalize="1""#,
        105,
        true,
        0.0,
        2,
    );
    assert_eq!(
        m3d_n1[0],
        (
            [0xc007dba40a517d82, 0x3ff50f42bf6d9264, 0x400012355bdc1d0b],
            0,
            0x3fdad7949835af29
        )
    );
    assert_eq!(
        m3d_n1[1],
        (
            [0x3fa4b92c347d582a, 0x3fcaeda3bfd4aa79, 0xbf99ccf7626c3903],
            0,
            0x3fe582cef02b059e
        )
    );
    let m3d_n0 = eval_steps(
        r#"mobius3D_with_inverse="0.65" mobius3D_with_inverse_a_re="1.8" mobius3D_with_inverse_a_im="0.2" mobius3D_with_inverse_aj="-0.1" mobius3D_with_inverse_ak="0.15" mobius3D_with_inverse_b_re="0.3" mobius3D_with_inverse_b_im="-0.9" mobius3D_with_inverse_bj="0.2" mobius3D_with_inverse_bk="-0.05" mobius3D_with_inverse_c_re="-0.2" mobius3D_with_inverse_c_im="-0.8" mobius3D_with_inverse_cj="0.15" mobius3D_with_inverse_ck="0.1" mobius3D_with_inverse_d_re="0.4" mobius3D_with_inverse_d_im="0.3" mobius3D_with_inverse_dj="-0.2" mobius3D_with_inverse_dk="0.05" mobius3D_with_inverse_normalize="0""#,
        104,
        true,
        0.0,
        2,
    );
    assert_eq!(
        m3d_n0[0],
        (
            [0x3fa6dcc7d5503924, 0x3fce9166453c793b, 0x3f895b56f6e7a71b],
            0,
            0x3fefcfa4203f9f48
        )
    );
    assert_eq!(
        m3d_n0[1],
        (
            [0xbff81168b2c8ca46, 0x3fec72d22ddea62e, 0x3ffe1b7b930c1428],
            0,
            0x3fed78561c3af0ac
        )
    );

    // 3. mobiusN (power=2.4, power clamp |0.3|->1.0, and post priority 1)
    let mn_24 = eval_steps(
        r#"mobiusN="0.9" mobiusN_power="2.4" mobiusN_dist="1.25""#,
        106,
        true,
        0.0,
        1,
    );
    assert_eq!(
        mn_24[0],
        (
            [0x3fd7c6d9bba2001d, 0xbfe1b022d61571ff, 0x3fdccccccccccccd],
            0,
            0x3fc5621d202ac43a
        )
    );
    let mn_cl = eval_steps(
        r#"mobiusN="0.9" mobiusN_power="0.3" mobiusN_dist="1.0""#,
        107,
        false,
        0.0,
        1,
    );
    assert_eq!(
        mn_cl[0],
        (
            [0x3fa885c9dc5b9e10, 0xbfe54e4102156011, 0],
            0,
            0x3fe81d18dc303a32
        )
    );
    let mn_post = eval_steps(
        r#"linear3D="1" mobiusN="0.9" mobiusN_fx_priority="1" mobiusN_power="2.4" mobiusN_dist="1.25""#,
        106,
        true,
        0.0,
        1,
    );
    assert_eq!(
        mn_post[0],
        (
            [0x3fe57d06776a99a8, 0xbfee7cefa2e23ecc, 0x3fee666666666666],
            0,
            0x3fc5621d202ac43a
        )
    );
    {
        let origin_xml = base.replacen(
            "linear3D=\"1\"",
            r#"mobiusN="1.0" mobiusN_re_a="1" mobiusN_re_b="0" mobiusN_re_c="0" mobiusN_re_d="1" mobiusN_im_a="0" mobiusN_im_b="0" mobiusN_im_c="0" mobiusN_im_d="0" mobiusN_power="4" mobiusN_dist="-0.25""#,
            1,
        );
        let mut sc = parse_solid(&origin_xml).unwrap();
        let mut xf = sc.layers.remove(0).transforms.remove(2);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        let mut rng = Marsaglia::seeded(107);
        let mut st = VariationState::new(&xf, &mut rng);
        st.affine = AffinePath::Identity;
        let mut pt = Point {
            hidden: false,
            palette_color: None,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        pt.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(
            (
                [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
                rng.next().to_bits()
            ),
            (
                [0x81a56e1fc2f8f694, 0x00000000017a38b7, 0],
                0x3fe81d18dc303a32
            )
        );
    }

    // 4. square3D
    let sq3d = eval_steps(r#"square3D="1.25""#, 108, true, 0.0, 1);
    assert_eq!(
        sq3d[0],
        (
            [0xbfdbaf8043675f00, 0x3fc998ebd0d331d7, 0x3fe38234373f0468],
            0,
            0x3fde6b72d7bcd6e6
        )
    );

    // 5. truchet_ae (explicit angle stateful 3 steps + omitted angle matches copied-flame cosang=1 + reinit lifecycle + min-seed)
    let tae_steps = eval_steps(
        r#"truchet_ae="0.8" truchet_ae_seed="7" truchet_ae_step="0.45" truchet_ae_width="0.3" truchet_ae_angle="0.25" truchet_ae_layout="2" truchet_ae_style="3""#,
        109,
        true,
        0.0,
        3,
    );
    assert_eq!(
        tae_steps[0],
        (
            [0xbff0000000000000, 0x3ff0000000000000, 0x3fd999999999999a],
            0x3fe0000000000000,
            0x3fb2d01fe025a040
        )
    );
    assert_eq!(
        tae_steps[1],
        (
            [0xbff8000000000000, 0x3ff8000000000000, 0x3fd999999999999a],
            0x3fe8000000000000,
            0x3fcd00c8ff3a0192
        )
    );
    assert_eq!(
        tae_steps[2],
        (
            [0xbfd0000000000000, 0x3fd0000000000000, 0x3fd999999999999a],
            0x3fec000000000000,
            0x3fd46d8b1e28db16
        )
    );
    let tae_omit = eval_steps(
        r#"truchet_ae="0.8" truchet_ae_layout="0" truchet_ae_style="5""#,
        110,
        false,
        0.0,
        1,
    );
    assert_eq!(
        tae_omit[0],
        (
            [0x3ff0000000000000, 0x3ffb333333333333, 0],
            0x3fe0000000000000,
            0x3fe06a8d9820d51b
        )
    );
    {
        let xml = base.replacen(
            "linear3D=\"1\"",
            r#"truchet_ae="0.8" truchet_ae_seed="-2147483648" truchet_ae_step="0.8" truchet_ae_layout="0" truchet_ae_style="0""#,
            1,
        );
        let sc = parse_solid(&xml).unwrap();
        let xf = &sc.layers[0].transforms[2];
        match xf.variations[0].kind {
            VariationKind::TruchetAE(tae) => {
                assert_eq!(tae.seed, i32::MIN);
                assert_eq!(tae.cosang, 1.0);
                assert_eq!(tae.sinang, 0.0);
            }
            _ => panic!("expected TruchetAE"),
        }
        let mut rng = Marsaglia::seeded(109);
        let mut st = VariationState::new(xf, &mut rng);
        st.truchet_ae[0].1 = [1.0, 2.0, 0.3, 0.4];
        st.reinit(xf, &mut rng, false, &|| false);
        assert_eq!(st.truchet_ae[0].1, [1.0, 2.0, 0.3, 0.4]);
        st.reinit(xf, &mut rng, true, &|| false);
        assert_eq!(st.truchet_ae[0].1, [0.0; 4]);
    }

    // 6. dc_carpet3D (direct unit check with exact affine input (0.3, -0.4, 0.5) matching Java probe)
    let dcc1 = eval_steps(
        r#"dc_carpet3D="0.75" dc_carpet3D_origin="0.7" dc_carpet3D_stretch_x="1.2" dc_carpet3D_stretch_y="0.9" dc_carpet3D_scale_x="0.8" dc_carpet3D_scale_y="1.1" dc_carpet3D_scale_z="0.5" dc_carpet3D_offset_z="0.1" dc_carpet3D_reset_z="0" dc_carpet3D_sides="1""#,
        101,
        true,
        0.4,
        1,
    );
    assert_eq!(
        dcc1[0],
        (
            [0xbfe26e978d4fdf3b, 0xbff05e353f7ced93, 0x3fe47391beaa80bd],
            0x3fc999999999999a,
            0x3fd54e28c02a9c52
        )
    );
    let dcc2 = eval_steps(
        r#"dc_carpet3D="0.75" dc_carpet3D_reset_z="1" dc_carpet3D_scale_z="0.6" dc_carpet3D_offset_z="-0.2""#,
        102,
        true,
        0.35,
        1,
    );
    assert_eq!(
        dcc2[0],
        (
            [0x3ff070a3d70a3d70, 0x3f970a3d70a3d710, 0xbfb851eb851eb853],
            0x3fc6666666666666,
            0x3fe3d9dd8727b3bb
        )
    );

    // 7. Admission across OFF, FAST, SMOOTH + fail-closed guards (priority overrides, orphans, weighting, non-canonical, ordinary)
    for v in [
        r#"dc_carpet3D="0.5""#,
        r#"mobiq="0.5""#,
        r#"mobius3D_with_inverse="0.5""#,
        r#"mobiusN="0.5""#,
        r#"linear3D="1" mobiusN="0.5" mobiusN_fx_priority="1""#,
        r#"square3D="0.5""#,
        r#"truchet_ae="0.5""#,
    ] {
        for sh in ["OFF", "FAST", "SMOOTH"] {
            let ok = base
                .replacen(
                    r#"sld_render_shadow_type="FAST""#,
                    &format!(r#"sld_render_shadow_type="{sh}""#),
                    1,
                )
                .replacen(r#"linear3D="1""#, v, 1);
            assert!(parse_solid(&ok).is_ok(), "expected ok for {sh} {v}");
        }
        let ord_attr = if v.contains("linear3D=") {
            v.to_string()
        } else {
            format!("{v} linear3D=\"0.75\"")
        };
        assert!(
            parse_ordinary(&ordinary.replace("linear3D=\"0.75\"", &ord_attr)).is_ok(),
            "ordinary must accept {v}"
        );
    }
    for bad in [
        r#"dc_carpet3D="0.5" dc_carpet3D_fx_priority="1""#,
        r#"mobiq="0.5" mobiq_fx_priority="1""#,
        r#"mobius3D_with_inverse="0.5" mobius3D_with_inverse_fx_priority="1""#,
        r#"mobiusN="0.5" mobiusN_fx_priority="-1""#,
        r#"square3D="0.5" square3D_fx_priority="1""#,
        r#"truchet_ae="0.5" truchet_ae_fx_priority="1""#,
        r#"linear3D="1" dc_carpet3D_origin="0.5""#,
        r#"linear3D="1" mobiq_qat="1.0""#,
        r#"linear3D="1" mobius3D_with_inverse_a_re="1.0""#,
        r#"linear3D="1" mobiusN_power="2.0""#,
        r#"linear3D="1" truchet_ae_seed="1""#,
        r#"wfield_type="VALUE_NOISE" mobiq="0.5""#,
        "square3D='0.5'",
    ] {
        assert!(
            parse_solid(&base.replacen(r#"linear3D="1""#, bad, 1)).is_err(),
            "expected err for: {bad}"
        );
    }
}

impl Point {
    fn circlize(
        [x, y]: [f64; 2],
        sides: f64,
        rotation: f64,
        amount: f64,
        to_circle: bool,
    ) -> [f64; 2] {
        use crate::fast_sin::{cos, sin};
        use std::f64::consts::{PI, TAU};
        let angle = crate::fast_atan::atan2(y, x);
        let radius = crate::fast_sqrt::sqrt(x * x + y * y) + 1e-300;
        let delta = angle - rotation;
        let sector = PI / sides;
        let factor =
            cos(sector) / cos(delta - sector * (2.0 * ((sides * delta) / TAU).floor() + 1.0));
        let target = if to_circle {
            radius / factor
        } else {
            radius * factor
        };
        let radius = (1.0 - amount) * radius + amount * target;
        [radius * cos(angle), radius * sin(angle)]
    }

    #[cfg(test)]
    fn apply(
        &mut self,
        t: &Transform,
        rng: &mut Marsaglia,
        variation_state: &mut VariationState,
        preserve_z: bool,
    ) {
        self.apply_inner(t, rng, variation_state, preserve_z, &|| false);
    }

    fn apply_inner(
        &mut self,
        t: &Transform,
        rng: &mut Marsaglia,
        variation_state: &mut VariationState,
        preserve_z: bool,
        cancelled: &impl Fn() -> bool,
    ) {
        let [_, _, d, e, tx, ty] = t.affine;
        let [yz, zx] = t.affine_yz_zx.each_ref();
        let [mut ax, mut ay, mut az] = variation_state
            .affine
            .apply([self.x, self.y, self.z], [&t.affine, yz, zx]);
        let affine_weight = t
            .affine_weight
            .as_ref()
            .map(|field| (field, field.at([ax, ay, az])));
        let color_weight = t.cellular_color.as_ref().map(|field| {
            let value = crate::cellular_noise::distance2(
                [ax, ay, az],
                field.seed,
                field.frequency,
                field.manhattan,
            );
            1.0 + value * field.scale
        });
        let color_weight = color_weight.or_else(|| {
            t.cubic_color.as_ref().map(|field| {
                let value = crate::cubic_noise::fbm(
                    [self.x, self.y, self.z],
                    field.seed,
                    field.frequency,
                    field.gain,
                    field.lacunarity,
                    field.octaves,
                );
                1.0 + value * field.scale
            })
        });
        // Pre-stage order also determines which variation consumes the next draw.
        for (index, v) in t.variations.iter().enumerate() {
            match v.kind {
                VariationKind::PrePostCirclize {
                    sides,
                    rotation,
                    reverse,
                } => {
                    [ax, ay] = Self::circlize([ax, ay], sides, rotation, v.amount, !reverse);
                }
                VariationKind::PrePostMobius {
                    coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                } if v.amount != 0.0 => {
                    let ur = dr * ax - di * ay - br;
                    let ui = dr * ay + di * ax - bi;
                    let vr = -cr * ax + ci * ay + ar;
                    let vi = -cr * ay - ci * ax + ai;
                    let denom = vr * vr + vi * vi;
                    if denom != 0.0 {
                        let scale = 1.0 / (v.amount * denom);
                        [ax, ay] = [scale * (ur * vr + ui * vi), scale * (ui * vr - ur * vi)];
                    }
                }
                VariationKind::PreWaves22(waves) => {
                    let [u, w] = waves22([ax, ay], waves, v.amount);
                    ax += u;
                    ay += w;
                    if preserve_z {
                        az += v.amount * az;
                    }
                }
                VariationKind::PreZScale => az *= v.amount,
                VariationKind::PreZTranslate => az += v.amount,
                VariationKind::PreCircleCrop {
                    radius,
                    x: cx,
                    y: cy,
                    c_a,
                    zero,
                } => {
                    ax -= cx;
                    ay -= cy;
                    let rad = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let ang = crate::fast_atan::atan2(ay, ax);
                    let rdc = radius + (rng.next() * 0.5 * c_a);
                    let esc = rad > radius;
                    let cr0 = zero == 1;
                    let s = crate::fast_sin::sin(ang);
                    let c = crate::fast_sin::cos(ang);
                    self.hidden = false;
                    if cr0 && esc {
                        ax = 0.0;
                        ay = 0.0;
                        self.hidden = true;
                    } else if !cr0 && esc {
                        ax = v.amount * rdc * c + cx;
                        ay = v.amount * rdc * s + cy;
                    } else {
                        ax = v.amount * ax + cx;
                        ay = v.amount * ay + cy;
                    }
                }
                VariationKind::PreAuger {
                    freq,
                    weight,
                    sym,
                    scale,
                } => {
                    let s = crate::fast_sin::sin(freq * ax);
                    let t = crate::fast_sin::sin(freq * ay);
                    let dy = ay + weight * (scale * s * 0.5 + ay.abs() * s);
                    let dx = ax + weight * (scale * t * 0.5 + ax.abs() * t);
                    ax += v.amount * (ax + sym * (dx - ax));
                    ay += v.amount * dy;
                    if preserve_z {
                        az += v.amount * az;
                    }
                }
                VariationKind::PreSpherical => {
                    let scale = v.amount / (ax * ax + ay * ay + 1.0e-300);
                    ax *= scale;
                    ay *= scale;
                }
                VariationKind::PreCurl { c1, c2 } => {
                    [ax, ay] = curl(ax, ay, c1, c2, v.amount);
                }
                VariationKind::PreBlur => {
                    let state = slot_get_mut(&mut variation_state.pre_blur, index)
                        .expect("initialized pre-blur state");
                    let angle = rng.next() * 2.0 * std::f64::consts::PI;
                    let [a, b, c, d, e, f] = state.draws;
                    let radius = v.amount * (a + b + c + d + e + f - 3.0);
                    state.draws[state.index] = rng.next();
                    // The Java mask visits only slots 0 and 1, not all six.
                    state.index = (state.index + 1) & 5;
                    ax += radius * crate::fast_sin::cos(angle);
                    ay += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::PreBlur3D => {
                    let state = slot_get_mut(&mut variation_state.pre_blur3d, index)
                        .expect("initialized pre_blur3D state");
                    let azimuth = rng.next() * 2.0 * std::f64::consts::PI;
                    let sina = crate::fast_sin::sin(azimuth);
                    let cosa = crate::fast_sin::cos(azimuth);
                    let [a, b, c, d, e, f] = state.draws;
                    let radius = v.amount * (a + b + c + d + e + f - 3.0);
                    state.draws[state.index] = rng.next();
                    // The Java mask visits only slots 0 and 1, not all six.
                    state.index = (state.index + 1) & 5;
                    let polar = rng.next() * std::f64::consts::PI;
                    let sinb = crate::fast_sin::sin(polar);
                    let cosb = crate::fast_sin::cos(polar);
                    ax += radius * sinb * cosa;
                    ay += radius * sinb * sina;
                    az += radius * cosb;
                }
                VariationKind::PreWave3DWf {
                    axis,
                    wavelen,
                    phase,
                    damping,
                    centre: [cx, cy, cz],
                } => {
                    let dx = ax - cx;
                    let dy = ay - cy;
                    let dz = az - cz;
                    let r = match axis {
                        3 => crate::fast_sqrt::sqrt(dx * dx + dy * dy + dz * dz),
                        1 => crate::fast_sqrt::sqrt(dy * dy + dz * dz),
                        2 => crate::fast_sqrt::sqrt(dz * dz + dx * dx),
                        _ => crate::fast_sqrt::sqrt(dx * dx + dy * dy),
                    };
                    let dl = r / wavelen;
                    let mut amplitude = v.amount;
                    if damping.abs() > 1.0e-300 {
                        amplitude *= crate::fast_ejulia::exp(-dl * damping);
                    }
                    let wave_sin = crate::fast_sin::sin(2.0 * std::f64::consts::PI * dl + phase);
                    let wave_sin = if wave_sin.is_nan() {
                        f64::from_bits(0x7ff8_0000_0000_0000)
                    } else {
                        wave_sin
                    };
                    let amp = amplitude * wave_sin;
                    match axis {
                        3 => {
                            let l = crate::fast_sqrt::sqrt(dx * dx + dy * dy + dz * dz) + 1.0e-16;
                            ax += (dx / l) * amp;
                            ay += (dy / l) * amp;
                            az += (dz / l) * amp;
                        }
                        1 => ax += amp,
                        2 => ay += amp,
                        _ => az += amp,
                    }
                }
                VariationKind::Crop {
                    post: false,
                    bounds,
                    scatter,
                    zero,
                } => {
                    let (xy, hidden) = crop([ax, ay], bounds, scatter, zero, v.amount, rng);
                    [ax, ay] = xy;
                    self.hidden = hidden;
                }
                _ => {}
            }
        }
        let mut color = if t.diffuse_color {
            let c1 = (1.0 + t.symmetry) * 0.5;
            let c2 = t.color * (1.0 - t.symmetry) * 0.5;
            self.color * c1 + c2
        } else {
            self.color
        };
        let mut x = 0.0;
        let mut y = 0.0;
        let mut z = 0.0;
        for (var_index, variation) in t.variations.iter().enumerate() {
            let mut amount = variation.amount;
            if let Some((field, value)) = affine_weight {
                if field.amount.abs() > 1e-8 && value.abs() > 1e-8 {
                    amount *= 1.0 + value * field.amount;
                }
            }
            if let Some(field) = &t.simplex_amount {
                if field.intensity.abs() > 1e-8 {
                    let value = crate::simplex_noise::fbm(
                        [ax, ay, az],
                        field.seed,
                        field.frequency,
                        field.gain,
                        field.lacunarity,
                        field.octaves,
                    );
                    if value.abs() > 1e-8 {
                        amount *= 1.0 + value * field.intensity;
                    }
                }
            }
            match variation.kind {
                VariationKind::PreBlur
                | VariationKind::PreBlur3D
                | VariationKind::PreWave3DWf { .. }
                | VariationKind::PreWaves22(_)
                | VariationKind::PreCurl { .. }
                | VariationKind::PreSpherical
                | VariationKind::PreZScale
                | VariationKind::PreZTranslate
                | VariationKind::PreCircleCrop { .. }
                | VariationKind::PreAuger { .. }
                | VariationKind::Crop { .. }
                | VariationKind::Flatten
                | VariationKind::PrePostCirclize { .. }
                | VariationKind::PrePostMobius { .. }
                | VariationKind::PostSmartCrop(_)
                | VariationKind::PostRBlur { .. }
                | VariationKind::PostCurl { .. }
                | VariationKind::PostLogTile2 { .. }
                | VariationKind::PostPointCrop { .. }
                | VariationKind::PostCircleCrop { .. }
                | VariationKind::PostMirror { .. }
                | VariationKind::PostSpherical
                | VariationKind::PostInflateZ
                | VariationKind::PostCurl3D { .. }
                | VariationKind::NativePostCurl3D { .. }
                | VariationKind::PostWaves2B(_)
                | VariationKind::PostWaves23D { .. }
                | VariationKind::PostWaves2 { .. }
                | VariationKind::PostMobius { .. }
                | VariationKind::PostLinear3D
                | VariationKind::PostBlob3D { .. }
                | VariationKind::PostHypertile3D2 { .. }
                | VariationKind::PostSplits { .. }
                | VariationKind::PostBWRands(_)
                | VariationKind::PostVoron { .. }
                | VariationKind::PostNoopPreWave3DWf
                | VariationKind::PostZScaleWf { .. }
                | VariationKind::PostMobiusN(_)
                | VariationKind::PostPointSymmetry { .. } => continue,
                VariationKind::StrangeAttractor => {
                    let [u, v, w] = t
                        .attractor
                        .as_ref()
                        .expect("validated attractor")
                        .sample(rng);
                    x += amount * u;
                    y += amount * v;
                    z += amount * w;
                }
                VariationKind::Inversion {
                    shape_id,
                    scale,
                    rotation,
                    shape: [a, b, c, d, e, f],
                    pnorm_shape,
                } => {
                    use crate::fast_pow::pow;
                    use crate::fast_sin::{cos, sin};
                    let angle = crate::fast_atan::atan2(ay, ax);
                    let t = angle - rotation;
                    let radius = if shape_id == 4 {
                        cos((a / b) * ((angle + 0.0) - rotation)) + c
                    } else if shape_id == 6 {
                        let phase = c * t / 4.0;
                        pow(
                            pow((cos(phase) / a).abs(), e) + pow((sin(phase) / b).abs(), f),
                            -1.0 / d,
                        )
                    } else {
                        (a * b)
                            / pow(
                                pow((a * sin(t)).abs(), c) + pow((b * cos(t)).abs(), c),
                                1.0 / c,
                            )
                    } * scale;
                    let numerator = if pnorm_shape == 2.0 {
                        radius * radius
                    } else {
                        let cx = radius * cos(angle);
                        let cy = radius * sin(angle);
                        pow(
                            pow(cx.abs(), pnorm_shape) + pow(cy.abs(), pnorm_shape),
                            2.0 / pnorm_shape,
                        )
                    };
                    let ratio = numerator / (ax * ax + ay * ay);
                    x += amount * (ratio * ax);
                    y += amount * (ratio * ay);
                    self.hidden = false;
                }
                VariationKind::Scry | VariationKind::Scry2 { .. } => {
                    let (radius, squared) = if let VariationKind::Scry2 {
                        sides,
                        star,
                        circle,
                    } = variation.kind
                    {
                        let radius = scry2_radius(ax, ay, sides, star, circle);
                        let squared = if sides > 2 {
                            radius * radius
                        } else {
                            radius.abs() * radius
                        };
                        (radius, squared)
                    } else {
                        let squared = ax * ax + ay * ay;
                        (crate::fast_sqrt::sqrt(squared), squared)
                    };
                    let denominator = radius * (squared + 1.0 / amount);
                    if denominator == 0.0 {
                        continue;
                    }
                    let r = 1.0 / denominator;
                    x += ax * r;
                    y += ay * r;
                }
                VariationKind::Line { delta, phi } => {
                    use crate::fast_sin::{cos, sin};
                    let azimuth = delta * std::f64::consts::PI;
                    let elevation = phi * std::f64::consts::PI;
                    let ux = cos(azimuth) * cos(elevation);
                    let uy = sin(azimuth) * cos(elevation);
                    let uz = sin(elevation);
                    let norm = crate::fast_sqrt::sqrt(ux * ux + uy * uy + uz * uz);
                    let draw = rng.next() * amount;
                    x += (ux / norm) * draw;
                    y += (uy / norm) * draw;
                    z += (uz / norm) * draw;
                }
                VariationKind::Linear3D => {
                    x += amount * ax;
                    y += amount * ay;
                    z += amount * az;
                }
                VariationKind::Linear => {
                    x += amount * ax;
                    y += amount * ay;
                }
                VariationKind::Crackle {
                    cellsize,
                    power,
                    distort,
                    scale,
                    z: crackle_z,
                } => {
                    let cache = slot_get(&variation_state.crackle, var_index)
                        .expect("initialized crackle cache");
                    if let Some([dx, dy]) = cache.evaluate(
                        cellsize, power, distort, scale, crackle_z, ax, ay, amount, rng,
                    ) {
                        x += dx;
                        y += dy;
                    }
                }
                VariationKind::BWRands(bw) => {
                    let [dx, dy] = bwrands_step(&bw, ax, ay, amount, rng);
                    x += dx;
                    y += dy;
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::JuliaScope {
                    power,
                    abs_power,
                    c_power,
                } => {
                    let rnd = ((rng.next() * f64::from(abs_power)) as i32).min(abs_power - 1);
                    let atan = crate::fast_atan::atan2(ay, ax);
                    let a = if (rnd & 1) == 0 {
                        (2.0 * std::f64::consts::PI * f64::from(rnd) + atan) / f64::from(power)
                    } else {
                        (2.0 * std::f64::consts::PI * f64::from(rnd) - atan) / f64::from(power)
                    };
                    let r = amount * crate::formula::fast_math_pow(ax * ax + ay * ay, c_power);
                    x += r * crate::fast_sin::cos(a);
                    y += r * crate::fast_sin::sin(a);
                }
                VariationKind::Voron {
                    k,
                    step,
                    num,
                    xseed,
                    yseed,
                } => {
                    let [dx, dy] = voron_step(k, step, num, xseed, yseed, ax, ay, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::DcCube {
                    colors: [c1, c2, c3, c4, c5, c6],
                    scale: [sx, sy, sz],
                } => {
                    let p = 2.0 * rng.next() - 1.0;
                    let q = 2.0 * rng.next() - 1.0;
                    let i = (((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1)) % 3;
                    let j =
                        ((((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1)) & 1) == 1;
                    let (cx, cy, cz) = match i {
                        0 => {
                            color = if j { c1 } else { c2 };
                            (amount * if j { -1.0 } else { 1.0 }, amount * p, amount * q)
                        }
                        1 => {
                            color = if j { c3 } else { c4 };
                            (amount * p, amount * if j { -1.0 } else { 1.0 }, amount * q)
                        }
                        2 => {
                            color = if j { c5 } else { c6 };
                            (amount * p, amount * q, amount * if j { -1.0 } else { 1.0 })
                        }
                        _ => (0.0, 0.0, 0.0),
                    };
                    x += cx * sx;
                    y += cy * sy;
                    z += cz * sz;
                }
                VariationKind::Split { xsize, ysize } => {
                    if crate::fast_sin::cos(ax * xsize * std::f64::consts::PI) >= 0.0 {
                        y += amount * ay;
                    } else {
                        y -= amount * ay;
                    }
                    if crate::fast_sin::cos(ay * ysize * std::f64::consts::PI) >= 0.0 {
                        x += amount * ax;
                    } else {
                        x -= amount * ax;
                    }
                }
                VariationKind::Hypertile3D1 { pa, r, c2, s2z } => {
                    let rint = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                    let a = f64::from(rint) * pa;
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    let cx = r * cosa;
                    let cy = r * sina;
                    let s2x = 1.0 + cx * cx - cy * cy;
                    let s2y = 1.0 + cy * cy - cx * cx;
                    let r2 = ax * ax + ay * ay + az * az;
                    let x2cx = 2.0 * cx * ax;
                    let y2cy = 2.0 * cy * ay;
                    let d = amount / (c2 * r2 + x2cx - y2cy + 1.0);
                    x += d * (ax * s2x - cx * (y2cy - r2 - 1.0));
                    y += d * (ay * s2y + cy * (-x2cx - r2 - 1.0));
                    z += d * (az * s2z);
                }
                VariationKind::Bubble2 {
                    x: bx,
                    y: by,
                    z: bz,
                } => {
                    let t_den = (ax * ax + ay * ay + az * az) / 4.0 + 1.0;
                    let r = amount / t_den;
                    x += ax * r * bx;
                    y += ay * r * by;
                    if az >= 0.0 {
                        z += amount * (az + bz);
                    } else {
                        z += amount * (az - bz);
                    }
                    z += az * r * bz;
                }
                VariationKind::CurlSp {
                    power,
                    power_inv,
                    c1,
                    c2,
                    c2_x2,
                    sx,
                    sy,
                    dc_adjust,
                } => {
                    let powq4c = |val: f64, exp: f64| {
                        if exp == 1.0 {
                            val
                        } else {
                            let sgn = if val > 0.0 {
                                1.0
                            } else if val < 0.0 {
                                -1.0
                            } else {
                                0.0
                            };
                            crate::formula::fast_math_pow(val.abs(), exp) * sgn
                        }
                    };
                    let spread = |a: f64, b: f64| {
                        crate::fast_sqrt::sqrt(a * a + b * b) * if a > 0.0 { 1.0 } else { -1.0 }
                    };
                    let cx = powq4c(ax, power);
                    let cy = powq4c(ay, power);
                    let cz = powq4c(az, power);
                    let d = cx * cx - cy * cy;
                    let re = spread(c1 * cx + c2 * d, sx) + 1.0;
                    let im = spread(c1 * cy + c2_x2 * cx * cy, sy);
                    let c_val = powq4c(re * re + im * im, power_inv);
                    let r = amount / c_val;
                    x += (cx * re + cy * im) * r;
                    y += (cy * re - cx * im) * r;
                    z += (cz * amount) / c_val;
                    let col = color + dc_adjust * c_val;
                    color = col.clamp(0.0, 1.0);
                }
                VariationKind::ZScaleWf { ztranslate } => {
                    z = amount * z + ztranslate;
                }
                VariationKind::DcCarpet3D(d) => {
                    let x0: i32 = if rng.next() < 0.5 { -1 } else { 1 };
                    let y0: i32 = if rng.next() > 0.5 { -1 } else { 1 };
                    let px = ax + f64::from(x0) * d.stretch_x;
                    let py = ay + f64::from(y0) * d.stretch_y;
                    let xor = f64::from(x0 ^ y0);
                    let hh = -d.h + (d.color_b - xor) * d.h;
                    let [a, b, c, dd, tx, ty] = t.affine;
                    x += amount * (a * px + c * py + tx) * d.scale_x;
                    y += amount * (b * px + dd * py + ty) * d.scale_y;
                    color = (color * d.color_a * (d.color_c + hh)
                        + xor * (d.color_d - hh) * d.color_e)
                        .abs()
                        % d.color_f;
                    if preserve_z {
                        z += amount * az;
                    }
                    let dz = color * d.scale_z + d.offset_z;
                    if d.reset_z > 0.0 {
                        z = dz;
                    } else {
                        z += dz;
                        if d.sides > 0.0 {
                            z += dz * rng.next();
                        } else {
                            z += dz;
                        }
                    }
                }
                VariationKind::Mobiq(m) => {
                    let [t1, x1, y1, z1] = m.a;
                    let [t3, x3, y3, z3] = m.b;
                    let [t4, x4, y4, z4] = m.c;
                    let [t5, x5, y5, z5] = m.d;
                    let (t2, x2, y2) = (ax, ay, az);
                    let nt = t1 * t2 - x1 * x2 - y1 * y2 + t3;
                    let nx = t1 * x2 + x1 * t2 - z1 * y2 + x3;
                    let ny = t1 * y2 + y1 * t2 + z1 * x2 + y3;
                    let nz = z1 * t2 + x1 * y2 - y1 * x2 + z3;
                    let dt = t4 * t2 - x4 * x2 - y4 * y2 + t5;
                    let dx = t4 * x2 + x4 * t2 - z4 * y2 + x5;
                    let dy = t4 * y2 + y4 * t2 + z4 * x2 + y5;
                    let dz = z4 * t2 + x4 * y2 - y4 * x2 + z5;
                    let ni = amount / (dt * dt + dx * dx + dy * dy + dz * dz);
                    x += (nt * dt + nx * dx + ny * dy + nz * dz) * ni;
                    y += (nx * dt - nt * dx - ny * dz + nz * dy) * ni;
                    z += (ny * dt - nt * dy - nz * dx + nx * dz) * ni;
                }
                VariationKind::Mobius3DWithInverse(m) => {
                    let mat = if rng.next() < 0.5 {
                        m.mobius
                    } else {
                        let neg1 = [-1.0, 0.0, 0.0, 0.0];
                        [
                            m.mobius[3],
                            crate::scene::quat_mul(m.mobius[1], neg1),
                            crate::scene::quat_mul(m.mobius[2], neg1),
                            m.mobius[0],
                        ]
                    };
                    let zin = [ax, ay, az, 0.0];
                    let num = crate::scene::quat_add(crate::scene::quat_mul(zin, mat[0]), mat[1]);
                    let den = crate::scene::quat_add(crate::scene::quat_mul(zin, mat[2]), mat[3]);
                    let zout = crate::scene::quat_div1(num, den);
                    x += amount * zout[0];
                    y += amount * zout[1];
                    z += amount * zout[2];
                }
                VariationKind::MobiusN(m) => {
                    let [dx, dy] = mobius_n_step(&m, ax, ay, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Square3D => {
                    x += amount * (rng.next() - 0.5);
                    y += amount * (rng.next() - 0.5);
                    z += amount * (rng.next() - 0.5);
                }
                VariationKind::TruchetAE(tae) => {
                    let st = slot_get_mut(&mut variation_state.truchet_ae, var_index)
                        .expect("initialized truchet_ae state");
                    let (u1, v1, col) = truchet_ae_step(&tae, st, rng);
                    x += u1;
                    y += v1;
                    color = col;
                }
                VariationKind::ECollide { num, a } => {
                    let m_1_pi = 1.0 / std::f64::consts::PI;
                    let num_f = f64::from(num);
                    let ecn_pi = num_f * m_1_pi;
                    let pi_ecn = std::f64::consts::PI / num_f;
                    let eca_ecn = (std::f64::consts::PI * a) / num_f;
                    let sqrt_safe = |v: f64| {
                        if v <= 0.0 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(v)
                        }
                    };
                    let tmp = ay * ay + ax * ax + 1.0;
                    let tmp2 = 2.0 * ax;
                    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
                    if xmax < 1.0 {
                        xmax = 1.0;
                    }
                    let t = (ax / xmax).clamp(-1.0, 1.0);
                    let mut nu = crate::fast_ejulia::acos(t);
                    let alt = (nu * ecn_pi) as i32;
                    nu = if alt % 2 == 0 {
                        f64::from(alt) * pi_ecn + (nu + eca_ecn) % pi_ecn
                    } else {
                        f64::from(alt) * pi_ecn + (nu - eca_ecn) % pi_ecn
                    };
                    if ay <= 0.0 {
                        nu = -nu;
                    }
                    x += amount * xmax * crate::fast_sin::cos(nu);
                    y += amount
                        * crate::fast_sqrt::sqrt(xmax - 1.0)
                        * crate::fast_sqrt::sqrt(xmax + 1.0)
                        * crate::fast_sin::sin(nu);
                }
                VariationKind::Wedge {
                    angle,
                    hole,
                    count,
                    swirl,
                } => {
                    let m_1_pi = 1.0 / std::f64::consts::PI;
                    let r_in = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let mut a = crate::fast_atan::atan2(ay, ax) + swirl * r_in;
                    let count_f = f64::from(count);
                    let c = ((count_f * a + std::f64::consts::PI) * m_1_pi * 0.5).floor();
                    let comp_fac = 1.0 - angle * count_f * m_1_pi * 0.5;
                    a = a * comp_fac + c * angle;
                    let r = amount * (r_in + hole);
                    x += r * crate::fast_sin::cos(a);
                    y += r * crate::fast_sin::sin(a);
                }
                VariationKind::Epispiral {
                    n,
                    thickness,
                    holes,
                } => {
                    let theta = crate::fast_atan::atan2(ay, ax);
                    let d = crate::fast_sin::cos(n * theta);
                    if d != 0.0 {
                        let mut t = -holes;
                        if thickness.abs() > 1.0e-8 {
                            t += (rng.next() * thickness) * (1.0 / d);
                        } else {
                            t += 1.0 / d;
                        }
                        x += amount * t * crate::fast_sin::cos(theta);
                        y += amount * t * crate::fast_sin::sin(theta);
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::ZCone => {
                    z += amount * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                }
                VariationKind::ZScale => {
                    z += amount * az;
                }
                VariationKind::BTransform {
                    rotate,
                    power,
                    r#move,
                    split,
                } => {
                    let p = f64::from(power);
                    let mut tau = 0.5
                        * (crate::java_log::log((ax + 1.0) * (ax + 1.0) + ay * ay)
                            - crate::java_log::log((ax - 1.0) * (ax - 1.0) + ay * ay))
                        / p
                        + r#move;
                    let mut sigma = std::f64::consts::PI
                        - crate::fast_atan::atan2(ay, ax + 1.0)
                        - crate::fast_atan::atan2(ay, 1.0 - ax)
                        + rotate;
                    sigma = sigma / p + std::f64::consts::TAU / p * (rng.next() * p).floor();
                    if ax >= 0.0 {
                        tau += split;
                    } else {
                        tau -= split;
                    }
                    let sinht = crate::fast_ejulia::sinh(tau);
                    let cosht = crate::fast_ejulia::cosh(tau);
                    let sins = crate::fast_sin::sin(sigma);
                    let coss = crate::fast_sin::cos(sigma);
                    let temp = cosht - coss;
                    x += amount * sinht / temp;
                    y += amount * sins / temp;
                }
                VariationKind::Loonie => {
                    let r2 = ax * ax + ay * ay;
                    let w2 = amount * amount;
                    if r2 < w2 && r2 != 0.0 {
                        let r = amount * crate::fast_sqrt::sqrt(w2 / r2 - 1.0);
                        x += r * ax;
                        y += r * ay;
                    } else {
                        x += amount * ax;
                        y += amount * ay;
                    }
                }
                VariationKind::Eyefish => {
                    let r = 2.0 * amount / (crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0);
                    x += r * ax;
                    y += r * ay;
                }
                VariationKind::Rays => {
                    let ang = amount * rng.next() * std::f64::consts::PI;
                    let r = amount / (ax * ax + ay * ay + 1.0e-300);
                    let tanr = amount * crate::fast_tan::tan(ang) * r;
                    x += tanr * crate::fast_sin::cos(ax);
                    y += tanr * crate::fast_sin::sin(ay);
                }
                VariationKind::BSwirl { r#in, out } => {
                    let tau = 0.5
                        * (crate::java_log::log((ax + 1.0) * (ax + 1.0) + ay * ay)
                            - crate::java_log::log((ax - 1.0) * (ax - 1.0) + ay * ay));
                    let mut sigma = std::f64::consts::PI
                        - crate::fast_atan::atan2(ay, ax + 1.0)
                        - crate::fast_atan::atan2(ay, 1.0 - ax);
                    sigma = sigma + tau * out + r#in / tau;
                    let sinht = crate::fast_ejulia::sinh(tau);
                    let cosht = crate::fast_ejulia::cosh(tau);
                    let sins = crate::fast_sin::sin(sigma);
                    let coss = crate::fast_sin::cos(sigma);
                    let temp = cosht - coss;
                    if temp != 0.0 {
                        x += amount * sinht / temp;
                        y += amount * sins / temp;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::SphericalN { power, dist } => {
                    let r = crate::formula::fast_math_pow(
                        crate::fast_sqrt::sqrt(ax * ax + ay * ay),
                        dist,
                    );
                    let n = (power * rng.next()).floor() as i32;
                    let alpha = crate::fast_atan::atan2(ay, ax)
                        + f64::from(n) * std::f64::consts::TAU / power.floor();
                    let sina = crate::fast_sin::sin(alpha);
                    let cosa = crate::fast_sin::cos(alpha);
                    if r > 1.0e-300 {
                        x += amount * cosa / r;
                        y += amount * sina / r;
                    }
                }
                VariationKind::Whorl { inside, outside } => {
                    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let atan_yx = crate::fast_atan::atan2(ay, ax);
                    let a = if r < amount {
                        atan_yx + inside / (amount - r)
                    } else {
                        atan_yx + outside / (amount - r)
                    };
                    let sa = crate::fast_sin::sin(a);
                    let ca = crate::fast_sin::cos(a);
                    x += amount * r * ca;
                    y += amount * r * sa;
                }
                VariationKind::Shredlin {
                    xdistance,
                    xwidth,
                    ydistance,
                    ywidth,
                } => {
                    let xpos = if ax < 0.0 { 1.0 } else { 0.0 };
                    let ypos = if ay < 0.0 { 1.0 } else { 0.0 };
                    let xrng = ax / xdistance;
                    let yrng = ay / ydistance;
                    let xi = f64::from(xrng as i32);
                    let yi = f64::from(yrng as i32);
                    x = amount
                        * xdistance
                        * ((xrng - xi) * xwidth + xi + (0.5 - xpos) * (1.0 - xwidth));
                    y = amount
                        * ydistance
                        * ((yrng - yi) * ywidth + yi + (0.5 - ypos) * (1.0 - ywidth));
                }
                VariationKind::EMotion { r#move, rotate } => {
                    let tmp = ay * ay + ax * ax + 1.0;
                    let tmp2 = 2.0 * ax;
                    let sqrt_safe = |v: f64| {
                        if v <= 0.0 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(v)
                        }
                    };
                    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
                    if xmax < 1.0 {
                        xmax = 1.0;
                    }
                    let mut mu =
                        crate::java_log::log(crate::fast_sqrt::sqrt(xmax * xmax - 1.0) + xmax);
                    let t = (ax / xmax).clamp(-1.0, 1.0);
                    let mut nu = crate::fast_ejulia::acos(t);
                    if ay < 0.0 {
                        nu *= -1.0;
                    }
                    if nu < 0.0 {
                        mu += r#move;
                    } else {
                        mu -= r#move;
                    }
                    if mu <= 0.0 {
                        mu *= -1.0;
                        nu *= -1.0;
                    }
                    nu += rotate;
                    let sinhmu = crate::fast_ejulia::sinh(mu);
                    let coshmu = crate::fast_ejulia::cosh(mu);
                    x += amount * coshmu * crate::fast_sin::cos(nu);
                    y += amount * sinhmu * crate::fast_sin::sin(nu);
                }
                VariationKind::Butterfly => {
                    let wx = amount * 1.302_940_031_741_119_7;
                    let y2 = ay * 2.0;
                    let r = wx
                        * crate::fast_sqrt::sqrt((ay * ax).abs() / (1.0e-300 + ax * ax + y2 * y2));
                    x += r * ax;
                    y += r * y2;
                }
                VariationKind::Julia3DZ { power } => {
                    let abs_power = f64::from(power).abs();
                    let c_power = 1.0 / f64::from(power) * 0.5;
                    let r2d = ax * ax + ay * ay;
                    let r = amount * crate::formula::fast_math_pow(r2d, c_power);
                    let rnd = (rng.next() * abs_power) as i32;
                    let angle = (crate::fast_atan::atan2(ay, ax)
                        + std::f64::consts::TAU * f64::from(rnd))
                        / f64::from(power);
                    let sina = crate::fast_sin::sin(angle);
                    let cosa = crate::fast_sin::cos(angle);
                    x += r * cosa;
                    y += r * sina;
                    z += r * az / (crate::fast_sqrt::sqrt(r2d) * abs_power);
                }
                VariationKind::JuliaN2 {
                    power,
                    abs_n,
                    c_n,
                    a,
                    b,
                    c: jc,
                    d,
                    e,
                    f,
                } => {
                    if power != 0 {
                        let lx = a * ax + b * ay + e;
                        let ly = jc * ax + d * ay + f;
                        let r_int = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                        let angle = (crate::fast_atan::atan2(ly, lx)
                            + std::f64::consts::TAU * f64::from(r_int % abs_n))
                            / f64::from(power);
                        let r = amount * crate::formula::fast_math_pow(lx * lx + ly * ly, c_n);
                        let sina = crate::fast_sin::sin(angle);
                        let cosa = crate::fast_sin::cos(angle);
                        x += r * cosa;
                        y += r * sina;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::CPow {
                    r: cr,
                    i: ci,
                    power,
                } => {
                    let a = crate::fast_atan::atan2(ay, ax);
                    let lnr = 0.5 * crate::java_log::log(ax * ax + ay * ay);
                    let va = std::f64::consts::TAU / power;
                    let vc = cr / power;
                    let vd = ci / power;
                    let ang = vc * a + vd * lnr + va * (power * rng.next()).floor();
                    let m = amount * crate::fast_pow::exp(vc * lnr - vd * a);
                    let sa = crate::fast_sin::sin(ang);
                    let ca = crate::fast_sin::cos(ang);
                    x += m * ca;
                    y += m * sa;
                }
                VariationKind::Log => {
                    x += amount * 0.5 * crate::java_log::log(ax * ax + ay * ay);
                    y += amount * crate::fast_atan::atan2(ay, ax);
                }
                VariationKind::Polar2 => {
                    let p2v = amount / std::f64::consts::PI;
                    x += p2v * crate::fast_atan::atan2(ax, ay);
                    y += p2v / 2.0 * crate::java_log::log(ax * ax + ay * ay);
                }
                VariationKind::Flux { spread } => {
                    let xpw = ax + amount;
                    let xmw = ax - amount;
                    let avgr = amount
                        * (2.0 + spread)
                        * crate::fast_sqrt::sqrt(
                            crate::fast_sqrt::sqrt(ay * ay + xpw * xpw)
                                / crate::fast_sqrt::sqrt(ay * ay + xmw * xmw),
                        );
                    let avga =
                        (crate::fast_atan::atan2(ay, xmw) - crate::fast_atan::atan2(ay, xpw)) * 0.5;
                    x += avgr * crate::fast_sin::cos(avga);
                    y += avgr * crate::fast_sin::sin(avga);
                }
                VariationKind::Affine3D(ref affine) => {
                    let [u, v, w] = affine3d([ax, ay, az], affine, amount);
                    x += u;
                    y += v;
                    z += w;
                }
                VariationKind::Splits {
                    x: split_x,
                    y: split_y,
                    lshear,
                    rshear,
                    ushear,
                    dshear,
                } => {
                    if ax >= 0.0 {
                        x += amount * (ax + split_x);
                        y += amount * rshear;
                    } else {
                        x += amount * (ax - split_x);
                        y -= amount * lshear;
                    }
                    if ay >= 0.0 {
                        y += amount * (ay + split_y);
                        x += amount * ushear;
                    } else {
                        y += amount * (ay - split_y);
                        x -= amount * dshear;
                    }
                }
                VariationKind::GaussianBlur => {
                    let angle = rng.next() * 2.0 * std::f64::consts::PI;
                    let radius = amount * (rng.next() + rng.next() + rng.next() + rng.next() - 2.0);
                    x += radius * crate::fast_sin::cos(angle);
                    y += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::RadialBlur { angle } => {
                    let state = slot_get_mut(&mut variation_state.radial_blur, var_index)
                        .expect("initialized radial blur state");
                    let [a, b, c, d] = state.draws;
                    let gaussian = a + b + c + d - 2.0;
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    let phase = angle * std::f64::consts::PI * 0.5;
                    let spin = amount * crate::fast_sin::sin(phase);
                    let zoom = amount * crate::fast_sin::cos(phase);
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let alpha = crate::fast_atan::atan2(ay, ax) + spin * gaussian;
                    let rz = zoom * gaussian - 1.0;
                    x += radius * crate::fast_sin::cos(alpha) + rz * ax;
                    y += radius * crate::fast_sin::sin(alpha) + rz * ay;
                }
                VariationKind::Curl { c1, c2 } => {
                    let re = 1.0 + c1 * ax + c2 * (ax * ax - ay * ay);
                    let im = c1 * ay + c2 * 2.0 * ax * ay;
                    let r = amount / (re * re + im * im);
                    x += (ax * re + ay * im) * r;
                    y += (ay * re - ax * im) * r;
                }
                VariationKind::NBlur {
                    edges,
                    ratio_stripes,
                    hole,
                    circle,
                    equal,
                    exact_calc,
                    ..
                } => {
                    let geometry = slot_get(&variation_state.nblur, var_index)
                        .expect("initialized nBlur geometry");
                    amount /= geometry.width;
                    let [nx, ny] = match geometry.sample(
                        rng,
                        edges,
                        ratio_stripes,
                        hole,
                        circle,
                        equal,
                        exact_calc,
                        cancelled,
                    ) {
                        Ok(pt) => pt,
                        Err(err) => {
                            variation_state.abort_error = Some(err);
                            return;
                        }
                    };
                    x += amount * nx;
                    y += amount * ny;
                }
                VariationKind::Cylinder => {
                    x += amount * crate::fast_sin::sin(ax);
                    y += amount * ay;
                }
                VariationKind::Spherical => {
                    let r = amount / (ax * ax + ay * ay + 1.0e-300);
                    x += ax * r;
                    y += ay * r;
                }
                VariationKind::Spherical3D => {
                    let r = amount / (ax * ax + ay * ay + az * az + 1.0e-300);
                    x += ax * r;
                    y += ay * r;
                    z += az * r;
                }
                VariationKind::Waves => {
                    x += amount * (ax + d * crate::fast_sin::sin(ay / (tx * tx + 1.0e-300)));
                    y += amount * (ay + e * crate::fast_sin::sin(ax / (ty * ty + 1.0e-300)));
                }
                VariationKind::BWraps7 {
                    cell,
                    space,
                    gain,
                    twist,
                } => {
                    let [u, v] = bwraps7([ax, ay], cell, space, gain, twist);
                    x += amount * u;
                    y += amount * v;
                }
                VariationKind::Modulus { limits: [lx, ly] } => {
                    let wrap = |v: f64, limit: f64| {
                        if v > limit {
                            -limit + (v + limit) % (2.0 * limit)
                        } else if v < -limit {
                            limit - (limit - v) % (2.0 * limit)
                        } else {
                            v
                        }
                    };
                    x += amount * wrap(ax, lx);
                    y += amount * wrap(ay, ly);
                }
                VariationKind::LazySusan {
                    space,
                    twist,
                    spin,
                    center: [cx, cy],
                } => {
                    let u = ax - cx;
                    let v = ay + cy;
                    let radius = crate::fast_sqrt::sqrt(u * u + v * v);
                    if radius < amount {
                        let angle =
                            crate::fast_atan::atan2(v, u) + spin + twist * (amount - radius);
                        let scaled = amount * radius;
                        x += scaled * crate::fast_sin::cos(angle) + cx;
                        y += scaled * crate::fast_sin::sin(angle) - cy;
                    } else {
                        let scaled = amount * (1.0 + space / radius);
                        x += scaled * u + cx;
                        y += scaled * v - cy;
                    }
                }
                VariationKind::Bubble => {
                    let radius = (ax * ax + ay * ay) / 4.0 + 1.0;
                    let scale = amount / radius;
                    x += scale * ax;
                    y += scale * ay;
                    z += amount * (2.0 / radius - 1.0);
                }
                VariationKind::Spiral => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let scale = amount / radius;
                    x += (ay / radius + crate::fast_sin::sin(radius)) * scale;
                    y += (ax / radius - crate::fast_sin::cos(radius)) * scale;
                }
                VariationKind::Pdj {
                    a: pa,
                    b: pb,
                    c: pc,
                    d: pd,
                } => {
                    x += amount * (crate::fast_sin::sin(pa * ay) - crate::fast_sin::cos(pb * ax));
                    y += amount * (crate::fast_sin::sin(pc * ax) - crate::fast_sin::cos(pd * ay));
                }
                VariationKind::Disc => {
                    let radius_pi =
                        std::f64::consts::PI * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    // JWildfire getPrecalcAtan takes the affine X coordinate first.
                    let scale = amount * crate::fast_atan::atan2(ax, ay) / std::f64::consts::PI;
                    x += crate::fast_sin::sin(radius_pi) * scale;
                    y += crate::fast_sin::cos(radius_pi) * scale;
                }
                VariationKind::Curl3D { cx, cy, cz } => {
                    let r2 = ax * ax + ay * ay + az * az;
                    let c2 = cx * cx + cy * cy + cz * cz;
                    let r = amount
                        / (r2 * c2 + (2.0 * cx) * ax - (2.0 * cy) * ay + (2.0 * cz) * az + 1.0);
                    x += r * (ax + cx * r2);
                    y += r * (ay - cy * r2);
                    z += r * (az + cz * r2);
                }
                VariationKind::Blob3D { low, high, waves } => {
                    use crate::fast_sin::{cos, sin};
                    let angle = crate::fast_atan::atan2(ax, ay);
                    let wave_sin = sin(waves * angle);
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay)
                        * (low + (high - low) * (0.5 + 0.5 * wave_sin));
                    x += amount * (sin(angle) * radius);
                    y += amount * (cos(angle) * radius);
                    z += amount * (wave_sin * radius);
                }
                VariationKind::Fan2 { x: fan_x, y: fan_y } => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let angle = if ax.abs() > 1.0e-300 || ay.abs() > 1.0e-300 {
                        crate::fast_atan::atan2(ax, ay)
                    } else {
                        0.0
                    };
                    let dx = std::f64::consts::PI * (fan_x * fan_x) + 1.0e-300;
                    let half = dx * 0.5;
                    let shifted = angle + fan_y;
                    // Java narrows the quotient to a 32-bit integer before multiplying.
                    let t = shifted - f64::from((shifted / dx) as i32) * dx;
                    let a = if t > half { angle - half } else { angle + half };
                    x += amount * radius * crate::fast_sin::sin(a);
                    y += amount * radius * crate::fast_sin::cos(a);
                }
                VariationKind::Eclipse { mut shift } => {
                    if let Some((field, value)) = affine_weight {
                        if field.eclipse_shift.abs() > 1e-8 {
                            shift = (shift * (1.0 + value * field.eclipse_shift)).clamp(-2.0, 2.0);
                        }
                    }
                    if ay.abs() <= amount {
                        let radius = crate::fast_sqrt::sqrt(amount * amount - ay * ay);
                        if ax.abs() <= radius {
                            let shifted = ax + shift * amount;
                            if shifted.abs() >= radius {
                                x -= amount * ax;
                            } else {
                                x += amount * shifted;
                            }
                        } else {
                            x += amount * ax;
                        }
                    } else {
                        x += amount * ax;
                    }
                    y += amount * ay;
                }
                VariationKind::Foci => {
                    // FociFunc uses MathLib.exp/sin/cos, i.e. the pinned fast
                    // math backend. An early return skips this variation only.
                    let expx = crate::fast_ejulia::exp(ax) * 0.5;
                    let expnx = 0.25 / expx;
                    if expx <= 1.0e-300 || expnx <= 1.0e-300 {
                        continue;
                    }
                    let siny = crate::fast_sin::sin(ay);
                    let cosy = crate::fast_sin::cos(ay);
                    let denom = expx + expnx - cosy;
                    if denom != 0.0 {
                        let scale = amount / denom;
                        x += (expx - expnx) * scale;
                        y += siny * scale;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::CSin { stretch } => {
                    // CSinFunc calls Complex.Sin, which uses java.lang.Math
                    // rather than the fast math backend.
                    let re = ax * stretch;
                    let im = ay * stretch;
                    let e = im.exp();
                    let er = 1.0 / e;
                    let sinh = 0.5 * (e - er);
                    let cosh = sinh + er;
                    let out_re = re.sin() * cosh;
                    let out_im = re.cos() * sinh;
                    x += amount * out_re;
                    y += amount * out_im;
                }
                VariationKind::Elliptic { mirror } => {
                    let safe_sqrt = |v| {
                        if v < 1.0e-300 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(v)
                        }
                    };
                    let tmp = ay * ay + ax * ax + 1.0;
                    let x2 = 2.0 * ax;
                    let xmax =
                        0.5 * (crate::fast_sqrt::sqrt(tmp + x2) + crate::fast_sqrt::sqrt(tmp - x2));
                    let a = ax / xmax;
                    let b = safe_sqrt(1.0 - a * a);
                    let positive = if mirror { rng.next() < 0.5 } else { ay > 0.0 };
                    let sign = if positive { 1.0 } else { -1.0 };
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    x += scale * crate::fast_atan::atan2(a, b);
                    // The pinned FastMathLibImpl delegates log to java.lang.Math.log.
                    y += sign * scale * crate::java_log::log(xmax + safe_sqrt(xmax - 1.0));
                }
                VariationKind::JuliaN { power, dist } => {
                    let limit = power.abs();
                    let branch = ((rng.next() * f64::from(limit)) as i32).min(limit - 1);
                    let power = f64::from(power);
                    let angle = (crate::fast_atan::atan2(ay, ax)
                        + std::f64::consts::TAU * f64::from(branch))
                        / power;
                    let radius =
                        amount * crate::fast_pow::pow(ax * ax + ay * ay, dist / power * 0.5);
                    x += radius * crate::fast_sin::cos(angle);
                    y += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::Julia3D { power } => {
                    let power = f64::from(power);
                    let abs_power = power.abs();
                    let depth = az / abs_power;
                    let xy2 = ax * ax + ay * ay;
                    let radius = amount
                        * crate::fast_pow::pow(xy2 + depth * depth, (1.0 / power - 1.0) * 0.5);
                    let xy = radius * crate::fast_sqrt::sqrt(xy2);
                    let branch = (rng.next() * abs_power) as i32;
                    let angle = (crate::fast_atan::atan2(ay, ax)
                        + std::f64::consts::TAU * f64::from(branch))
                        / power;
                    x += xy * crate::fast_sin::cos(angle);
                    y += xy * crate::fast_sin::sin(angle);
                    z += radius * depth;
                }
                VariationKind::Blur => {
                    let angle = rng.next() * std::f64::consts::TAU;
                    let radius = amount * rng.next();
                    x += radius * crate::fast_sin::cos(angle);
                    y += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::Blur3D => {
                    let state = slot_get_mut(&mut variation_state.blur3d, var_index)
                        .expect("initialized blur3D state");
                    let azimuth = rng.next() * 2.0 * std::f64::consts::PI;
                    let [a, b, c, d] = state.draws;
                    let radius = amount * (a + b + c + d - 2.0);
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    let polar = rng.next() * std::f64::consts::PI;
                    let xy = radius * crate::fast_sin::sin(polar);
                    x += xy * crate::fast_sin::cos(azimuth);
                    y += xy * crate::fast_sin::sin(azimuth);
                    z += radius * crate::fast_sin::cos(polar);
                }
                VariationKind::Popcorn => {
                    let shift = |v: f64| {
                        let t = crate::fast_tan::tan(3.0 * v);
                        crate::fast_sin::sin(if t.is_nan() { 0.0 } else { t })
                    };
                    x += amount * (ax + tx * shift(ay));
                    y += amount * (ay + ty * shift(ax));
                }
                VariationKind::Diamond => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    x += amount * (ax / radius) * crate::fast_sin::cos(radius);
                    y += amount * (ay / radius) * crate::fast_sin::sin(radius);
                }
                VariationKind::MobiusDragon {
                    divisor: [re, im],
                    spread,
                    offset: [dx, dy],
                    log_spread,
                    line_enable,
                    line_weight,
                    mag_color,
                    mag_color_scale,
                    iterations,
                } => {
                    let branch = rng.next();
                    let [mut u, mut v] = [ax, ay + 1.0];
                    let mag2 = re * re + im * im;
                    let inv = if mag2 < 1e-100 { 1.0 } else { 1.0 / mag2 };
                    for _ in 0..iterations {
                        let vy = ay + 1.0;
                        u = (vy * im + ax * re) * inv;
                        v = (vy * re - ax * im) * inv;
                        let scale = amount / (u * u + v * v + az * az);
                        u *= scale;
                        v = -v * scale;
                        z = -az * scale;
                        u *= amount;
                        v *= amount;
                        ax = u;
                        ay = v + 1.0;
                        if line_enable && branch < line_weight {
                            u = rng.next() * -spread[0];
                            v = 0.0;
                            z = 0.0;
                        }
                    }
                    let signed = spread.map(|s| if rng.next() < 0.5 { s } else { -s });
                    let log_base = log_spread.ln();
                    let [sx, sy, sz] = signed
                        .map(|s| s * ((rng.next().ln() / log_base + 0.5).floor() as i64) as f64);
                    if branch < 0.5 {
                        x = amount * dx + (u + sx);
                        y = amount * (dy + (v + sy)) + 1.0;
                        z = amount * (z + sz);
                    } else {
                        x = amount * (-u + sx);
                        y = amount * (-2.0 - (v + sy)) + 1.0;
                        z = amount * (-z + sz);
                    }
                    if mag_color {
                        let mag = crate::fast_sqrt::sqrt(x * x + y * y + az * az)
                            * (mag_color_scale / 6.0);
                        color += crate::dragon_tanh::tanh(mag);
                    }
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::W {
                    angle,
                    hypergon: [hypergon, hn, hr],
                    star: [star, sn, ss],
                    lituus: [lituus, la],
                    supershape: [sup, m, n1, n2, n3],
                } => {
                    use crate::fast_atan::atan2;
                    use crate::fast_sin::{cos, sin};
                    use crate::fast_sqrt::sqrt;
                    use crate::fast_tan::tan;
                    use std::f64::consts::{PI, TAU};
                    let a = atan2(ay, ax);
                    let radius = sqrt(ax * ax + ay * ay);
                    let mut turned = a + angle;
                    if turned < -PI {
                        turned += TAU;
                    }
                    if turned > PI {
                        turned -= TAU;
                    }
                    let boundary = |theta: f64| {
                        let mut total = 0.0;
                        if hypergon != 0.0 {
                            let t = tan(theta.abs() % (TAU / hn) - PI / hn);
                            let test = t * t + 1.0;
                            let d = sqrt(1.0 + hr * hr);
                            total += if test >= d * d {
                                hypergon
                            } else {
                                hypergon * (d - sqrt(d * d - test)) / sqrt(test)
                            };
                        }
                        if star != 0.0 {
                            let t = tan((theta.abs() % (TAU / sn) - PI / sn).abs());
                            let slope = tan(ss);
                            let sum = t + slope;
                            total += star * sqrt(slope * slope * (1.0 + t * t) / (sum * sum));
                        }
                        if lituus != 0.0 {
                            total += lituus * pow_signed(theta / PI + 1.0, -la);
                        }
                        if sup != 0.0 {
                            let t = theta * (m / 4.0);
                            total += sup
                                * pow_signed(
                                    pow_signed(cos(t).abs(), n2) + pow_signed(sin(t).abs(), n3),
                                    -1.0 / (n1 + 1.0e-300),
                                );
                        }
                        total
                    };
                    let limit = boundary(a);
                    if radius <= limit {
                        let shifted = amount * boundary(turned) * radius / limit;
                        x += shifted * cos(turned);
                        y += shifted * sin(turned);
                    } else {
                        x += amount * ax;
                        y += amount * ay;
                    }
                }
                VariationKind::Hole2 {
                    a,
                    b,
                    c,
                    d,
                    inside,
                    shape,
                } => {
                    use crate::fast_sin::{cos, sin};
                    use crate::fast_sqrt::sqrt;
                    use std::f64::consts::{FRAC_PI_2, PI};
                    let r2 = ax * ax + ay * ay;
                    let theta = crate::fast_atan::atan2(ay, ax) * d;
                    let delta = pow_signed(theta / PI + 1.0, a) * c;
                    let radius = match shape {
                        0 => sqrt(r2) + delta,
                        1 => sqrt(r2 + delta),
                        2 => sqrt(r2 + sin(b * theta) + delta),
                        3 => sqrt(r2 + sin(theta) + delta),
                        4 => sqrt(r2 + theta * theta - delta + 1.0),
                        5 => sqrt(r2 + crate::fast_tan::tan(theta).abs() + delta),
                        6 => sqrt(r2 * (1.0 + sin(b * theta)) + delta),
                        7 => sqrt(r2 + sin(0.5 * b * theta).abs() + delta),
                        8 => sqrt(r2 + sin(PI * sin(b * theta)) + delta),
                        9 => sqrt(
                            r2 + (sin(b * theta) + sin(2.0 * b * theta + FRAC_PI_2)) / 2.0 + delta,
                        ),
                        _ => unreachable!("bounded hole2 shape"),
                    };
                    let radial = if inside {
                        amount / radius
                    } else {
                        amount * radius
                    };
                    x += radial * cos(theta);
                    y += radial * sin(theta);
                }
                VariationKind::PlusRecip { re, im } => {
                    let aa = crate::fast_sqrt::sqrt(re * re + im * im + 1.0e-20);
                    let kr = ax * ax - ay * ay - re;
                    let ki = 2.0 * ax * ay - im;
                    let radius = complex_radius(kr, ki);
                    let sign = if ki < 0.0 { -1.0 } else { 1.0 };
                    let [mut kr, mut ki] = [
                        (0.5 * (radius + kr)).sqrt() + ax,
                        sign * (0.5 * (radius - kr)).sqrt() + ay,
                    ];
                    let r2 = kr * kr - ki * ki;
                    let i2 = 2.0 * kr * ki;
                    if crate::fast_sqrt::sqrt(r2 * r2 + i2 * i2 + 1.0e-20) < aa {
                        let scale = -1.0 / aa;
                        let [ar, ai] = [re * scale, im * scale];
                        ki = -ki;
                        if ai == 0.0 {
                            kr *= ar;
                            ki *= ar;
                        } else {
                            [kr, ki] = [kr * ar - ki * ai, kr * ai + ki * ar];
                        }
                    }
                    if kr < 0.0 {
                        kr = -kr;
                        ki = -ki;
                    }
                    x += kr * amount;
                    y += ki * amount;
                }
                VariationKind::Square => {
                    x += amount * (rng.next() - 0.5);
                    y += amount * (rng.next() - 0.5);
                }
                VariationKind::WaveBlur {
                    count,
                    phase,
                    amplitude_z,
                    damping_z,
                    direct_color,
                    color_scale,
                    color_offset,
                } => {
                    use crate::fast_ejulia::acos;
                    use crate::fast_sin::{cos, sin};
                    use std::f64::consts::{PI, TAU};
                    let angle = rng.next() * TAU;
                    let sample = 1.0 - 2.0 * rng.next();
                    let signed = if rng.next() < 0.5 { sample } else { -sample };
                    let band = ((rng.next() * f64::from(count)) as i32).min(count - 1) + 1;
                    let radius = (acos(signed) - f64::from(band) * PI + phase)
                        * (amount / (f64::from(count) * PI));
                    x += radius * cos(angle);
                    y += radius * sin(angle);
                    if direct_color {
                        color = (acos(sample) * color_scale + color_offset).clamp(0.0, 1.0);
                    }
                    if amplitude_z != 0.0 {
                        let mut height = (cos(sample) - 0.5) * amplitude_z;
                        if damping_z > 1e-300 {
                            height *= crate::fast_ejulia::exp(radius * damping_z);
                        }
                        z += amount * height;
                    }
                }
                VariationKind::ZeroDcPerlin => color = crate::direct_perlin::color(ax, ay),
                VariationKind::DcCarpet { origin } => {
                    let x0: i32 = if rng.next() < 0.5 { -1 } else { 1 };
                    let y0: i32 = if rng.next() > 0.5 { -1 } else { 1 };
                    let xor = f64::from(x0 ^ y0);
                    let h0 = 0.1 * origin;
                    let h = -h0 + (1.0 - xor) * h0;
                    let u = ax + f64::from(x0);
                    let v = ay + f64::from(y0);
                    let [a, b, c, d, tx, ty] = t.affine;
                    x += amount * (a * u + c * v + tx);
                    y += amount * (b * u + d * v + ty);
                    color = (color * 0.5 * (1.0 + h) + xor * (1.0 - h) * 0.5).abs() % 1.0;
                }
                VariationKind::DcCylinder2 {
                    offset,
                    angle,
                    scale: _,
                    x: px,
                    y: py,
                    blur,
                } => {
                    let state = slot_get_mut(&mut variation_state.dc_cylinder2, var_index)
                        .expect("initialized dc_cylinder2 state");
                    let a = rng.next() * std::f64::consts::TAU;
                    let sr = crate::fast_sin::sin(a);
                    let cr = crate::fast_sin::cos(a);
                    let [r0, r1, r2, r3] = state.draws;
                    let rr = blur * (r0 + r1 + r2 + r3 - 2.0);
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    x += amount * crate::fast_sin::sin(ax + rr * sr) * px;
                    y += rr * ay * py;
                    z += amount * crate::fast_sin::cos(ax + rr * cr);
                    let dot =
                        crate::fast_sin::cos(angle) * x + crate::fast_sin::sin(angle) * y + offset;
                    color = (0.5 * (state.ldcs * dot + 1.0)).abs() % 1.0;
                }
                VariationKind::Waves2Radial {
                    scales: [sx, sy],
                    frequencies: [fx, fy],
                    inner,
                    outer,
                } => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let factor = if radius < inner {
                        0.0
                    } else if radius < outer {
                        (radius - inner) / (outer - inner)
                    } else {
                        1.0
                    };
                    x += amount * (ax + factor * crate::fast_sin::sin(ay * fx) * sx);
                    y += amount * (ay + factor * crate::fast_sin::sin(ax * fy) * sy);
                }
                VariationKind::Waves22(waves) => {
                    let [dx, dy] = waves22([ax, ay], waves, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Waves3([sx, sy, fx, fy, sfx, sfy]) => {
                    use crate::fast_sin::sin;
                    let sx = 0.5 * sx * (1.0 + sin(ay * sfx));
                    let sy = 0.5 * sy * (1.0 + sin(ax * sfy));
                    x += amount * (ax + sin(ay * fx) * sx);
                    y += amount * (ay + sin(ax * fy) * sy);
                }
                VariationKind::Waves2 { sx, sy, fx, fy } => {
                    x += amount * (ax + sx * crate::fast_sin::sin(ay * fx));
                    y += amount * (ay + sy * crate::fast_sin::sin(ax * fy));
                }
                VariationKind::Mobius {
                    coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                } => {
                    let ur = ar * ax - ai * ay + br;
                    let ui = ar * ay + ai * ax + bi;
                    let vr = cr * ax - ci * ay + dr;
                    let vi = cr * ay + ci * ax + di;
                    let denominator = vr * vr + vi * vi;
                    if denominator == 0.0 {
                        continue;
                    }
                    let scale = amount / denominator;
                    x += scale * (ur * vr + ui * vi);
                    y += scale * (ui * vr - ur * vi);
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::Xerf => {
                    let radius_sq = ax * ax + ay * ay + az * az;
                    let radius_sq = if radius_sq <= 1.0e-300 {
                        1.0e-300
                    } else {
                        radius_sq
                    };
                    x += xerf_component(ax, radius_sq) * amount;
                    y += xerf_component(ay, radius_sq) * amount;
                    z += xerf_component(az, radius_sq) * amount;
                }
                VariationKind::Glynnia => {
                    use crate::fast_sqrt::sqrt;
                    let r = sqrt(ax * ax + ay * ay);
                    let d = r + ax;
                    let dx = if rng.next() > 0.5 {
                        let root = sqrt(d);
                        if root == 0.0 {
                            continue;
                        }
                        let scale = amount * sqrt(2.0) / 2.0;
                        y -= scale / root * ay;
                        scale * root
                    } else {
                        let norm = sqrt(r * (ay * ay + d * d));
                        if norm == 0.0 {
                            continue;
                        }
                        let scale = amount / norm;
                        y += scale * ay;
                        scale * d
                    };
                    if r >= 1.0 {
                        x += dx;
                    } else {
                        x -= dx;
                    }
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::Bipolar { shift } => {
                    use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, PI};
                    let r2 = ax * ax + ay * ay;
                    let t = r2 + 1.0;
                    let twice_x = 2.0 * ax;
                    let mut angle =
                        0.5 * crate::fast_atan::atan2(2.0 * ay, r2 - 1.0) + (-FRAC_PI_2 * shift);
                    if angle > FRAC_PI_2 {
                        angle = -FRAC_PI_2 + (angle + FRAC_PI_2) % PI;
                    } else if angle < -FRAC_PI_2 {
                        angle = FRAC_PI_2 - (FRAC_PI_2 - angle) % PI;
                    }
                    let f = t + twice_x;
                    let g = t - twice_x;
                    if g == 0.0 || f / g <= 0.0 {
                        continue;
                    }
                    x += amount * 0.25 * FRAC_2_PI * crate::java_log::log(f / g);
                    y += amount * FRAC_2_PI * angle;
                }
                VariationKind::EJulia { power } => {
                    let power_f = f64::from(power);
                    let r2 = ay * ay + ax * ax;
                    let (r2, u) = if power < 0 {
                        (1.0 / r2, ax * (1.0 / r2))
                    } else {
                        (r2, ax)
                    };
                    let sqrt = |a| {
                        if a <= 0.0 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(a)
                        }
                    };
                    let xmax = (sqrt(r2 + 1.0 + 2.0 * u) + sqrt(r2 + 1.0 - 2.0 * u)) * 0.5;
                    let xmax = if xmax < 1.0 { 1.0 } else { xmax };
                    let mu = crate::java_log::log(crate::fast_sqrt::sqrt(xmax * xmax - 1.0) + xmax)
                        / power_f;
                    let mut nu = crate::fast_ejulia::acos((u / xmax).clamp(-1.0, 1.0));
                    if ay < 0.0 {
                        nu *= -1.0;
                    }
                    let nu = nu / power_f
                        + std::f64::consts::TAU / power_f * (rng.next() * power_f).floor();
                    x += amount * crate::fast_ejulia::cosh(mu) * crate::fast_sin::cos(nu);
                    y += amount * crate::fast_ejulia::sinh(mu) * crate::fast_sin::sin(nu);
                }
                VariationKind::Acosh => {
                    let re = ax * ax - ay * ay - 1.0;
                    let im = 2.0 * ax * ay;
                    let radius = complex_radius(re, im);
                    let sign = if im < 0.0 { -1.0 } else { 1.0 };
                    let im = ay + sign * (0.5 * (radius - re)).sqrt();
                    let re = ax + (0.5 * (radius + re)).sqrt();
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    let u = (0.5 * crate::java_log::log(re * re + im * im + 1e-20)) * scale;
                    let v = (0.0 + java_complex_arg(im, re)) * scale;
                    if rng.next() < 0.5 {
                        y += v;
                        x += u;
                    } else {
                        y += -v;
                        x += -u;
                    }
                }
                VariationKind::Acoth => {
                    let inv = complex_mag_inv(ax, ay);
                    let [re, im] = complex_atanh(ax * inv, -ay * inv);
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    x += im * scale;
                    y += re * scale;
                }
                VariationKind::SqrtAtanh => {
                    let rad = complex_radius(ax, ay);
                    let sign = if ay < 0.0 { -1.0 } else { 1.0 };
                    let [re, im] =
                        complex_atanh((0.5 * (rad + ax)).sqrt(), sign * (0.5 * (rad - ax)).sqrt());
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    let (dx, dy) = (re * scale, im * scale);
                    if rng.next() < 0.5 {
                        x += dx;
                        y += dy;
                    } else {
                        x += -dx;
                        y += -dy;
                    }
                }
                VariationKind::Separation {
                    x: sx,
                    xinside,
                    y: sy,
                    yinside,
                } => {
                    let rx = crate::fast_sqrt::sqrt(ax * ax + sx * sx);
                    let ry = crate::fast_sqrt::sqrt(ay * ay + sy * sy);
                    if ax > 0.0 {
                        x += amount * (rx - ax * xinside);
                    } else {
                        x -= amount * (rx + ax * xinside);
                    }
                    if ay > 0.0 {
                        y += amount * (ry - ay * yinside);
                    } else {
                        y -= amount * (ry + ay * yinside);
                    }
                }
                VariationKind::Cross => {
                    let s = ax * ax - ay * ay;
                    let r = amount * crate::fast_sqrt::sqrt(1.0 / (s * s + 1.0e-300));
                    x += ax * r;
                    y += ay * r;
                }
                VariationKind::Horseshoe => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let sin_a = ax / radius;
                    let cos_a = ay / radius;
                    x += amount * (sin_a * ax - cos_a * ay);
                    y += amount * (cos_a * ax + sin_a * ay);
                }
                VariationKind::Heart => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let angle = radius * crate::fast_atan::atan2(ax, ay);
                    let scale = radius * amount;
                    x += scale * crate::fast_sin::sin(angle);
                    y -= scale * crate::fast_sin::cos(angle);
                }
                VariationKind::Swirl => {
                    let r2 = ax * ax + ay * ay;
                    let sin = crate::fast_sin::sin(r2);
                    let cos = crate::fast_sin::cos(r2);
                    x += amount * (sin * ax - cos * ay);
                    y += amount * (cos * ax + sin * ay);
                }
                VariationKind::Rectangles {
                    x: cell_x,
                    y: cell_y,
                } => {
                    let reflect = |v: f64, cell: f64| {
                        if cell.abs() < 1.0e-8 {
                            v
                        } else {
                            (2.0 * (v / cell).floor() + 1.0) * cell - v
                        }
                    };
                    x += amount * reflect(ax, cell_x);
                    y += amount * reflect(ay, cell_y);
                }
                VariationKind::Hemisphere => {
                    let r = amount / crate::fast_sqrt::sqrt(ax * ax + ay * ay + 1.0);
                    x += ax * r;
                    y += ay * r;
                    z += r;
                }
                VariationKind::Extrude { root_face } => {
                    let mut draw = || {
                        let r1 =
                            ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
                        let r2 =
                            ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
                        ((r1 ^ (r2 << 15)) & 0x0fff_ffff) as f64 / 0x0fff_ffff_u32 as f64
                    };
                    if draw() < root_face {
                        z = if amount < 0.0 { 0.0 } else { amount };
                    } else {
                        z = amount * draw();
                    }
                }
                VariationKind::FlowerDb {
                    petals,
                    petal_split,
                    petal_spread,
                    stem_thickness,
                    stem_length,
                    petal_fold_strength,
                    petal_fold_radius,
                } => {
                    let t = crate::fast_atan::atan2(ay, ax);
                    let r = amount
                        * crate::fast_sqrt::sqrt(ax * ax + ay * ay)
                        * ((petal_spread + crate::fast_sin::sin(petals * t))
                            * crate::fast_sin::cos(petal_split * petals * t))
                        .abs();
                    x += crate::fast_sin::sin(t) * r;
                    y += crate::fast_sin::cos(t) * r;
                    z -= stem_thickness * ((2.0 / r) - 1.0);
                    let rnew = crate::fast_sqrt::sqrt(x * x + y * y);
                    if rnew > petal_fold_radius {
                        z += (rnew - petal_fold_radius) * petal_fold_strength;
                    }
                    if stem_length != 0.0 && z <= -stem_length {
                        z = -stem_length;
                    }
                }
                VariationKind::GlynnSim2 {
                    radius,
                    thickness,
                    contrast,
                    phi10,
                    gamma,
                    delta,
                    abs_pow,
                } => {
                    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let alpha = radius / r;
                    if r < radius {
                        let rc = radius + thickness - gamma * rng.next();
                        let phi = phi10 + delta * rng.next();
                        let sin_phi = crate::fast_sin::sin(phi);
                        let cos_phi = crate::fast_sin::cos(phi);
                        x += amount * (rc * cos_phi);
                        y += amount * (rc * sin_phi);
                    } else if rng.next() > contrast * pow_signed(alpha, abs_pow) {
                        x += amount * ax;
                        y += amount * ay;
                    } else {
                        x += amount * alpha * alpha * ax;
                        y += amount * alpha * alpha * ay;
                    }
                }
                VariationKind::LazyJess {
                    n,
                    spin,
                    space,
                    vertex,
                    sin_vertex,
                    pie_slice,
                    half_slice,
                    corner_rotation,
                } => {
                    let mut lx = ax;
                    let mut ly = ay;
                    let mut modulus = crate::fast_sqrt::sqrt(lx * lx + ly * ly);
                    if n == 2 {
                        if lx.abs() < amount {
                            let theta = crate::fast_atan::atan2(ly, lx) + spin;
                            let sina = crate::fast_sin::sin(theta);
                            let cosa = crate::fast_sin::cos(theta);
                            lx = amount * modulus * cosa;
                            ly = amount * modulus * sina;
                            if lx.abs() < amount {
                                x += lx;
                                y += ly;
                            } else {
                                let theta =
                                    crate::fast_atan::atan2(ly, lx) - spin + corner_rotation;
                                let sina = crate::fast_sin::sin(theta);
                                let cosa = crate::fast_sin::cos(theta);
                                x += amount * modulus * cosa;
                                y -= amount * modulus * sina;
                            }
                        } else {
                            modulus = 1.0 + space / modulus;
                            x += amount * modulus * lx;
                            y += amount * modulus * ly;
                        }
                    } else {
                        let theta = crate::fast_atan::atan2(ly, lx) + std::f64::consts::TAU;
                        let theta_diff = (theta + half_slice) % pie_slice;
                        let r = amount * std::f64::consts::SQRT_2 * sin_vertex
                            / crate::fast_sin::sin(std::f64::consts::PI - theta_diff - vertex);
                        if modulus < r {
                            let theta =
                                crate::fast_atan::atan2(ly, lx) + spin + std::f64::consts::TAU;
                            let sina = crate::fast_sin::sin(theta);
                            let cosa = crate::fast_sin::cos(theta);
                            lx = amount * modulus * cosa;
                            ly = amount * modulus * sina;
                            let theta_diff = (theta + half_slice) % pie_slice;
                            let r = amount * std::f64::consts::SQRT_2 * sin_vertex
                                / crate::fast_sin::sin(std::f64::consts::PI - theta_diff - vertex);
                            modulus = crate::fast_sqrt::sqrt(lx * lx + ly * ly);
                            if modulus < r {
                                x += lx;
                                y += ly;
                            } else {
                                let theta = crate::fast_atan::atan2(ly, lx) - spin
                                    + corner_rotation
                                    + std::f64::consts::TAU;
                                let sina = crate::fast_sin::sin(theta);
                                let cosa = crate::fast_sin::cos(theta);
                                x += amount * modulus * cosa;
                                y -= amount * modulus * sina;
                            }
                        } else {
                            modulus = 1.0 + space / modulus;
                            x += amount * modulus * lx;
                            y += amount * modulus * ly;
                        }
                    }
                }
                VariationKind::EscapeFract(ef) => {
                    self.hidden = false;
                    let mut x0 = 0.0;
                    let mut y0 = 0.0;
                    let mut iter_count = 0i32;
                    let mut clipped_out = false;
                    let iterate = |start_x: f64, start_y: f64| -> i32 {
                        let mut xs = 0.0;
                        let mut ys = 0.0;
                        let mut cx = start_x;
                        let mut cy = start_y;
                        let mut curr_iter = 0i32;
                        loop {
                            let below = curr_iter < ef.max_iter;
                            curr_iter = curr_iter.wrapping_add(1);
                            if !below || xs + ys >= 4.0 {
                                break;
                            }
                            let x1 = cx;
                            let y1 = cy;
                            xs = x1 * x1;
                            ys = y1 * y1;
                            match ef.kind {
                                crate::scene::EscapeFractKind::Julia {
                                    power,
                                    xseed,
                                    yseed,
                                } => match power {
                                    2 => {
                                        cy = 2.0 * x1 * y1 + yseed;
                                        cx = xs - ys + xseed;
                                    }
                                    3 => {
                                        let x2 = xs * x1 - 3.0 * x1 * ys + xseed;
                                        cy = 3.0 * xs * y1 - ys * y1 + yseed;
                                        cx = x2;
                                    }
                                    4 => {
                                        let x2 = xs * xs + ys * ys - 6.0 * xs * ys + xseed;
                                        cy = 4.0 * x1 * y1 * (xs - ys) + yseed;
                                        cx = x2;
                                    }
                                    _ => {
                                        let mut x2 =
                                            x1 * (xs * xs - 10.0 * xs * ys + 5.0 * ys * ys);
                                        let mut y2 =
                                            y1 * (ys * ys - 10.0 * xs * ys + 5.0 * xs * xs);
                                        for _ in 5..power {
                                            let xa = x1 * x2 - y1 * y2;
                                            let ya = x1 * y2 + x2 * y1;
                                            x2 = xa;
                                            y2 = ya;
                                        }
                                        cx = x2 + xseed;
                                        cy = y2 + yseed;
                                    }
                                },
                                crate::scene::EscapeFractKind::Dragon { xseed, yseed } => {
                                    let x2 = (x1 - xs + ys) * xseed - (y1 - 2.0 * x1 * y1) * yseed;
                                    cy = (x1 - xs + ys) * yseed + (y1 - 2.0 * x1 * y1) * xseed;
                                    cx = x2;
                                }
                                crate::scene::EscapeFractKind::Pearls { xseed, yseed } => {
                                    let denom = xs + ys;
                                    let x2 = xseed * x1
                                        - yseed * y1
                                        - ((xseed * x1 + yseed * y1) / denom);
                                    cy = xseed * y1
                                        + yseed * x1
                                        + ((xseed * y1 - yseed * x1) / denom);
                                    cx = x2;
                                }
                            }
                        }
                        curr_iter
                    };
                    for i in 0..ef.max_clip_iter {
                        if ef.color_only > 0 {
                            x0 = ax;
                            y0 = ay;
                        } else {
                            x0 = (ef.xmax - ef.xmin) * rng.next() + ef.xmin;
                            y0 = (ef.ymax - ef.ymin) * rng.next() + ef.ymin;
                        }
                        iter_count = iterate(x0, y0);
                        if (ef.clip_iter_max < 0
                            && iter_count >= ef.max_iter.wrapping_add(ef.clip_iter_max))
                            || (ef.clip_iter_min > 0 && iter_count <= ef.clip_iter_min)
                        {
                            if i == ef.max_clip_iter - 1 {
                                self.hidden = true;
                                clipped_out = true;
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    if !clipped_out {
                        if ef.color_only <= 0 {
                            x += ef.scale * amount * (x0 + ef.offsetx);
                            y += ef.scale * amount * (y0 + ef.offsety);
                        }
                        let max_iter_f = f64::from(ef.max_iter);
                        let z_from_iter = |ic: i32| {
                            let ratio = f64::from(ic) / max_iter_f;
                            let scaled = if ef.z_logscale == 1 {
                                crate::java_log::log10(1.0 + ratio)
                            } else {
                                ratio
                            };
                            ef.scale * amount * (ef.scalez / 10.0 * scaled + ef.offsetz)
                        };
                        let base = z_from_iter(iter_count);
                        let dz = if ef.z_fill > 1.0e-8 && rng.next() < ef.z_fill {
                            let prev_z = z_from_iter(iter_count.wrapping_sub(1));
                            (prev_z - base) * rng.next() + base
                        } else {
                            base
                        };
                        z += dz;
                        if ef.direct_color != 0 {
                            color += f64::from(iter_count) / max_iter_f;
                            if color > 1.0 {
                                color -= 1.0;
                            }
                            color = color.clamp(0.0, 1.0);
                        }
                    }
                }
                VariationKind::Hypertile3D2 {
                    pa,
                    cx,
                    c2,
                    c2x,
                    s2x,
                    s2y,
                    s2z,
                } => {
                    let r2 = ax * ax + ay * ay + az * az;
                    let x2cx = c2x * ax;
                    let lx = ax * s2x - cx * (-r2 - 1.0);
                    let ly = ay * s2y;
                    let vr = amount / (c2 * r2 + x2cx + 1.0);
                    let rint = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                    let a = f64::from(rint) * pa;
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    x += vr * (lx * cosa + ly * sina);
                    y += vr * (ly * cosa - lx * sina);
                    z += vr * (az * s2z);
                }
                VariationKind::Poincare3D {
                    cx,
                    cy,
                    cz,
                    c2,
                    c2x,
                    c2y,
                    c2z,
                    s2x,
                    s2y,
                    s2z,
                } => {
                    let r2 = ax * ax + ay * ay + az * az;
                    let x2cx = c2x * ax;
                    let y2cy = c2y * ay;
                    let z2cz = c2z * az;
                    let d = amount / (c2 * r2 - x2cx - y2cy - z2cz + 1.0);
                    x += d * (ax * s2x + cx * (y2cy + z2cz - r2 - 1.0));
                    y += d * (ay * s2y + cy * (x2cx + z2cz - r2 - 1.0));
                    z += d * (az * s2z + cz * (y2cy + x2cx - r2 - 1.0));
                }
                VariationKind::Ovoid3D {
                    x: ox,
                    y: oy,
                    z: oz,
                } => {
                    let t = ax * ax + ay * ay + az * az + 1.0e-300;
                    let r = amount / t;
                    x += ax * r * ox;
                    y += ay * r * oy;
                    z += az * r * oz;
                }
                VariationKind::Taurus { r, n, inv, sor } => {
                    let sx = crate::fast_sin::sin(ax);
                    let cx = crate::fast_sin::cos(ax);
                    let sy = crate::fast_sin::sin(ay);
                    let cy = crate::fast_sin::cos(ay);
                    let ir = (inv * r) + ((1.0 - inv) * (r * crate::fast_sin::cos(n * ax)));
                    x += amount * (cx * (ir + sy));
                    y += amount * (sx * (ir + sy));
                    z += amount * (sor * cy) + ((1.0 - sor) * ay);
                }
                VariationKind::BubbleT3D {
                    number_of_stripes,
                    ratio_of_stripes,
                    angle_of_hole,
                    exponent_z,
                    symmetry_z,
                    modus_blur,
                    ang_hole_comp,
                    ang_strip1,
                    ang_strip2,
                    inv_hole,
                    s,
                    c,
                } => {
                    use std::f64::consts::{FRAC_PI_2, PI, TAU};
                    let mut bx = ax;
                    let mut by = ay;
                    let mut bz;
                    let rad = (bx * bx + by * by) / 4.0 + 1.0;

                    let mut ang_xy = crate::fast_atan::atan2(bx, by);
                    if ang_xy < 0.0 {
                        ang_xy += TAU;
                    }
                    if number_of_stripes != 0 && ang_strip2 > 0.0 {
                        while ang_xy > ang_strip2 {
                            ang_xy -= ang_strip2;
                        }
                        if ang_xy > ang_strip1 {
                            if modus_blur == 0 {
                                bx = 0.0;
                                by = 0.0;
                            } else if ratio_of_stripes == 1.0 {
                                let x_tmp = c * bx - s * by;
                                let y_tmp = s * bx + c * by;
                                bx = x_tmp;
                                by = y_tmp;
                            } else {
                                let ang_rot = (ang_xy - ang_strip1) / (ang_strip2 - ang_strip1);
                                let ang_rot = ang_xy - ang_rot * ang_strip1;
                                let s_rot = crate::fast_sin::sin(ang_rot);
                                let c_rot = crate::fast_sin::cos(ang_rot);
                                let x_tmp = c_rot * bx - s_rot * by;
                                let y_tmp = s_rot * bx + c_rot * by;
                                bx = x_tmp;
                                by = y_tmp;
                            }
                        }
                    }

                    bx /= rad;
                    by /= rad;
                    let mut ang_z;
                    if bx != 0.0 || by != 0.0 {
                        bz = 2.0 / pow_signed(rad, exponent_z) - 1.0;
                        if exponent_z <= 2.0 {
                            ang_z =
                                PI - crate::fast_ejulia::acos(bz / (bx * bx + by * by + bz * bz));
                        } else {
                            let r2 = bx * bx + by * by;
                            ang_z = PI - crate::fast_atan::atan2(r2 * r2, bz);
                        }
                    } else {
                        bz = 0.0;
                        ang_z = 0.0;
                    }

                    if symmetry_z == 0 {
                        if !inv_hole {
                            if ang_z > angle_of_hole {
                                if modus_blur == 0 || exponent_z != 1.0 {
                                    bx = 0.0;
                                    by = 0.0;
                                    bz = 0.0;
                                } else {
                                    let ang_tmp =
                                        (PI - ang_z) / ang_hole_comp * angle_of_hole - FRAC_PI_2;
                                    ang_z -= FRAC_PI_2;
                                    let fac =
                                        crate::fast_sin::cos(ang_tmp) / crate::fast_sin::cos(ang_z);
                                    bx *= fac;
                                    by *= fac;
                                    bz *=
                                        crate::fast_sin::sin(ang_tmp) / crate::fast_sin::sin(ang_z);
                                }
                            }
                        } else if ang_z < angle_of_hole {
                            if modus_blur == 0 || exponent_z != 1.0 {
                                bx = 0.0;
                                by = 0.0;
                                bz = 0.0;
                            } else {
                                let ang_tmp =
                                    PI - ang_z / ang_hole_comp * angle_of_hole - FRAC_PI_2;
                                ang_z -= FRAC_PI_2;
                                let fac =
                                    crate::fast_sin::cos(ang_tmp) / crate::fast_sin::cos(ang_z);
                                bx *= fac;
                                by *= fac;
                                bz *= crate::fast_sin::sin(ang_tmp) / crate::fast_sin::sin(ang_z);
                            }
                        }
                    } else if ang_z > angle_of_hole || ang_z < (PI - angle_of_hole) {
                        if modus_blur == 0 || exponent_z != 1.0 {
                            bx = 0.0;
                            by = 0.0;
                            bz = 0.0;
                        } else {
                            let ang_tmp = if ang_z > angle_of_hole {
                                (PI - ang_z) / ang_hole_comp * (PI - 2.0 * ang_hole_comp)
                                    + ang_hole_comp
                                    - FRAC_PI_2
                            } else {
                                FRAC_PI_2
                                    - (ang_z / ang_hole_comp * (PI - 2.0 * ang_hole_comp)
                                        + ang_hole_comp)
                            };
                            ang_z -= FRAC_PI_2;
                            let fac = crate::fast_sin::cos(ang_tmp) / crate::fast_sin::cos(ang_z);
                            bx *= fac;
                            by *= fac;
                            bz *= crate::fast_sin::sin(ang_tmp) / crate::fast_sin::sin(ang_z);
                        }
                    }

                    x += amount * bx;
                    y += amount * by;
                    z += amount * bz;
                }
                VariationKind::BrownianJs {
                    line_thickness,
                    point_thickness,
                    line_threshold,
                    point_threshold,
                    ..
                } => {
                    let canvas = slot_get_mut(&mut variation_state.brownian_js, var_index)
                        .expect("validated brownian_js state");
                    let [x1, y1, x2, y2] = canvas.next_line();
                    let rnd = rng.next();
                    let (ox, oy) = if rnd < line_threshold {
                        let ydiff = y2 - y1;
                        let xdiff = x2 - x1;
                        let m = if xdiff == 0.0 { 10000.0 } else { ydiff / xdiff };
                        let line_length = crate::fast_sqrt::sqrt(xdiff * xdiff + ydiff * ydiff);
                        let d = rng.next() * line_length;
                        let mut xoffset = d / crate::fast_sqrt::sqrt(1.0 + m * m);
                        if x2 < x1 {
                            xoffset = -xoffset;
                        }
                        let mut yoffset = (m * xoffset).abs();
                        if y2 < y1 {
                            yoffset = -yoffset;
                        }
                        if line_thickness != 0.0 {
                            xoffset += (rng.next() - 0.5) * line_thickness;
                            yoffset += (rng.next() - 0.5) * line_thickness;
                        }
                        (x1 + xoffset, y1 + yoffset)
                    } else if rnd <= point_threshold {
                        let (xoffset, yoffset) = if point_thickness != 0.0 {
                            let roffset = rng.next() * point_thickness;
                            let rangle = rng.next() * std::f64::consts::TAU;
                            (
                                roffset * crate::fast_sin::cos(rangle),
                                roffset * crate::fast_sin::sin(rangle),
                            )
                        } else {
                            (0.0, 0.0)
                        };
                        (x1 + xoffset, y1 + yoffset)
                    } else {
                        (0.0, 0.0)
                    };
                    x += amount * ox;
                    y += amount * oy;
                }
                VariationKind::ObjMeshWf { scale, offset }
                | VariationKind::ObjMeshPrimitiveWf { scale, offset, .. } => {
                    let mesh = slot_get(&variation_state.obj_meshes, var_index)
                        .expect("validated obj_mesh state");
                    if let Some([mx, my, mz]) = mesh.sample(rng, scale, offset) {
                        x += amount * mx;
                        y += amount * my;
                        z += amount * mz;
                    }
                }
                VariationKind::ParPlot2dWf {
                    x_formula,
                    y_formula,
                    z_formula,
                    umin,
                    du,
                    vmin,
                    dv,
                    params,
                    direct_color,
                    color_mode,
                    solid,
                } => {
                    let (rand_u, rand_v) = if solid == 0 {
                        (ax, ay)
                    } else {
                        (rng.next(), rng.next())
                    };
                    let u = umin + rand_u * du;
                    let v = vmin + rand_v * dv;
                    let px = t.plot_formulas[x_formula].eval(u, v, &params);
                    let py = t.plot_formulas[y_formula].eval(u, v, &params);
                    let pz = t.plot_formulas[z_formula].eval(u, v, &params);
                    if direct_color > 0 {
                        match color_mode {
                            2 => color = (v - vmin) / dv,
                            1 => color = (u - umin) / du,
                            0 => {}
                            _ => color = ((v - vmin) / dv * (u - umin)) / du,
                        }
                        color = color.clamp(0.0, 1.0);
                    }
                    x += amount * px;
                    y += amount * py;
                    z += amount * pz;
                }
                VariationKind::PolarPlot3dWf {
                    formula,
                    tmin,
                    dt,
                    umin,
                    du,
                    rmin,
                    dr,
                    cylindrical,
                    params,
                    direct_color,
                    color_mode,
                } => {
                    if let Some(formula_idx) = formula {
                        let rand_t = rng.next();
                        let rand_u = rng.next();
                        let t_val = tmin + rand_t * dt;
                        let u_val = umin + rand_u * du;
                        let r_val = t.plot_formulas[formula_idx].eval(t_val, u_val, &params);
                        let (px, py, pz) = if cylindrical == 0 {
                            let su = crate::fast_sin::sin(u_val);
                            (
                                r_val * su * crate::fast_sin::cos(t_val),
                                r_val * su * crate::fast_sin::sin(t_val),
                                r_val * crate::fast_sin::cos(u_val),
                            )
                        } else {
                            (
                                r_val * crate::fast_sin::cos(t_val),
                                r_val * crate::fast_sin::sin(t_val),
                                u_val,
                            )
                        };
                        if direct_color > 0 {
                            match color_mode {
                                1 => color = (t_val - tmin) / dt,
                                2 => color = (u_val - umin) / du,
                                3 => color = (r_val - rmin) / dr,
                                4 => color = ((t_val - tmin) / dt * (u_val - umin)) / du,
                                _ => {}
                            }
                            color = color.clamp(0.0, 1.0);
                        }
                        x += amount * px;
                        y += amount * py;
                        z += amount * pz;
                    }
                }
                VariationKind::YPlot3dWf {
                    formula,
                    xmin,
                    dx,
                    ymin,
                    dy,
                    zmin,
                    dz,
                    params,
                    direct_color,
                    color_mode,
                } => {
                    if let Some(formula_idx) = formula {
                        let rand_u = rng.next();
                        let rand_v = rng.next();
                        let px = xmin + rand_u * dx;
                        let pz = zmin + rand_v * dz;
                        let py = t.plot_formulas[formula_idx].eval(px, pz, &params);
                        if direct_color > 0 {
                            match color_mode {
                                1 => color = (px - xmin) / dx,
                                2 => color = (py - ymin) / dy,
                                0 => {}
                                4 => color = ((px - xmin) / dx * (pz - zmin)) / dz,
                                _ => color = (pz - zmin) / dz,
                            }
                            color = color.clamp(0.0, 1.0);
                        }
                        x += amount * px;
                        y += amount * py;
                        z += amount * pz;
                    }
                }
                VariationKind::Waves2B(w) => {
                    let (dx, dy) = waves2b_delta(w, ax, ay);
                    x += amount * dx;
                    y += amount * dy;
                }
                VariationKind::Waves23D { freq, scale } => {
                    let avgxy = (ax + ay) / 2.0;
                    x += amount * (ax + scale * crate::fast_sin::sin(ay * freq));
                    y += amount * (ay + scale * crate::fast_sin::sin(ax * freq));
                    z += amount * (az + scale * crate::fast_sin::sin(avgxy * freq));
                }
                VariationKind::Waves3Wf(w) => {
                    let tx = if w.use_cos_x {
                        crate::fast_sin::cos(ay * w.freqx)
                    } else {
                        crate::fast_sin::sin(ay * w.freqx)
                    };
                    x += amount * (ax + w.damping_x * w.scalex * tx * tx) * w.damping_x;
                    let ty = if w.use_cos_y {
                        crate::fast_sin::cos(ax * w.freqy)
                    } else {
                        crate::fast_sin::sin(ax * w.freqy)
                    };
                    y += amount * (ay + w.damping_y * w.scaley * ty * ty) * w.damping_y;
                }
                VariationKind::Spherical3DWf {
                    invert,
                    exponent,
                    regular_form,
                } => {
                    let r2 = ax * ax + ay * ay + az * az + 1.0e-300;
                    let r = if regular_form {
                        amount / r2
                    } else {
                        amount / crate::formula::fast_math_pow(r2, exponent / 2.0)
                    };
                    if !invert {
                        x += ax * r;
                        y += ay * r;
                        z += az * r;
                    } else {
                        x -= ax * r;
                        y -= ay * r;
                        z -= az * r;
                    }
                }
                VariationKind::ZTranslate => {
                    z += amount;
                }
                VariationKind::SubFlameWf {
                    plan,
                    scale,
                    cosa,
                    sina,
                    offset,
                    colorscale_z,
                    direct_color,
                } => {
                    let sub = slot_get_mut(&mut variation_state.subflames, var_index)
                        .expect("initialized subflame_wf state");
                    sub.step(
                        &t.subflames[plan],
                        scale,
                        cosa,
                        sina,
                        offset,
                        colorscale_z,
                        rng,
                        cancelled,
                    );
                    if let Some(err) = sub
                        .variations
                        .iter()
                        .chain(&sub.final_variations)
                        .find_map(|st| st.abort_error)
                    {
                        variation_state.abort_error = Some(err);
                        return;
                    }
                    x += sub.q.x;
                    y += sub.q.y;
                    z += sub.q.z;
                    if !sub.q.hidden {
                        self.hidden = false;
                        if direct_color {
                            color = sub.q.color;
                        }
                    } else {
                        self.hidden = true;
                    }
                }
            }
            if preserve_z && variation.kind.has_conditional_z() {
                z += amount * az;
            }
        }
        for (index, v) in t.variations.iter().enumerate() {
            match v.kind {
                VariationKind::Flatten => z = 0.0,
                VariationKind::PrePostCirclize {
                    sides,
                    rotation,
                    reverse,
                } => {
                    [x, y] = Self::circlize([x, y], sides, rotation, v.amount, reverse);
                }
                VariationKind::PrePostMobius {
                    coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                } if v.amount != 0.0 => {
                    let ur = ar * x - ai * y + br;
                    let ui = ar * y + ai * x + bi;
                    let vr = cr * x - ci * y + dr;
                    let vi = cr * y + ci * x + di;
                    let denom = vr * vr + vi * vi;
                    if denom != 0.0 {
                        let scale = v.amount / denom;
                        [x, y] = [scale * (ur * vr + ui * vi), scale * (ui * vr - ur * vi)];
                    }
                }
                VariationKind::PostSmartCrop(sc) => {
                    let (xi, yi, zi) = if sc.static_mode == 2 {
                        (x, y, z)
                    } else {
                        (ax, ay, az)
                    };
                    let ang = crate::fast_atan::atan2(yi, xi);
                    let rad = crate::fast_sqrt::sqrt(xi * xi + yi * yi);
                    if sc.radial {
                        let edge = sc.edge * (rng.next() - 0.5);
                        let mut xang = ang / std::f64::consts::TAU + 1.0 + edge;
                        xang = (xang - f64::from(xang as i32)) * std::f64::consts::TAU;
                        if xi.is_finite()
                            && yi.is_finite()
                            && (!ang.is_finite() || !edge.is_finite() || !xang.is_finite())
                        {
                            variation_state.abort_error =
                                Some("post_smartcrop produced non-finite crop geometry");
                            return;
                        }
                        if (xang > sc.workpower) == sc.mode {
                            if sc.cropmode == 2 {
                                let prev = *slot_get(&variation_state.smart_crop_previous, index)
                                    .expect("initialized post_smartcrop state");
                                if sc.static_mode == 2 || sc.static_mode == -1 {
                                    [x, y, z, color] = prev;
                                } else {
                                    x += prev[0];
                                    y += prev[1];
                                    z += prev[2];
                                    color = prev[3];
                                }
                            } else {
                                let a = if ((rng.next() * 2.0) as i32) > 0 {
                                    sc.workpower
                                        + (rng.next() * sc.scatter + sc.offset + edge)
                                            * std::f64::consts::PI
                                } else {
                                    -(rng.next() * sc.scatter + sc.offset + edge)
                                        * std::f64::consts::PI
                                };
                                let s = crate::fast_sin::sin(a);
                                let c = crate::fast_sin::cos(a);
                                if sc.static_mode == 2 || sc.static_mode == -1 {
                                    x = v.amount * rad * c;
                                    y = v.amount * rad * s;
                                    z = v.amount * zi;
                                } else {
                                    x += v.amount * rad * c;
                                    y += v.amount * rad * s;
                                    z += v.amount * zi;
                                }
                            }
                        }
                    } else {
                        let coeff = if sc.distortion == 0.0 {
                            1.0
                        } else {
                            let mut xang = (ang + std::f64::consts::PI) / sc.alpha;
                            xang -= f64::from(xang as i32);
                            if xang >= 0.5 {
                                xang = 1.0 - xang;
                            }
                            let mut c_val = 1.0 / crate::fast_sin::cos(xang * sc.alpha);
                            if sc.roundstr != 0.0 {
                                let wwidth = (if sc.roundwidth != 1.0 {
                                    crate::fast_pow::exp(
                                        crate::java_log::log(xang * 2.0) * sc.roundwidth,
                                    )
                                } else {
                                    xang * 2.0
                                }) * sc.roundcoeff;
                                c_val = ((1.0 - wwidth) * c_val + wwidth).abs();
                            }
                            if sc.distortion != 1.0 {
                                c_val = crate::fast_pow::exp(
                                    crate::java_log::log(c_val) * sc.distortion,
                                );
                            }
                            c_val
                        };
                        let xr = coeff
                            * if sc.edge != 0.0 {
                                sc.workradius + sc.edge * (rng.next() - 0.5)
                            } else {
                                sc.workradius
                            };
                        if xi.is_finite()
                            && yi.is_finite()
                            && (!ang.is_finite() || !coeff.is_finite() || !xr.is_finite())
                        {
                            variation_state.abort_error =
                                Some("post_smartcrop produced non-finite crop geometry");
                            return;
                        }
                        if (rad > xr) == sc.mode {
                            if sc.cropmode == 2 {
                                let prev = *slot_get(&variation_state.smart_crop_previous, index)
                                    .expect("initialized post_smartcrop state");
                                if sc.static_mode == 2 || sc.static_mode == -1 {
                                    [x, y, z, color] = prev;
                                } else {
                                    x += prev[0];
                                    y += prev[1];
                                    z += prev[2];
                                    color = prev[3];
                                }
                            } else {
                                let rdc = if sc.cropmode > 0 { 1.0 } else { 0.0 } * xr
                                    + coeff * (rng.next() * sc.scatter + sc.offset);
                                let s = crate::fast_sin::sin(ang);
                                let c = crate::fast_sin::cos(ang);
                                if sc.static_mode == 2 || sc.static_mode == -1 {
                                    x = v.amount * rdc * c;
                                    y = v.amount * rdc * s;
                                    z = v.amount * zi;
                                } else {
                                    x += v.amount * rdc * c;
                                    y += v.amount * rdc * s;
                                    z += v.amount * zi;
                                }
                            }
                        } else {
                            let prev =
                                slot_get_mut(&mut variation_state.smart_crop_previous, index)
                                    .expect("initialized post_smartcrop state");
                            prev[0] = v.amount * xi;
                            prev[1] = v.amount * yi;
                            prev[2] = v.amount * zi;
                            if sc.cropmode == 2 {
                                prev[3] = color;
                            }
                            if sc.static_mode > 0 {
                                x = prev[0];
                                y = prev[1];
                                z = prev[2];
                            } else {
                                x += prev[0];
                                y += prev[1];
                                z += prev[2];
                            }
                        }
                    }
                }
                VariationKind::PostInflateZ => {
                    let angle = crate::fast_atan::atan2(y, x);
                    z += v.amount * (crate::fast_sin::sin(angle) - y * 2.0);
                }
                VariationKind::PostRBlur {
                    s2,
                    offset,
                    center_x,
                    center_y,
                } => {
                    let dx = x - center_x;
                    let dy = y - center_y;
                    let mut r = crate::fast_sqrt::sqrt(dx * dx + dy * dy) - offset;
                    if r < 0.0 {
                        r = 0.0;
                    }
                    r *= s2;
                    x = v.amount * (x + (rng.next() - 0.5) * r);
                    y = v.amount * (y + (rng.next() - 0.5) * r);
                }
                VariationKind::PostCurl { c1, c2 } => {
                    let (tx, ty) = (x, y);
                    let c1p = c1 * v.amount;
                    let c2p = c2 * v.amount;
                    let c22p = 2.0 * c2p;
                    let re = 1.0 + c1p * tx + c2p * (tx * tx - ty * ty);
                    let im = c1p * ty + c22p * tx * ty;
                    let r = re * re + im * im + 1.0e-300;
                    x = (tx * re + ty * im) / r;
                    y = (ty * re - tx * im) / r;
                }
                VariationKind::PostLogTile2 {
                    spreadx,
                    spready,
                    spreadz,
                } => {
                    let sx = if rng.next() < 0.5 { spreadx } else { -spreadx };
                    let sy = if rng.next() < 0.5 { spready } else { -spready };
                    let sz = if rng.next() < 0.5 { spreadz } else { -spreadz };
                    let fast_round = |val: f64| ((val + 0.5).floor() as i64) as f64;
                    x = v.amount * (x + sx * fast_round(crate::java_log::log(rng.next())));
                    y = v.amount * (y + sy * fast_round(crate::java_log::log(rng.next())));
                    z = v.amount * (z + sz * fast_round(crate::java_log::log(rng.next())));
                }
                VariationKind::PostCurl3D { cx, cy, cz } => {
                    let tx = x;
                    let ty = y;
                    let tz = z;
                    let r2 = tx * tx + ty * ty + tz * tz;
                    let c2 = cx * cx + cy * cy + cz * cz;
                    let r = v.amount
                        / (r2 * c2 + (2.0 * cx) * tx - (2.0 * cy) * ty + (2.0 * cz) * tz + 1.0);
                    x += r * (tx + cx * r2);
                    y += r * (ty - cy * r2);
                    z += r * (tz + cz * r2);
                }
                VariationKind::PostWaves2B(w) => {
                    let (tx, ty, tz) = (x, y, z);
                    let (dx, dy) = waves2b_delta(w, tx, ty);
                    x += v.amount * dx;
                    y += v.amount * dy;
                    if preserve_z {
                        z += v.amount * tz;
                    }
                }
                VariationKind::PostWaves23D { freq, scale } => {
                    let (tx, ty, tz) = (x, y, z);
                    let avgxy = (tx + ty) / 2.0;
                    x += v.amount * (tx + scale * crate::fast_sin::sin(ty * freq));
                    y += v.amount * (ty + scale * crate::fast_sin::sin(tx * freq));
                    z += v.amount * (tz + scale * crate::fast_sin::sin(avgxy * freq));
                }
                VariationKind::PostWaves2 { sx, sy, fx, fy } => {
                    let (tx, ty, tz) = (x, y, z);
                    x += v.amount * (tx + sx * crate::fast_sin::sin(ty * fx));
                    y += v.amount * (ty + sy * crate::fast_sin::sin(tx * fy));
                    if preserve_z {
                        z += v.amount * tz;
                    }
                }
                VariationKind::PostMobius {
                    coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                } => {
                    let (tx, ty, tz) = (x, y, z);
                    let ur = ar * tx - ai * ty + br;
                    let ui = ar * ty + ai * tx + bi;
                    let vr = cr * tx - ci * ty + dr;
                    let vi = cr * ty + ci * tx + di;
                    let denominator = vr * vr + vi * vi;
                    if denominator != 0.0 {
                        let scale = v.amount / denominator;
                        x += scale * (ur * vr + ui * vi);
                        y += scale * (ui * vr - ur * vi);
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                }
                VariationKind::PostLinear3D => {
                    let (tx, ty, tz) = (x, y, z);
                    x += v.amount * tx;
                    y += v.amount * ty;
                    z += v.amount * tz;
                }
                VariationKind::PostBlob3D { low, high, waves } => {
                    use crate::fast_sin::{cos, sin};
                    let (tx, ty) = (x, y);
                    let angle = crate::fast_atan::atan2(tx, ty);
                    let wave_sin = sin(waves * angle);
                    let radius = crate::fast_sqrt::sqrt(tx * tx + ty * ty)
                        * (low + (high - low) * (0.5 + 0.5 * wave_sin));
                    x += v.amount * (sin(angle) * radius);
                    y += v.amount * (cos(angle) * radius);
                    z += v.amount * (wave_sin * radius);
                }
                VariationKind::PostHypertile3D2 {
                    pa,
                    cx,
                    c2,
                    c2x,
                    s2x,
                    s2y,
                    s2z,
                } => {
                    let (tx, ty, tz) = (x, y, z);
                    let r2 = tx * tx + ty * ty + tz * tz;
                    let x2cx = c2x * tx;
                    let lx = tx * s2x - cx * (-r2 - 1.0);
                    let ly = ty * s2y;
                    let vr = v.amount / (c2 * r2 + x2cx + 1.0);
                    let rint = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                    let a = f64::from(rint) * pa;
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    x += vr * (lx * cosa + ly * sina);
                    y += vr * (ly * cosa - lx * sina);
                    z += vr * (tz * s2z);
                }
                VariationKind::PostSplits {
                    x: split_x,
                    y: split_y,
                    lshear,
                    rshear,
                    ushear,
                    dshear,
                } => {
                    let (tx, ty, tz) = (x, y, z);
                    if tx >= 0.0 {
                        x += v.amount * (tx + split_x);
                        y += v.amount * rshear;
                    } else {
                        x += v.amount * (tx - split_x);
                        y -= v.amount * lshear;
                    }
                    if ty >= 0.0 {
                        y += v.amount * (ty + split_y);
                        x += v.amount * ushear;
                    } else {
                        y += v.amount * (ty - split_y);
                        x -= v.amount * dshear;
                    }
                    if preserve_z {
                        z += v.amount * tz;
                    }
                }
                VariationKind::PostBWRands(bw) => {
                    let (tx, ty, tz) = (x, y, z);
                    let [dx, dy] = bwrands_step(&bw, tx, ty, v.amount, rng);
                    x += dx;
                    y += dy;
                    if preserve_z {
                        z += v.amount * tz;
                    }
                }
                VariationKind::PostVoron {
                    k,
                    step,
                    num,
                    xseed,
                    yseed,
                } => {
                    let (tx, ty, tz) = (x, y, z);
                    let [dx, dy] = voron_step(k, step, num, xseed, yseed, tx, ty, v.amount);
                    x += dx;
                    y += dy;
                    if preserve_z {
                        z += v.amount * tz;
                    }
                }
                VariationKind::PostNoopPreWave3DWf => {}
                VariationKind::PostZScaleWf { ztranslate } => {
                    z = v.amount * z + ztranslate;
                }
                VariationKind::PostMobiusN(m) => {
                    let (tx, ty, tz) = (x, y, z);
                    let [dx, dy] = mobius_n_step(&m, tx, ty, v.amount, rng);
                    x += dx;
                    y += dy;
                    if preserve_z {
                        z += v.amount * tz;
                    }
                }
                VariationKind::NativePostCurl3D { cx, cy, cz } => {
                    let c_x = v.amount * cx;
                    let c_y = v.amount * cy;
                    let c_z = v.amount * cz;
                    let c2x = 2.0 * c_x;
                    let c2y = 2.0 * c_y;
                    let c2z = 2.0 * c_z;
                    let c_2 = c_x * c_x + c_y * c_y + c_z * c_z;
                    let r2 = x * x + y * y + z * z;
                    let r = 1.0 / (r2 * c_2 + c2x * x - c2y * y + c2z * z + 1.0);
                    x = r * (x + c_x * r2);
                    y = r * (y + c_y * r2);
                    z = r * (z + c_z * r2);
                }
                VariationKind::PostPointSymmetry {
                    centre: [cx, cy],
                    order,
                    colorshift,
                } => {
                    let order = order.max(1);
                    let dx = (x - cx) * v.amount;
                    let dy = (y - cy) * v.amount;
                    let idx = ((rng.next() * order as f64) as usize).min(order - 1);
                    let [s, c] = slot_get(&variation_state.post_point_symmetry, index)
                        .map(|table| table[idx])
                        .unwrap_or([0.0, 1.0]);
                    x = cx + dx * c + dy * s;
                    y = cy + dy * c - dx * s;
                    color = (color + idx as f64 * colorshift) % 1.0;
                }
                VariationKind::PostSpherical => {
                    let scale = v.amount / (x * x + y * y + 1.0e-300);
                    x *= scale;
                    y *= scale;
                }
                VariationKind::PostCircleCrop {
                    center: [cx, cy],
                    radius,
                    scatter,
                    hide,
                } => {
                    x -= cx;
                    y -= cy;
                    let escaped = crate::fast_sqrt::sqrt(x * x + y * y) > radius;
                    let scattered = radius + rng.next() * 0.5 * scatter;
                    self.hidden = escaped && hide;
                    [x, y] = if self.hidden {
                        [0.0, 0.0]
                    } else if escaped {
                        let angle = crate::fast_atan::atan2(y, x);
                        [
                            v.amount * scattered * crate::fast_sin::cos(angle) + cx,
                            v.amount * scattered * crate::fast_sin::sin(angle) + cy,
                        ]
                    } else {
                        [v.amount * x + cx, v.amount * y + cy]
                    };
                }
                VariationKind::PostPointCrop {
                    offset: [ox, oy, oz],
                    width: [wx, wy, wz],
                    hide,
                    restore,
                } => {
                    let within = |d: f64, w: f64| d <= w && d >= -w;
                    let hit = if wx + wy + wz != 0.0 {
                        within(x - ox, wx) || within(y - oy, wy) || (z != 0.0 && within(z - oz, wz))
                    } else {
                        x == ox && y == oy && z == oz
                    };
                    if hide {
                        self.hidden = hit;
                    }
                    if hit {
                        if restore {
                            let prev = slot_get(&variation_state.point_crop_previous, index)
                                .expect("initialized post_point_crop state");
                            [x, y, z, color] = *prev;
                        }
                    } else {
                        if restore {
                            let prev =
                                slot_get_mut(&mut variation_state.point_crop_previous, index)
                                    .expect("initialized post_point_crop state");
                            *prev = [x, y, z, color];
                        }
                        if preserve_z {
                            z += v.amount * az;
                        }
                    }
                }
                VariationKind::PostMirror {
                    axis,
                    shift,
                    scale: [sx, sy],
                    color_shift,
                } if v.amount.abs() > 1e-8 => {
                    if axis[0] && rng.next() < 0.5 {
                        x = sx * (-x - shift[0]);
                        y *= sy;
                        color = (color + color_shift[0]) % 1.0;
                    }
                    if axis[1] && rng.next() < 0.5 {
                        x *= sx;
                        y = sy * (-y - shift[1]);
                        color = (color + color_shift[1]) % 1.0;
                    }
                    if axis[2] && rng.next() < 0.5 {
                        z = -z - shift[2];
                        color = (color + color_shift[2]) % 1.0;
                    }
                }
                _ => {}
            }
            if let VariationKind::Crop {
                post: true,
                bounds,
                scatter,
                zero,
            } = v.kind
            {
                let (xy, hidden) = crop([x, y], bounds, scatter, zero, v.amount, rng);
                [x, y] = xy;
                self.hidden = hidden;
            }
        }
        [self.x, self.y, self.z] = variation_state.post.apply([x, y, z], t.post.each_ref());
        self.color = color_weight.map_or(color, |factor| color * factor);
        if let Some((field, value)) = affine_weight {
            if field.jitter.abs() > 1e-8 {
                let scale = field.jitter * 0.1;
                self.x += field.at([self.x, self.y, self.z]) * scale;
                self.y += field.at([self.y, self.x, self.z]) * scale;
                self.z += field.at([self.z, self.x, self.y]) * scale;
            }
            if field.color.abs() > 1e-8 {
                self.color *= 1.0 + value * (field.color * 0.1);
            }
        }
        // The current scene parser only admits default material and speed.
        self.material *= 0.5;
        for (dst, &[m1, m2]) in self.color_mods.iter_mut().zip(&t.color_mods) {
            *dst = *dst * m1 + m2;
        }
        if t.diffuse_color {
            self.palette_color = Some(self.color);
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
        if cancelled() {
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
        let (transform, plot) = self.advance_cancellable(rng, cancelled);
        let palette_color = plot.map_or(self.state.palette_color, |p| p.palette_color);
        let plot_position = plot.filter(|p| !p.hidden).map(|p| [p.x, p.y, p.z]);
        let pixel = plot_position.and_then(|p| view.plot_pixel(p, rng, cancelled));
        Sample {
            transform,
            point: [self.state.x, self.state.y],
            z: self.state.z,
            color: self.state.color,
            palette_index: palette_color
                .filter(|_| !self.layer.smooth_gradient)
                .map(palette_index),
            palette_color,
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
    palette_color: Option<f64>,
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
    if let Some(map) = &layer.fallback_gradient_map {
        return mapped_color(map, sample);
    }
    if let Some(i) = sample.palette_index {
        return layer.palette[i].map(raster_channel);
    }
    let Some(color) = sample.palette_color else {
        return [0.0; 3];
    };
    let index = color * 254.0;
    let left = index as i32;
    let fraction = index - index.trunc();
    let entry = |i: i32| layer.palette.get(i as usize).copied().unwrap_or([0; 3]);
    let start = entry(left).map(raster_channel);
    let end = entry(left.wrapping_add(1)).map(raster_channel);
    std::array::from_fn(|i| start[i] + (end[i] - start[i]) * fraction)
}

fn flush_layer(raster: &mut [Bin], buffer: &mut Vec<(usize, [f64; 3])>, weight: f64) {
    for (index, color) in buffer.drain(..) {
        raster[index].add_weighted(color, weight);
    }
}

pub use crate::antialias::Antialias;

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

    fn render_pixels(
        &self,
        with_alpha: bool,
        capture: impl FnOnce(&[Bin]) -> Result<(), String>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<u8>, String> {
        check_cancelled(&cancelled)?;
        let StillSettings {
            request:
                RenderRequest {
                    width,
                    height,
                    seed,
                    antialias,
                    ..
                },
            raster_width,
            raster_height,
            border,
            sample_budget,
            pixels_per_unit,
            ..
        } = self.settings;
        let packet_views: Vec<_> = std::iter::once(crate::scene::MotionPacket {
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
        .collect();
        let mut rng = Marsaglia::seeded(seed);
        // Java refreshes every layer's variation state before the worker warms any orbit.
        let mut orbits: Vec<_> = self
            .scene
            .layers
            .iter()
            .cycle()
            .take(self.scene.layers.len() * packet_views.len())
            .map(|layer| Orbit::new(layer, &mut rng, self.scene.preserve_z, &cancelled))
            .collect::<Result<Vec<_>, _>>()?;
        for orbit in &mut orbits {
            orbit.warm_up_cancellable(&mut rng, &cancelled);
            if let Some(err) = orbit.abort_error {
                return Err(err.into());
            }
            check_cancelled(&cancelled)?;
        }
        let max_fanout = self
            .scene
            .layers
            .iter()
            .map(|l| l.max_subflame_fanout)
            .max()
            .unwrap_or(1)
            .max(1);
        let cancel_stride = (4096 / max_fanout).max(1);
        let mut raster = vec![Bin::default(); raster_width * raster_height];
        let orbits_count = orbits.len();
        let mut buffers = vec![Vec::new(); orbits_count];
        let rotations = self.scene.point_symmetry.map(|(center, order)| {
            let da = std::f64::consts::TAU / order as f64;
            let mut angle = 0.0;
            let rotations: Vec<_> = (0..order)
                .map(|_| {
                    let pair = [crate::fast_sin::sin(angle), crate::fast_sin::cos(angle)];
                    angle += da;
                    pair
                })
                .collect();
            (center, rotations)
        });
        let mut errors = 0;
        let mut next_cancel_check = 0;
        'render: for iteration in (0..sample_budget).step_by(orbits.len()) {
            if iteration >= next_cancel_check {
                check_cancelled(&cancelled)?;
                next_cancel_check = iteration + cancel_stride;
            }
            // Java checks the shared sample counter, not the layer-round count,
            // and finishes every recovery before drawing from any layer.
            if iteration % 1000 == 0 {
                for orbit in &mut orbits {
                    let Point { x, y, z, .. } = orbit.state;
                    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                        orbit.warm_up_cancellable(&mut rng, &cancelled);
                        if let Some(err) = orbit.abort_error {
                            return Err(err.into());
                        }
                        check_cancelled(&cancelled)?;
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
                let sample = orbit.step_cancellable(view, &mut rng, &cancelled);
                if let Some(err) = orbit.abort_error {
                    return Err(err.into());
                }
                if max_fanout > 1 {
                    check_cancelled(&cancelled)?;
                }
                errors += orbit.null_transitions - prior_errors;
                if errors > MAX_ITERATION_ERRORS {
                    break 'render;
                }
                let copies = rotations.iter().flat_map(|([cx, cy], angles)| {
                    sample.plot_position.into_iter().flat_map(move |[x, y, z]| {
                        let (dx, dy) = (x - cx, y - cy);
                        angles.iter().map(move |&[sin, cos]| {
                            [cx + dx * cos + dy * sin, cy + dy * cos - dx * sin, z]
                        })
                    })
                });
                let pixels = sample
                    .pixel
                    .into_iter()
                    .chain(copies.filter_map(|p| view.plot_pixel(p, &mut rng, &cancelled)));
                for [x, y] in pixels {
                    let index = y * raster_width + x;
                    let color =
                        transform_plot_color(plotted_color(layer, &sample), sample.color_mods);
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
        check_cancelled(&cancelled)?;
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
    if !scene.primary_kernel.supports_radius(scene.filter_radius)
        || (scene.filter_radius == 0.75 && scene.adaptive_filter.is_some())
    {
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
    let settings = StillSettings {
        request,
        border,
        oversample,
        raster_width,
        raster_height,
        sample_budget,
        pixels_per_unit: pixels_per_unit(scene, width, height),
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
    let k1 = scene
        .point_symmetry
        .map_or(k1, |(_, order)| k1 / order as f64);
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
        threshold.powf(gamma - 1.0)
    };
    let motion_scale = 1.0 / (scene.shutter.len() + 1) as f64;
    let log_scale = |count: u32| {
        let count = f64::from(count) * motion_scale;
        (k1 * (1.0 + count * k2).log10() + glow / (count + 1.0)) / (white_level * count)
    };
    let scales: [f64; 513] = std::array::from_fn(|i| log_scale(i as u32));
    let smoothing = Kernel::gaussian(0.75, oversample);
    let adaptive = scene
        .adaptive_filter
        .filter(|_| settings.filter_radius == 1.0)
        .map(|config| {
            let radius = settings.filter_radius + 0.25;
            (
                config,
                Kernel::sine_pow10(1.5 * radius, oversample),
                Kernel::sine_pow10(radius, oversample),
                Kernel::mitchell_smooth(0.75 * radius, oversample),
            )
        });
    let sample = |(px, py, weight): (usize, usize, f64)| {
        if px >= stride || py >= raster_height {
            return None;
        }
        let bin = raster[py * stride + px];
        if bin.count == 0 {
            return None;
        }
        let scale = scales
            .get(bin.count as usize)
            .copied()
            .unwrap_or_else(|| log_scale(bin.count));
        Some((weight, scale, bin))
    };
    let channels = if with_alpha { 4 } else { 3 };
    let alpha_scale = 1.0 - crate::fast_atan::atan(3.0 * (scene.foreground_opacity - 1.0)) / 1.25;
    let mut pixels = Vec::with_capacity(width * height * channels);
    let saturation = (scene.saturation - 1.0).max(-1.0);
    for y in 0..height {
        check_cancelled(&cancelled)?;
        for x in 0..width {
            let mut rgb = [0.0; 3];
            let sx = x * oversample;
            let sy = y * oversample;
            let (color_filter, sharpen) = match &adaptive {
                // The selector uses the raw raster origin, not the padded tap origin.
                Some((config, low, soft, detail)) => match sample((sx, sy, 1.0)) {
                    None => (filter, true),
                    Some((_, scale, bin))
                        if scale * f64::from(bin.count) * white_level < config.low_density =>
                    {
                        (low, false)
                    }
                    Some(_)
                        if scharr_log(raster, stride, raster_height, sx, sy) < config.sharpness =>
                    {
                        (soft, false)
                    }
                    Some(_) => (detail, true),
                },
                None => (filter, scene.primary_kernel.sharpens()),
            };
            let intensity = if filter.size == 1 {
                let mut intensity = 0.0;
                for px in sx..sx + oversample {
                    for py in sy..sy + oversample {
                        if let Some((_, scale, bin)) = sample((px + border, py + border, 1.0)) {
                            for ((channel, sum), balance) in
                                rgb.iter_mut().zip(bin.rgb).zip(scene.balance)
                            {
                                *channel += scale * f64::from(sum) * balance;
                            }
                            intensity += scale * f64::from(bin.count) * white_level;
                        }
                    }
                }
                intensity
            } else {
                for (weight, scale, bin) in color_filter.taps(sx, sy, border).filter_map(sample) {
                    for ((channel, sum), balance) in rgb.iter_mut().zip(bin.rgb).zip(scene.balance)
                    {
                        *channel += weight * scale * (f64::from(sum) * balance);
                    }
                }
                // Java substitutes Gaussian intensity only for a sharpening kernel.
                let intensity_filter = if sharpen { &smoothing } else { color_filter };
                intensity_filter
                    .taps(sx, sy, border)
                    .filter_map(sample)
                    .map(|(weight, scale, bin)| {
                        (weight * white_level) * (scale * f64::from(bin.count))
                    })
                    .sum::<f64>()
            };
            let background = transformed_background_at(scene, x, y, width, height);
            if intensity <= 0.0 {
                // Java SimpleImage packs unclamped background ints when the
                // foreground is empty; high channel bits can reach their neighbors.
                let [r, g, b] = background;
                let [a, r, g, b] = ((r << 16) | (g << 8) | b).to_be_bytes();
                pixels.extend(saturate([r, g, b], saturation));
                if with_alpha {
                    pixels.push(a);
                }
                continue;
            }
            let power = intensity.powf(gamma);
            let alpha = if intensity <= threshold {
                let fraction = intensity / threshold;
                (1.0 - fraction) * intensity * threshold_scale + fraction * power
            } else {
                power
            };
            let gamma_scale = vibrancy * alpha / intensity;
            let alpha_byte = (alpha * 255.0 * alpha_scale + 0.5) as u8;
            let composite = std::array::from_fn(|i| {
                let (channel, background) = (rgb[i], background[i]);
                let channel = channel.max(0.0);
                let scaled = gamma_scale * channel;
                let mixed = if inverse_vibrancy > 0.0 {
                    scaled + inverse_vibrancy * channel.powf(gamma)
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
            pixels.extend(saturate(composite, saturation));
            if with_alpha {
                pixels.push(alpha_byte);
            }
        }
    }
    check_cancelled(cancelled)?;
    Ok(pixels)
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
                    let value =
                        crate::cellular_noise::distance2([ax, ay, 0.0], seed, frequency, false);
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

// JWildfire LogDensityFilter.calculateBGColor, evaluated in output-pixel coordinates.
fn background_at(scene: &Scene, x: usize, y: usize, width: usize, height: usize) -> [u8; 3] {
    if let Some(image) = &scene.background_image {
        return image.sample(x, y, width, height);
    }
    let Some(gradient) = &scene.gradient else {
        return scene.background;
    };
    let lerp = |s: f64, e, t| s + (e - s) * t;
    let bilerp = |[ul, ur, ll, lr]: [f64; 4], x, y| lerp(lerp(ul, ur, x), lerp(ll, lr, x), y);
    if let Some(center) = gradient.center {
        // Java splits at floor(size / 2) - 1; the far edge may extrapolate.
        let split_x = (width / 2) as f64 - 1.0;
        let split_y = (height / 2) as f64 - 1.0;
        let (x, y) = (x as f64, y as f64);
        let left = x <= split_x;
        let top = y <= split_y;
        let tx = if left { x } else { x - split_x } / split_x;
        let ty = if top { y } else { y - split_y } / split_y;
        std::array::from_fn(|i| {
            let [ul, ur, ll, lr] = gradient.corners.map(|c| f64::from(c[i]));
            let cc = f64::from(center[i]);
            let corners = match (left, top) {
                (true, true) => [ul, lerp(ul, ur, 0.5), lerp(ll, ul, 0.5), cc],
                (true, false) => [lerp(ul, ll, 0.5), cc, ll, lerp(ll, lr, 0.5)],
                (false, true) => [lerp(ul, ur, 0.5), ur, cc, lerp(ur, lr, 0.5)],
                (false, false) => [cc, lerp(ur, lr, 0.5), lerp(ll, lr, 0.5), lr],
            };
            (bilerp(corners, tx, ty) + 0.5) as u8
        })
    } else {
        let tx = x as f64 / (width - 1) as f64;
        let ty = y as f64 / (height - 1) as f64;
        std::array::from_fn(|i| {
            (bilerp(gradient.corners.map(|c| f64::from(c[i])), tx, ty) + 0.5) as u8
        })
    }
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
    mut camera_batch: impl FnMut(&[crate::solid_raster::CameraHit]),
    mut light_batch: impl FnMut(usize, &[[f64; 3]]),
    cancelled: impl Fn() -> bool,
) -> Result<StillSettings, String> {
    use crate::solid_camera::{Camera, View as SolidView};
    use crate::solid_plot::{PlotPoint, Plotter};
    check_cancelled(&cancelled)?;
    let [width, height] = crate::solid_still::SOLID_PREVIEW_SIZE;
    let settings = RenderRequest::new(width, height, 20, 741103597)
        .resolve(scene)?
        .settings;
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
    let mut rng = Marsaglia::seeded(741103597);
    let [layer] = scene.layers.as_slice() else {
        return Err("expected one layer".into());
    };
    let mut orbit = Orbit::new(layer, &mut rng, scene.preserve_z, &cancelled)?;
    orbit.warm_up_cancellable(&mut rng, &cancelled);
    if let Some(err) = orbit.abort_error {
        return Err(err.into());
    }
    check_cancelled(&cancelled)?;
    let mut camera = Vec::new();
    let mut light_buffers: Vec<Vec<[f64; 3]>> = vec![Vec::new(); lights.len()];

    for iteration in 0..settings.sample_budget {
        if iteration % 4096 == 0 {
            check_cancelled(&cancelled)?;
        }
        if iteration % 1000 == 0
            && ![orbit.state.x, orbit.state.y, orbit.state.z]
                .iter()
                .all(|v| v.is_finite())
        {
            orbit.warm_up_cancellable(&mut rng, &cancelled);
            if let Some(err) = orbit.abort_error {
                return Err(err.into());
            }
            check_cancelled(&cancelled)?;
        }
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
                    let light = &mut light_buffers[i];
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
                        palette_index: point
                            .palette_color
                            .filter(|_| !layer.smooth_gradient)
                            .map(palette_index),
                        palette_color: point.palette_color,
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
                    camera_batch(&camera);
                    camera.clear();
                }
            }
        }
    }
    check_cancelled(cancelled)?;
    if !camera.is_empty() {
        camera_batch(&camera);
    }
    // Java cleanup intentionally drops the pending light batch.
    Ok(settings)
}
