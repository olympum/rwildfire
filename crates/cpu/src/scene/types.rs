// SPDX-License-Identifier: GPL-3.0-or-later

pub struct Scene {
    pub width: usize,
    pub height: usize,
    pub ppu: f64,
    pub zoom: f64,
    pub roll_degrees: f64,
    pub(crate) bank_degrees: f64,
    pub(crate) preserve_z: bool,
    pub(crate) post_symmetry: Option<PostSymmetry>,
    pub(crate) shutter: Vec<MotionPacket>,
    pub pitch_degrees: f64,
    pub yaw_degrees: f64,
    pub perspective: f64,
    pub(crate) camera_position: [f64; 3],
    pub(crate) dof: Option<CameraDof>,
    pub(crate) antialias: crate::Antialias,
    pub center: [f64; 2],
    pub brightness: f64,
    pub(crate) balance: [f64; 3],
    pub(crate) white_level: f64,
    pub bg_transparency: bool,
    pub background: [u8; 3],
    pub(crate) background_image_path: Option<String>,
    pub(crate) background_image: Option<crate::BackdropImage>,
    pub(crate) gradient: Option<Gradient>,
    pub foreground_opacity: f64,
    pub contrast: f64,
    pub vibrancy: f64,
    pub saturation: f64,
    pub low_density_brightness: f64,
    pub gamma: f64,
    pub threshold: f64,
    pub filter_radius: f64,
    pub(crate) primary_kernel: crate::filter::PrimaryKernel,
    pub(crate) adaptive_filter: Option<AdaptiveFilter>,
    pub oversample: usize,
    pub(crate) solid_supported: bool,
    pub(crate) channel_mixer: crate::channel_mixer::ChannelMixer,
    pub(crate) mandelbrot_total_max_points: usize,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PostSymmetry {
    Point {
        center: [f64; 2],
        order: usize,
    },
    Axis {
        y_axis: bool,
        center: [f64; 2],
        distance: f64,
        rotation: f64,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct MotionPacket {
    pub(crate) yaw_bank: [f64; 2],
    pub(crate) weight_scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CameraDofShape {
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
        stripes: i32,
        ratio_stripes: f64,
        hole: f64,
        circle: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CameraDofFocus {
    Legacy {
        cam_z: f64,
    },
    New {
        center: [f64; 3],
        area: f64,
        exponent: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CameraDof {
    pub(crate) amount_10: f64,
    pub(crate) scale: f64,
    pub(crate) rotate: f64,
    pub(crate) fade_random: bool,
    pub(crate) focus: CameraDofFocus,
    pub(crate) shape: CameraDofShape,
}

#[derive(Clone, Copy)]
pub(crate) struct AdaptiveFilter {
    pub(crate) sharpness: f64,
    pub(crate) low_density: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct Gradient {
    pub(crate) corners: [[u8; 3]; 4],
    pub(crate) center: Option<[u8; 3]>,
}

pub struct Layer {
    pub(crate) weight: f64,
    pub(crate) density: f64,
    pub(crate) smooth_gradient: bool,
    pub(crate) fallback_gradient_map: Option<FallbackGradientMap>,
    pub transforms: Vec<Transform>,
    pub(crate) final_transforms: Vec<Transform>,
    pub(crate) background_transforms: Vec<BackgroundTransform>,
    pub(crate) max_subflame_fanout: usize,
    pub palette: [[u8; 3]; 256],
}
pub(crate) struct FallbackGradientMap {
    pub(crate) offset: [f64; 2],
    pub(crate) scale: [f64; 2],
    pub(crate) local_add: f64,
    pub(crate) local_scale: f64,
}

pub(crate) struct BackgroundTransform {
    pub(crate) weight: f64,
    pub(crate) affine: [f64; 6],
    pub(crate) pigment: BackgroundPigment,
    pub(crate) pre_waves: Option<(f64, Waves22)>,
    pub(crate) cellular_amount: Option<(f64, i32, f64)>,
}

pub(crate) enum BackgroundPigment {
    Swirl(i32),
    Spacefold { sin: f64, cos: f64, zoom: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine3D {
    pub(crate) translate: [f64; 3],
    pub(crate) scale: [f64; 3],
    pub(crate) sin: [f64; 3],
    pub(crate) cos: [f64; 3],
    pub(crate) scaled_shear: Option<[f64; 6]>,
}

const AFFINE3D_PARAMS: [(&str, f64); 15] = [
    ("affine3D_translateX", 0.0),
    ("affine3D_translateY", 0.0),
    ("affine3D_translateZ", 0.0),
    ("affine3D_scaleX", 1.0),
    ("affine3D_scaleY", 1.0),
    ("affine3D_scaleZ", 1.0),
    ("affine3D_rotateX", 0.0),
    ("affine3D_rotateY", 0.0),
    ("affine3D_rotateZ", 0.0),
    ("affine3D_shearXY", 0.0),
    ("affine3D_shearXZ", 0.0),
    ("affine3D_shearYX", 0.0),
    ("affine3D_shearYZ", 0.0),
    ("affine3D_shearZX", 0.0),
    ("affine3D_shearZY", 0.0),
];

const AFFINE3D_SUFFIXES: [(&str, f64); 15] = [
    ("translateX", 0.0),
    ("translateY", 0.0),
    ("translateZ", 0.0),
    ("scaleX", 1.0),
    ("scaleY", 1.0),
    ("scaleZ", 1.0),
    ("rotateX", 0.0),
    ("rotateY", 0.0),
    ("rotateZ", 0.0),
    ("shearXY", 0.0),
    ("shearXZ", 0.0),
    ("shearYX", 0.0),
    ("shearYZ", 0.0),
    ("shearZX", 0.0),
    ("shearZY", 0.0),
];

fn read_affine3d_prefixed<'i>(n: impl AttrLookup<'i>, prefix: &str) -> Result<Affine3D, String> {
    let mut params = [0.0; 15];
    for (param, (suffix, default)) in params.iter_mut().zip(AFFINE3D_SUFFIXES) {
        let key = format!("{prefix}_{suffix}");
        *param = number(n, &key, default)?;
    }
    let [tx, ty, tz, sx, sy, sz, rx, ry, rz, xy, xz, yx, yz, zx, zy] = params;
    let radians = [rx, ry, rz].map(|degrees| degrees * std::f64::consts::PI / 180.0);
    Ok(Affine3D {
        translate: [tx, ty, tz],
        scale: [sx, sy, sz],
        sin: radians.map(crate::fast_sin::sin),
        cos: radians.map(crate::fast_sin::cos),
        scaled_shear: [xy, xz, yx, yz, zx, zy]
            .iter()
            .any(|value| value.abs() > 1e-8)
            .then_some([xy * sy, xz * sz, yx * sx, yz * sz, zx * sx, zy * sy]),
    })
}

fn read_affine3d<'a, 'i>(n: impl AttrLookup<'i>) -> Result<Affine3D, String> {
    read_affine3d_prefixed(n, "affine3D")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waves22 {
    pub(crate) scales: [f64; 2],
    pub(crate) frequencies: [f64; 2],
    pub(crate) shift: [bool; 2],
    pub(crate) powers: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waves2B {
    pub(crate) freqx: f64,
    pub(crate) freqy: f64,
    pub(crate) pwx: f64,
    pub(crate) pwy: f64,
    pub(crate) six: f64,
    pub(crate) scaleinfx: f64,
    pub(crate) siy: f64,
    pub(crate) scaleinfy: f64,
    pub(crate) unity: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waves3Wf {
    pub(crate) scalex: f64,
    pub(crate) scaley: f64,
    pub(crate) freqx: f64,
    pub(crate) freqy: f64,
    pub(crate) use_cos_x: bool,
    pub(crate) use_cos_y: bool,
    pub(crate) damping_x: f64,
    pub(crate) damping_y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DcCarpet3D {
    pub(crate) h: f64,
    pub(crate) color_a: f64,
    pub(crate) color_b: f64,
    pub(crate) color_c: f64,
    pub(crate) color_d: f64,
    pub(crate) color_e: f64,
    pub(crate) color_f: f64,
    pub(crate) stretch_x: f64,
    pub(crate) stretch_y: f64,
    pub(crate) scale_x: f64,
    pub(crate) scale_y: f64,
    pub(crate) scale_z: f64,
    pub(crate) offset_z: f64,
    pub(crate) reset_z: f64,
    pub(crate) sides: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mobiq {
    pub(crate) a: [f64; 4],
    pub(crate) b: [f64; 4],
    pub(crate) c: [f64; 4],
    pub(crate) d: [f64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mobius3DWithInverse {
    pub(crate) mobius: [[f64; 4]; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobiusN {
    pub(crate) re: [f64; 4],
    pub(crate) im: [f64; 4],
    pub(crate) power: f64,
    pub(crate) dist: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TruchetAE {
    pub(crate) seed: i32,
    pub(crate) layout: i32,
    pub(crate) style: i32,
    pub(crate) step: f64,
    pub(crate) width: f64,
    pub(crate) sinang: f64,
    pub(crate) cosang: f64,
    pub(crate) k: [[[f64; 2]; 2]; 4],
}

pub(crate) fn quat_add(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

pub(crate) fn quat_sub(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
}

pub(crate) fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

pub(crate) fn quat_div1(lhs: [f64; 4], rhs: [f64; 4]) -> [f64; 4] {
    let norm = crate::fast_sqrt::sqrt(
        rhs[0] * rhs[0] + rhs[1] * rhs[1] + rhs[2] * rhs[2] + rhs[3] * rhs[3],
    );
    let normsq = norm * norm;
    let recip = [
        rhs[0] / normsq,
        -rhs[1] / normsq,
        -rhs[2] / normsq,
        -rhs[3] / normsq,
    ];
    quat_mul(recip, lhs)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SynthWave {
    pub(crate) amp: f64,
    pub(crate) wave_type: i32,
    pub(crate) skew: f64,
    pub(crate) frq: f64,
    pub(crate) phs: f64,
    pub(crate) layer: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Synth {
    pub(crate) a: f64,
    pub(crate) mode: i32,
    pub(crate) power: f64,
    pub(crate) mix: f64,
    pub(crate) smooth: i32,
    pub(crate) waves: [SynthWave; 5],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid3DWf {
    pub(crate) size: f64,
    pub(crate) size_spread: f64,
    pub(crate) spacing: f64,
    pub(crate) alpha: f64,
    pub(crate) alpha_spread: f64,
    pub(crate) beta: f64,
    pub(crate) beta_spread: f64,
    pub(crate) gamma: f64,
    pub(crate) gamma_spread: f64,
    pub(crate) c: [f64; 6],
    pub(crate) do_rotate: bool,
}

impl Grid3DWf {
    pub(crate) fn has_spread(self) -> bool {
        self.size_spread > 1.0e-8
            || self.alpha_spread > 1.0e-8
            || self.beta_spread > 1.0e-8
            || self.gamma_spread > 1.0e-8
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneWf {
    pub(crate) position: f64,
    pub(crate) size: f64,
    pub(crate) axis: u8,
    pub(crate) direct_color: bool,
    pub(crate) color_mode: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ripple {
    pub(crate) f: f64,
    pub(crate) s: f64,
    pub(crate) p: f64,
    pub(crate) is: f64,
    pub(crate) pxa: f64,
    pub(crate) pixa: f64,
    pub(crate) vxp: f64,
    pub(crate) centerx: f64,
    pub(crate) centery: f64,
    pub(crate) fixed_dist_calc: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falloff2 {
    pub(crate) rmax: f64,
    pub(crate) mindist: f64,
    pub(crate) mul_x: f64,
    pub(crate) mul_y: f64,
    pub(crate) mul_z: f64,
    pub(crate) mul_c: f64,
    pub(crate) x0: f64,
    pub(crate) y0: f64,
    pub(crate) z0: f64,
    pub(crate) invert: bool,
    pub(crate) kind: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falloff3 {
    pub(crate) blur_type: u8,
    pub(crate) blur_shape: u8,
    pub(crate) r_max: f64,
    pub(crate) min_distance: f64,
    pub(crate) invert_distance: bool,
    pub(crate) mul_x: f64,
    pub(crate) mul_y: f64,
    pub(crate) mul_z: f64,
    pub(crate) mul_c: f64,
    pub(crate) center_x: f64,
    pub(crate) center_y: f64,
    pub(crate) center_z: f64,
    pub(crate) alpha: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BWRands {
    pub(crate) cellsize: f64,
    pub(crate) inner_twist: f64,
    pub(crate) outer_twist: f64,
    pub(crate) seed: i32,
    pub(crate) rrot: f64,
    pub(crate) rmin: f64,
    pub(crate) loonie_chance: f64,
    pub(crate) petals_chance: f64,
    pub(crate) g2: f64,
    pub(crate) r2: f64,
    pub(crate) rfactor: f64,
    pub(crate) petx: i32,
    pub(crate) pety: i32,
}

const WAVES22_PARAMS: &[&str] = &[
    "waves22_scalex",
    "waves22_scaley",
    "waves22_freqx",
    "waves22_freqy",
    "waves22_modex",
    "waves22_modey",
    "waves22_powerx",
    "waves22_powery",
];

fn read_waves22<'i>(n: impl AttrLookup<'i>) -> Result<Waves22, String> {
    let param = |name, default| number(n, name, default);
    Ok(Waves22 {
        scales: [
            param("waves22_scalex", 0.05)?,
            param("waves22_scaley", 0.05)?,
        ],
        frequencies: [param("waves22_freqx", 7.0)?, param("waves22_freqy", 13.0)?],
        shift: [
            param("waves22_modex", 0.0)? >= 1.0,
            param("waves22_modey", 0.0)? >= 1.0,
        ],
        powers: [
            param("waves22_powerx", 2.0)? as i32,
            param("waves22_powery", 2.0)? as i32,
        ],
    })
}

#[derive(Clone, Copy)]
pub(crate) enum DrawMode {
    Normal,
    Hidden,
    Stochastic(f64),
}

pub(crate) struct SubFlamePlan {
    pub(crate) preserve_z: bool,
    pub(crate) smooth_gradient: bool,
    pub(crate) palette: [[u8; 3]; 256],
    pub(crate) transforms: Vec<Transform>,
    pub(crate) final_transforms: Vec<Transform>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorType {
    None,
    Diffusion,
    Distance,
    Cyclic,
}

pub struct Transform {
    pub(crate) draw_mode: DrawMode,
    pub(crate) color_type: ColorType,
    pub weight: f64,
    pub(crate) chaos: Option<Vec<f64>>,
    pub color: f64,
    pub symmetry: f64,
    pub affine: [f64; 6],
    pub(crate) affine_yz_zx: [[f64; 6]; 2],
    pub(crate) post: [[f64; 6]; 3],
    pub variations: Vec<Variation>,
    pub(crate) weighting_field: Option<crate::weighting_field::WeightingField>,
    pub(crate) attractor: Option<crate::strange_attractor::Attractor>,
    pub(crate) plot_formulas: Vec<crate::formula::CompiledFormula>,
    pub(crate) color_mods: [[f64; 2]; 4],
    pub(crate) subflames: Vec<SubFlamePlan>,
    pub(crate) glitchy2: Vec<Glitchy2>,
    pub(crate) priority_overrides: Vec<PriorityOverride>,
    pub(crate) pre_stabilize_tables: Vec<std::sync::Arc<PreStabilizeTable>>,
}

pub(crate) struct PreStabilizeTable {
    pub(crate) x: Vec<f64>,
    pub(crate) y: Vec<f64>,
    pub(crate) c: Vec<f64>,
}

impl PreStabilizeTable {
    pub(crate) fn new(n: usize, seed: i32) -> Self {
        let mut s = ((seed as i64 as u64) ^ 0x5DEE_CE66D) & ((1u64 << 48) - 1);
        let mut next_double = || {
            s = (s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
            let hi = (s >> 22) << 27;
            s = (s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
            let lo = s >> 21;
            ((hi + lo) as f64) / ((1u64 << 53) as f64)
        };
        let mut x = Vec::with_capacity(n);
        let mut y = Vec::with_capacity(n);
        let mut c = Vec::with_capacity(n);
        let mut next_color = 0.5;
        let mut color_delta = 1.0;
        for _ in 0..n {
            x.push(next_double() * 2.0 - 1.0);
            y.push(next_double() * 2.0 - 1.0);
            c.push(next_color);
            next_color += color_delta;
            if next_color >= 1.0 {
                color_delta /= 2.0;
                next_color = color_delta / 2.0;
            }
        }
        Self { x, y, c }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum PriorityOverride {
    #[default]
    Native,
    EnforcedPre,
    EnforcedNormal,
    EnforcedPost,
}

pub struct Variation {
    pub amount: f64,
    pub kind: VariationKind,
}

#[derive(Clone, Copy)]
pub struct XTrb {
    pub power: i32,
    pub abs_n: i32,
    pub c_n: f64,
    pub radius: f64,
    pub width: f64,
    pub width1: f64,
    pub width2: f64,
    pub width3: f64,
    pub sin_c: f64,
    pub cos_c: f64,
    pub ab: f64,
    pub ac: f64,
    pub ba: f64,
    pub bc: f64,
    pub ca: f64,
    pub cb: f64,
    pub ha: f64,
    pub hb: f64,
    pub hc: f64,
    pub s2a: f64,
    pub s2b: f64,
    pub s2c: f64,
    pub s2bc: f64,
    pub s2ab: f64,
    pub s2ac: f64,
}

impl XTrb {
    pub fn new(power: i32, radius: f64, width: f64, dist: f64, a_param: f64, b_param: f64) -> Self {
        let angle_br = 0.047 + a_param;
        let angle_cr = 0.047 + b_param;
        let angle_ar = std::f64::consts::PI - angle_br - angle_cr;
        let sin_a2 = crate::fast_sin::sin(0.5 * angle_ar);
        let cos_a2 = crate::fast_sin::cos(0.5 * angle_ar);
        let sin_b2 = crate::fast_sin::sin(0.5 * angle_br);
        let cos_b2 = crate::fast_sin::cos(0.5 * angle_br);
        let sin_c2 = crate::fast_sin::sin(0.5 * angle_cr);
        let cos_c2 = crate::fast_sin::cos(0.5 * angle_cr);
        let sin_c = crate::fast_sin::sin(angle_cr);
        let cos_c = crate::fast_sin::cos(angle_cr);

        let a = radius * (sin_c2 / cos_c2 + sin_b2 / cos_b2);
        let b = radius * (sin_c2 / cos_c2 + sin_a2 / cos_a2);
        let c = radius * (sin_b2 / cos_b2 + sin_a2 / cos_a2);

        let width1 = 1.0 - width;
        let width2 = 2.0 * width;
        let width3 = 1.0 - width * width;

        let s2 = radius * (a + b + c);
        let ha = s2 / a / 6.0;
        let hb = s2 / b / 6.0;
        let hc = s2 / c / 6.0;

        Self {
            power,
            abs_n: f64::from(power).abs() as i32,
            c_n: dist / f64::from(power) / 2.0,
            radius,
            width,
            width1,
            width2,
            width3,
            sin_c,
            cos_c,
            ab: a / b,
            ac: a / c,
            ba: b / a,
            bc: b / c,
            ca: c / a,
            cb: c / b,
            ha,
            hb,
            hc,
            s2a: 6.0 * ha,
            s2b: 6.0 * hb,
            s2c: 6.0 * hc,
            s2bc: s2 / (b + c) / 6.0,
            s2ab: s2 / (a + b) / 6.0,
            s2ac: s2 / (a + c) / 6.0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct DcDModulus {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub coscos: f64,
    pub sinsin: f64,
    pub sincos: f64,
    pub shiftx: f64,
    pub shifty: f64,
    pub color1: f64,
    pub speed1: f64,
    pub color2: f64,
    pub speed2: f64,
    pub square: bool,
}

#[derive(Clone, Copy)]
pub struct Intersection {
    pub xwidth: f64,
    pub xtilesize: f64,
    pub xmod1: f64,
    pub xmod2: f64,
    pub xheight: f64,
    pub yheight: f64,
    pub ytilesize: f64,
    pub ymod1: f64,
    pub ymod2: f64,
    pub ywidth: f64,
}

#[derive(Clone, Copy)]
pub struct PostHeat {
    pub theta_period: f64,
    pub theta_phase: f64,
    pub theta_amp: f64,
    pub phi_period: f64,
    pub phi_phase: f64,
    pub phi_amp: f64,
    pub r_period: f64,
    pub r_phase: f64,
    pub r_amp: f64,
}

#[derive(Clone, Copy)]
pub struct PostColorScaleWf {
    pub scale_x: f64,
    pub scale_y: f64,
    pub scale_z: f64,
    pub offset_z: f64,
    pub reset_z: f64,
    pub sides: f64,
}

#[derive(Clone, Copy)]
pub struct Onion2 {
    pub meeting_pt: f64,
    pub circle_a: f64,
    pub circle_b: f64,
    pub shift: [f64; 3],
    pub top_crop: f64,
    pub stretch: f64,
}

#[derive(Clone, Copy)]
pub struct DevilWarp {
    pub a: f64,
    pub b: f64,
    pub effect: f64,
    pub warp: f64,
    pub rmin: f64,
    pub rmax: f64,
}

#[derive(Clone, Copy)]
pub struct ParallelVar {
    pub x1width: f64,
    pub x1tilesize: f64,
    pub x1mod1: f64,
    pub x1mod2: f64,
    pub x1height: f64,
    pub x1move: f64,
    pub x2width: f64,
    pub x2tilesize: f64,
    pub x2mod1: f64,
    pub x2mod2: f64,
    pub x2height: f64,
    pub x2move: f64,
}

#[derive(Clone, Copy)]
pub struct PointGrid3DWf {
    pub xmin: f64,
    pub xmax: f64,
    pub xcount: i32,
    pub ymin: f64,
    pub ymax: f64,
    pub ycount: i32,
    pub zmin: f64,
    pub zmax: f64,
    pub zcount: i32,
    pub distortion: f64,
    pub seed: i32,
}

#[derive(Clone, Copy)]
pub struct Crop3D {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub floor: f64,
    pub ceiling: f64,
    pub scatter_area: f64,
    pub zero: bool,
}

#[derive(Clone, Copy)]
pub struct ExBlur {
    pub dist: f64,
    pub r: f64,
    pub origin: [f64; 3],
}

#[derive(Clone, Copy)]
pub struct JuliaN3Dx {
    pub power: i32,
    pub dist: f64,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

#[derive(Clone, Copy)]
pub struct CPow3 {
    pub r: f64,
    pub d: f64,
    pub divisor: f64,
    pub spread: f64,
}

#[derive(Clone, Copy)]
pub struct Waves2Wf {
    pub scalex: f64,
    pub scaley: f64,
    pub freqx: f64,
    pub freqy: f64,
    pub use_cos_x: i32,
    pub use_cos_y: i32,
    pub dampx: f64,
    pub dampy: f64,
}

#[derive(Clone, Copy)]
pub struct Lissajous {
    pub tmin: f64,
    pub tmax: f64,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
}

#[derive(Clone, Copy)]
pub struct Cell2 {
    pub size: f64,
    pub mirror_x: i32,
    pub mirror_y: i32,
    pub a: f64,
    pub space_ya: f64,
    pub space_xa: f64,
    pub space_yb: f64,
    pub space_xb: f64,
    pub move_xa: f64,
    pub space_yc: f64,
    pub move_ya: f64,
    pub space_xc: f64,
    pub space_yd: f64,
    pub move_yb: f64,
    pub space_xd: f64,
    pub move_xb: f64,
}

#[derive(Clone, Copy)]
pub struct TradeVar {
    pub r1: f64,
    pub d1: f64,
    pub r2: f64,
    pub d2: f64,
}

#[derive(Clone, Copy)]
pub struct YinYang {
    pub radius: f64,
    pub ang1: f64,
    pub ang2: f64,
    pub dual_t: bool,
    pub outside: bool,
}

#[derive(Clone, Copy)]
pub struct PostMandelbox3dCrop {
    pub scale: f64,
    pub radius: f64,
    pub f: f64,
    pub iterations: i32,
    pub bailout: f64,
}

#[derive(Clone, Copy)]
pub struct CurveVar {
    pub xamp: f64,
    pub yamp: f64,
    pub xlength: f64,
    pub ylength: f64,
}

#[derive(Clone, Copy)]
pub struct Rational3 {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
    pub g: f64,
    pub h: f64,
}

#[derive(Clone, Copy)]
pub struct DcPerlin {
    pub shape: i32,
    pub map: i32,
    pub select_centre: f64,
    pub select_range: f64,
    pub centre: f64,
    pub range: f64,
    pub edge: f64,
    pub scale: f64,
    pub octaves: i32,
    pub amps: f64,
    pub freqs: f64,
    pub z: f64,
    pub select_bailout: i32,
    pub color_only: bool,
}

#[derive(Clone, Copy)]
pub struct TqMirror {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
    pub g: f64,
    pub h: f64,
    pub i: f64,
    pub j: f64,
    pub k: f64,
    pub l: f64,
    pub m: f64,
    pub n: f64,
    pub o: f64,
    pub p: f64,
    pub q: f64,
    pub r: f64,
    pub s: f64,
    pub var_type: i32,
    pub mode: i32,
}

#[derive(Clone, Copy)]
pub struct PrePostAffine {
    pub scale: [f64; 3],
    pub move_v: [f64; 3],
    pub coef: [[f64; 3]; 3],
    pub icoef: [[f64; 3]; 3],
}

#[derive(Clone, Copy)]
pub struct PostAxisSymmetryWf {
    pub axis: i32,
    pub centre: [f64; 3],
    pub rotation: f64,
    pub shift1: [f64; 3],
    pub shift2: [f64; 3],
}

#[derive(Clone, Copy)]
pub struct Spirograph {
    pub a: f64,
    pub b: f64,
    pub d: f64,
    pub tmin: f64,
    pub tmax: f64,
    pub ymin: f64,
    pub ymax: f64,
    pub c1: f64,
    pub c2: f64,
}

#[derive(Clone, Copy)]
pub struct Shredded {
    pub x1: f64,
    pub x2: f64,
    pub x3: f64,
    pub x_blur_amount: f64,
    pub y1: f64,
    pub y2: f64,
    pub y3: f64,
    pub y_blur_amount: f64,
    pub z1: f64,
    pub z2: f64,
    pub z3: f64,
    pub z_blur_amount: f64,
    pub var_type: i32,
    pub blur: i32,
}

#[derive(Clone, Copy)]
pub struct FDisc {
    pub ashift: f64,
    pub rshift: f64,
    pub xshift: f64,
    pub yshift: f64,
    pub term1: f64,
    pub term2: f64,
    pub term3: f64,
    pub term4: f64,
}

#[derive(Clone, Copy)]
pub enum EscapeFractKind {
    Julia { power: i32, xseed: f64, yseed: f64 },
    Dragon { xseed: f64, yseed: f64 },
    Pearls { xseed: f64, yseed: f64 },
    Salamander { xseed: f64, yseed: f64 },
}

#[derive(Clone, Copy)]
pub struct EscapeFract {
    pub kind: EscapeFractKind,
    pub max_iter: i32,
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
    pub direct_color: i32,
    pub scalez: f64,
    pub clip_iter_min: i32,
    pub clip_iter_max: i32,
    pub max_clip_iter: i32,
    pub scale: f64,
    pub offsetx: f64,
    pub offsety: f64,
    pub offsetz: f64,
    pub z_fill: f64,
    pub z_logscale: i32,
    pub color_only: i32,
}

#[derive(Clone, Copy)]
pub struct PostTrig {
    pub(crate) reciprocalpow: f64,
    pub(crate) log_dividepow: f64,
    pub(crate) sqrtpow: f64,
    pub(crate) exppow: f64,
    pub(crate) logpow: f64,
    pub(crate) asinhpow: f64,
    pub(crate) acoshpow: f64,
    pub(crate) atanhpow: f64,
    pub(crate) asinpow: f64,
    pub(crate) acospow: f64,
    pub(crate) atanpow: f64,
    pub(crate) sinpow: f64,
    pub(crate) cospow: f64,
    pub(crate) tanpow: f64,
    pub(crate) sinhpow: f64,
    pub(crate) coshpow: f64,
    pub(crate) tanhpow: f64,
}

#[derive(Clone, Copy)]
pub struct PreRecip {
    pub(crate) reciprocalpow: f64,
    pub(crate) dividepow: f64,
    pub(crate) sqrtpow: f64,
    pub(crate) asinhpow: f64,
    pub(crate) acoshpow: f64,
    pub(crate) atanhpow: f64,
    pub(crate) asechpow: f64,
    pub(crate) acosechpow: f64,
    pub(crate) acothpow: f64,
    pub(crate) logpow: f64,
    pub(crate) exppow: f64,
    pub(crate) zx_mult: f64,
    pub(crate) zy_mult: f64,
    pub(crate) zx_add: f64,
    pub(crate) zy_add: f64,
}

#[derive(Clone, Copy)]
pub struct Inversion {
    pub(crate) shape_id: u8,
    pub(crate) scale: f64,
    pub(crate) rotation: f64,
    pub(crate) shape: [f64; 6],
    pub(crate) imode: u8,
    pub(crate) hide_uninverted: bool,
    pub(crate) ring_mode: u8,
    pub(crate) ring_scale: f64,
    pub(crate) ring_rmin: f64,
    pub(crate) ring_rmax: f64,
    pub(crate) pnorm_point: f64,
    pub(crate) pnorm_shape: f64,
    pub(crate) pnorm_pmod: f64,
    pub(crate) pnorm_smod: f64,
    pub(crate) draw_shape: f64,
    pub(crate) shape_thickness: f64,
    pub(crate) passthrough: f64,
    pub(crate) color_measure: u8,
    pub(crate) color_gradient: u8,
    pub(crate) color_low_thresh: f64,
    pub(crate) color_high_thresh: f64,
}

#[derive(Clone, Copy)]
pub struct Truchet {
    pub(crate) extended: i32,
    pub(crate) exponent: f64,
    pub(crate) arc_width: f64,
    pub(crate) rotation: f64,
    pub(crate) size: f64,
    pub(crate) seed: f64,
    pub(crate) direct_color: i32,
}

#[derive(Clone, Copy)]
pub struct PostSmartCrop {
    pub(crate) mode: bool,
    pub(crate) radial: bool,
    pub(crate) workradius: f64,
    pub(crate) workpower: f64,
    pub(crate) alpha: f64,
    pub(crate) roundcoeff: f64,
    pub(crate) roundstr: f64,
    pub(crate) roundwidth: f64,
    pub(crate) distortion: f64,
    pub(crate) edge: f64,
    pub(crate) scatter: f64,
    pub(crate) offset: f64,
    pub(crate) cropmode: i32,
    pub(crate) static_mode: i32,
}

#[derive(Clone, Copy)]
pub struct MandelbrotVar {
    pub(crate) iter: i32,
    pub(crate) xmin: f64,
    pub(crate) xmax: f64,
    pub(crate) ymin: f64,
    pub(crate) ymax: f64,
    pub(crate) invert: i32,
    pub(crate) skin: f64,
    pub(crate) cx: f64,
    pub(crate) cy: f64,
    pub(crate) max_points: i32,
    pub(crate) seed: i32,
    pub(crate) rnd_z_range: f64,
}

#[derive(Clone, Copy)]
pub struct PrimitivesWf {
    pub(crate) shape: i32,
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) filled: i32,
}

#[derive(Clone, Copy)]
pub struct PixelFlow {
    pub(crate) angle: f64,
    pub(crate) len: f64,
    pub(crate) width: f64,
    pub(crate) seed: i32,
    pub(crate) enable_dc: bool,
}

#[derive(Clone, Copy)]
pub struct Hypertile3Db {
    pub(crate) c2x: f64,
    pub(crate) c2y: f64,
    pub(crate) c2: f64,
    pub(crate) s2x: f64,
    pub(crate) s2y: f64,
    pub(crate) s2z: f64,
    pub(crate) cx: f64,
    pub(crate) cy: f64,
}

#[derive(Clone, Copy)]
pub struct Hypertile3D2b {
    pub(crate) pa: f64,
    pub(crate) cx: f64,
    pub(crate) c2: f64,
    pub(crate) c2x: f64,
    pub(crate) s2x: f64,
    pub(crate) s2y: f64,
    pub(crate) s2z: f64,
    pub(crate) h: f64,
}

#[derive(Clone, Copy)]
pub struct Glitchy1 {
    pub(crate) scale: [f64; 3],
    pub(crate) shift: [f64; 3],
    pub(crate) n: [i32; 3],
    pub(crate) width: f64,
    pub(crate) seed: i32,
    pub(crate) u: f64,
    pub(crate) v: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) k: f64,
}

#[derive(Clone, Copy)]
pub struct Glitchy2Quad {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) shiftx: f64,
    pub(crate) shifty: f64,
    pub(crate) re: [f64; 4],
    pub(crate) im: [f64; 4],
    pub(crate) pz_sin: f64,
    pub(crate) pz_cos: f64,
}

#[derive(Clone, Copy)]
pub struct Glitchy2 {
    pub(crate) mode: i32,
    pub(crate) quads: [Glitchy2Quad; 4],
}

#[derive(Clone, Copy)]
pub struct PRose3D {
    pub(crate) l: f64,
    pub(crate) k: f64,
    pub(crate) c: f64,
    pub(crate) z1: f64,
    pub(crate) z2: f64,
    pub(crate) ref_sc: f64,
    pub(crate) opt: f64,
    pub(crate) opt_sc: f64,
    pub(crate) opt3: f64,
    pub(crate) transp: f64,
    pub(crate) dist: f64,
    pub(crate) wagsc: f64,
    pub(crate) crvsc: f64,
    pub(crate) f: f64,
    pub(crate) wigsc: f64,
    pub(crate) offset: f64,
    pub(crate) cycle: f64,
}

#[derive(Clone, Copy)]
pub struct CheckerboardWf {
    pub(crate) position: f64,
    pub(crate) size: f64,
    pub(crate) axis: i32,
    pub(crate) displ_amount: f64,
    pub(crate) checker_color1: f64,
    pub(crate) checker_color2: f64,
    pub(crate) side_color: f64,
    pub(crate) checker_size: f64,
    pub(crate) with_sides: i32,
    pub(crate) side_prob: f64,
    pub(crate) max_checks: i32,
}

#[derive(Clone, Copy)]
pub struct JuliaScope3Db {
    pub(crate) power: f64,
    pub(crate) abs_power: i32,
    pub(crate) c_power: f64,
    pub(crate) r_type: i32,
    pub(crate) warp: f64,
    pub(crate) za: f64,
    pub(crate) zb: f64,
    pub(crate) zamount: f64,
    pub(crate) zdist: f64,
    pub(crate) mode: i32,
    pub(crate) wave1: f64,
    pub(crate) wave2: f64,
}

#[derive(Clone, Copy)]
pub struct Vibration2 {
    pub(crate) dir: f64,
    pub(crate) angle: f64,
    pub(crate) freq: f64,
    pub(crate) amp: f64,
    pub(crate) phase: f64,
    pub(crate) dir2: f64,
    pub(crate) angle2: f64,
    pub(crate) freq2: f64,
    pub(crate) amp2: f64,
    pub(crate) phase2: f64,
    pub(crate) dm: f64,
    pub(crate) dmfreq: f64,
    pub(crate) tm: f64,
    pub(crate) tmfreq: f64,
    pub(crate) fm: f64,
    pub(crate) fmfreq: f64,
    pub(crate) am: f64,
    pub(crate) amfreq: f64,
    pub(crate) d2m: f64,
    pub(crate) d2mfreq: f64,
    pub(crate) t2m: f64,
    pub(crate) t2mfreq: f64,
    pub(crate) f2m: f64,
    pub(crate) f2mfreq: f64,
    pub(crate) a2m: f64,
    pub(crate) a2mfreq: f64,
}

#[derive(Clone, Copy)]
pub struct DcGnarly {
    pub(crate) mode: i32,
    pub(crate) scalex: f64,
    pub(crate) scaley: f64,
    pub(crate) freqx1: f64,
    pub(crate) freqy1: f64,
    pub(crate) freqx2: f64,
    pub(crate) freqy2: f64,
    pub(crate) freqx3: f64,
    pub(crate) freqy3: f64,
    pub(crate) dc: i32,
    pub(crate) color1: f64,
    pub(crate) color2: f64,
    pub(crate) fmag: f64,
    pub(crate) distort: f64,
    pub(crate) blur: f64,
    pub(crate) scale_z: f64,
    pub(crate) offset_z: f64,
    pub(crate) reset_z: i32,
}

#[derive(Clone, Copy)]
pub struct DcKaleidotile {
    pub(crate) q: f64,
    pub(crate) w: f64,
    pub(crate) e: f64,
    pub(crate) r: f64,
    pub(crate) t: f64,
    pub(crate) c11: f64,
    pub(crate) c12: f64,
    pub(crate) c21: f64,
    pub(crate) c22: f64,
}

#[derive(Clone, Copy)]
pub struct NgonVar {
    pub(crate) circle: f64,
    pub(crate) corners: f64,
    pub(crate) power: f64,
    pub(crate) sides: f64,
}

#[derive(Clone, Copy)]
pub struct Gridout3D {
    pub(crate) xx: f64,
    pub(crate) yy: f64,
    pub(crate) xa: f64,
    pub(crate) xb: f64,
    pub(crate) xc: f64,
    pub(crate) xd: f64,
    pub(crate) xe: f64,
    pub(crate) xf: f64,
    pub(crate) xg: f64,
    pub(crate) xh: f64,
    pub(crate) ya: f64,
    pub(crate) yb: f64,
    pub(crate) yc: f64,
    pub(crate) yd: f64,
    pub(crate) ye: f64,
    pub(crate) yf: f64,
    pub(crate) yg: f64,
    pub(crate) yh: f64,
    pub(crate) za: f64,
    pub(crate) zb: f64,
    pub(crate) zc: f64,
    pub(crate) zd: f64,
    pub(crate) ze: f64,
    pub(crate) zf: f64,
    pub(crate) zg: f64,
    pub(crate) zh: f64,
}

#[derive(Clone, Copy)]
pub struct Rhodonea {
    pub(crate) k: f64,
    pub(crate) radial_offset: f64,
    pub(crate) inner_mode: i32,
    pub(crate) outer_mode: i32,
    pub(crate) inner_spread: f64,
    pub(crate) outer_spread: f64,
    pub(crate) inner_spread_ratio: f64,
    pub(crate) outer_spread_ratio: f64,
    pub(crate) spread_split: f64,
    pub(crate) cycles: f64,
    pub(crate) cycles_to_close: f64,
    pub(crate) cycle_offset: f64,
    pub(crate) metacycle_expansion: f64,
    pub(crate) fill: f64,
}

#[derive(Clone, Copy)]
pub struct Hourglass3D {
    pub(crate) kx: f64,
    pub(crate) ky: f64,
    pub(crate) kz: f64,
    pub(crate) h: f64,
    pub(crate) hb: f64,
    pub(crate) limit: i32,
    pub(crate) zero: i32,
}

#[derive(Clone, Copy)]
pub struct JubiQ {
    pub(crate) power: i32,
    pub(crate) abs_n: i32,
    pub(crate) c_n: f64,
    pub(crate) abs_power: f64,
    pub(crate) c_power: f64,
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) c: f64,
    pub(crate) d: f64,
    pub(crate) e: f64,
    pub(crate) f: f64,
    pub(crate) qa: [f64; 4],
    pub(crate) qb: [f64; 4],
    pub(crate) qc: [f64; 4],
    pub(crate) qd: [f64; 4],
    pub(crate) zmode: i32,
}

#[derive(Clone, Copy)]
pub struct ExpMulti {
    pub(crate) re: f64,
    pub(crate) im: f64,
    pub(crate) re_add: f64,
    pub(crate) im_add: f64,
    pub(crate) sqr: f64,
    pub(crate) asech: f64,
    pub(crate) acosech: f64,
    pub(crate) acoth: f64,
}

#[derive(Clone, Copy)]
pub struct NPolar {
    pub(crate) parity: i32,
    pub(crate) nnz: i32,
    pub(crate) is_odd: i32,
    pub(crate) abs_n: i32,
    pub(crate) cn: f64,
}

#[derive(Clone, Copy)]
pub struct STwin {
    pub(crate) distort: f64,
    pub(crate) offset_xy: f64,
    pub(crate) offset_x2: f64,
    pub(crate) offset_y2: f64,
}

#[derive(Clone, Copy)]
pub struct PostBWraps2 {
    pub(crate) cellsize: f64,
    pub(crate) inner_twist: f64,
    pub(crate) outer_twist: f64,
    pub(crate) g2: f64,
    pub(crate) r2: f64,
    pub(crate) rfactor: f64,
}

#[derive(Clone, Copy)]
pub struct ConeVar {
    pub(crate) radius1: f64,
    pub(crate) radius2: f64,
    pub(crate) size1: f64,
    pub(crate) size2: f64,
    pub(crate) ywave: f64,
    pub(crate) xwave: f64,
    pub(crate) height: f64,
    pub(crate) warp: f64,
    pub(crate) weight: f64,
}

#[derive(Clone, Copy)]
pub struct Disc3 {
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) c: f64,
    pub(crate) d: f64,
    pub(crate) e: f64,
    pub(crate) f: f64,
    pub(crate) g: f64,
    pub(crate) h: f64,
}

#[derive(Clone, Copy)]
pub struct AttractorFlow {
    pub(crate) attractor_mode: i32,
    pub(crate) wave_mode: i32,
    pub(crate) z_mode: i32,
    pub(crate) y_scale: f64,
    pub(crate) x_scale: f64,
    pub(crate) z_scale: f64,
    pub(crate) x_amplitude: f64,
    pub(crate) y_amplitude: f64,
    pub(crate) z_amplitude: f64,
    pub(crate) freq_x: f64,
    pub(crate) freq_y: f64,
    pub(crate) phase_x: f64,
    pub(crate) phase_y: f64,
}

#[derive(Clone, Copy)]
pub struct Oscilloscope {
    pub(crate) separation: f64,
    pub(crate) frequency: f64,
    pub(crate) amplitude: f64,
    pub(crate) damping: f64,
}

#[derive(Clone, Copy)]
pub struct Oscilloscope2 {
    pub(crate) separation: f64,
    pub(crate) frequencyx: f64,
    pub(crate) frequencyy: f64,
    pub(crate) amplitude: f64,
    pub(crate) perturbation: f64,
    pub(crate) damping: f64,
}

#[derive(Clone, Copy)]
pub struct PostBulbTorusCrop {
    pub(crate) power1: f64,
    pub(crate) power2: f64,
    pub(crate) iterations: i32,
    pub(crate) bailout: f64,
    pub(crate) scalex: f64,
    pub(crate) scaley: f64,
    pub(crate) scalez: f64,
    pub(crate) pcolor: f64,
}

#[derive(Clone, Copy)]
pub struct MinkQM {
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) c: f64,
    pub(crate) dd: f64,
    pub(crate) e: f64,
    pub(crate) f: i32,
}

#[derive(Clone, Copy)]
pub struct CropTriangle {
    pub(crate) x1: f64,
    pub(crate) y1: f64,
    pub(crate) x2: f64,
    pub(crate) y2: f64,
    pub(crate) x3: f64,
    pub(crate) y3: f64,
}

#[derive(Clone, Copy)]
pub struct CircleLinear {
    pub(crate) sc: f64,
    pub(crate) k: f64,
    pub(crate) dens1: f64,
    pub(crate) dens2: f64,
    pub(crate) reverse: f64,
    pub(crate) seed: i32,
}

#[derive(Clone, Copy)]
pub struct YZVar {
    pub(crate) hypergon: f64,
    pub(crate) hypergon_n: i32,
    pub(crate) hypergon_r: f64,
    pub(crate) star: f64,
    pub(crate) star_n: i32,
    pub(crate) star_slope: f64,
    pub(crate) lituus: f64,
    pub(crate) lituus_a: f64,
    pub(crate) super_v: f64,
    pub(crate) super_m: f64,
    pub(crate) super_n1: f64,
    pub(crate) super_n2: f64,
    pub(crate) super_n3: f64,
}

#[derive(Clone, Copy)]
pub struct GDOffs {
    pub(crate) delta_x: f64,
    pub(crate) delta_y: f64,
    pub(crate) area_x: f64,
    pub(crate) area_y: f64,
    pub(crate) center_x: f64,
    pub(crate) center_y: f64,
    pub(crate) gamma: i32,
    pub(crate) square: i32,
}

#[derive(Clone, Copy)]
pub struct CombiMirror {
    pub(crate) vmirror: f64,
    pub(crate) vmove: f64,
    pub(crate) hmirror: f64,
    pub(crate) hmove: f64,
    pub(crate) zmirror: f64,
    pub(crate) zmove: f64,
    pub(crate) pmirror: f64,
    pub(crate) pmovex: f64,
    pub(crate) pmovey: f64,
    pub(crate) vcolorshift: f64,
    pub(crate) hcolorshift: f64,
    pub(crate) zcolorshift: f64,
    pub(crate) pcolorshift: f64,
}

#[derive(Clone, Copy)]
pub struct SuperShape {
    pub(crate) rnd: f64,
    pub(crate) m: f64,
    pub(crate) n1: f64,
    pub(crate) n2: f64,
    pub(crate) n3: f64,
    pub(crate) holes: f64,
}

#[derive(Clone, Copy)]
pub struct Projective {
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) c: f64,
    pub(crate) a1: f64,
    pub(crate) b1: f64,
    pub(crate) c1: f64,
    pub(crate) a2: f64,
    pub(crate) b2: f64,
    pub(crate) c2: f64,
}

#[derive(Clone, Copy)]
pub struct QOde {
    pub(crate) c: [f64; 12],
}

#[derive(Clone, Copy)]
pub struct PostAsurfCrop {
    pub(crate) iterations: i32,
    pub(crate) bailout: f64,
    pub(crate) scalex: f64,
    pub(crate) scaley: f64,
    pub(crate) scalez: f64,
    pub(crate) pcolor: f64,
    pub(crate) mode: i32,
    pub(crate) angle: f64,
    pub(crate) rot_x: f64,
    pub(crate) rot_y: f64,
    pub(crate) rot_z: f64,
    pub(crate) min_rr: f64,
    pub(crate) max_rr: f64,
}

#[derive(Clone, Copy)]
pub struct ChaosCubes {
    pub(crate) mode: i32,
    pub(crate) mode7_a: i32,
    pub(crate) mode7_b: i32,
    pub(crate) depth: i32,
    pub(crate) twist_x: f64,
    pub(crate) twist_y: f64,
    pub(crate) twist_z: f64,
    pub(crate) scale_x: f64,
    pub(crate) scale_y: f64,
    pub(crate) scale_z: f64,
    pub(crate) offset: f64,
    pub(crate) rot_x: f64,
    pub(crate) rot_y: f64,
    pub(crate) rot_z: f64,
    pub(crate) invert: i32,
    pub(crate) julia: i32,
    pub(crate) color_mode: i32,
    pub(crate) color_speed: f64,
    pub(crate) sphere_invert: i32,
    pub(crate) sphere_radius: f64,
}

#[derive(Clone, Copy)]
pub struct PolySurf {
    pub(crate) c: f64,
    pub(crate) mirror_x: i32,
    pub(crate) mirror_y: i32,
    pub(crate) mirror_z: i32,
    pub(crate) julia: i32,
    pub(crate) julia_x: f64,
    pub(crate) julia_y: f64,
    pub(crate) julia_z: f64,
    pub(crate) enable_fold: i32,
    pub(crate) fold_x: f64,
    pub(crate) fold_y: f64,
    pub(crate) rot_x: f64,
    pub(crate) rot_y: f64,
    pub(crate) rot_z: f64,
    pub(crate) enable_offset: i32,
    pub(crate) offset_x: f64,
    pub(crate) offset_y: f64,
    pub(crate) offset_z: f64,
    pub(crate) enable_invert: i32,
    pub(crate) invert_radius: f64,
    pub(crate) color_mode: i32,
    pub(crate) color_speed: f64,
}

#[derive(Clone, Copy)]
pub struct TruchetFill {
    pub(crate) exponent: f64,
    pub(crate) width: f64,
    pub(crate) seed: f64,
}

#[derive(Clone, Copy)]
pub struct TruchetHexFill {
    pub(crate) n: i32,
    pub(crate) flipx: i32,
    pub(crate) flipy: i32,
    pub(crate) spreadx: f64,
    pub(crate) spready: f64,
    pub(crate) seed: i32,
}

#[derive(Clone, Copy)]
pub struct Truchet2 {
    pub(crate) exponent1: f64,
    pub(crate) exponent2: f64,
    pub(crate) width1: f64,
    pub(crate) width2: f64,
    pub(crate) scale: f64,
    pub(crate) seed: f64,
    pub(crate) inverse: i32,
}

#[derive(Clone, Copy)]
pub struct Mandelbox2D {
    pub(crate) mode: i32,
    pub(crate) iterations: i32,
    pub(crate) scale: f64,
    pub(crate) fold_limit: f64,
    pub(crate) min_radius: f64,
    pub(crate) fixed_radius: f64,
    pub(crate) rotation: f64,
    pub(crate) julia_mode: i32,
    pub(crate) julia_x: f64,
    pub(crate) julia_y: f64,
    pub(crate) coloring_mode: i32,
    pub(crate) color_speed: f64,
}

#[derive(Clone, Copy)]
pub struct Minkowskope {
    pub(crate) separation: f64,
    pub(crate) frequencyx: f64,
    pub(crate) frequencyy: f64,
    pub(crate) amplitude: f64,
    pub(crate) perturbation: f64,
    pub(crate) damping: f64,
}

#[derive(Clone, Copy)]
pub struct GlynnSim1 {
    pub(crate) radius: f64,
    pub(crate) radius1: f64,
    pub(crate) phi1: f64,
    pub(crate) thickness: f64,
    pub(crate) pow: f64,
    pub(crate) contrast: f64,
}

#[derive(Clone, Copy)]
pub struct GlynnSim2B {
    pub(crate) radius: f64,
    pub(crate) thickness: f64,
    pub(crate) contrast: f64,
    pub(crate) pow: f64,
    pub(crate) phi1: f64,
    pub(crate) phi2: f64,
    pub(crate) rot_x: f64,
    pub(crate) rot_y: f64,
    pub(crate) rot_z: f64,
    pub(crate) offset_z: f64,
    pub(crate) scale_x: f64,
    pub(crate) scale_y: f64,
    pub(crate) scale_z: f64,
    pub(crate) shear_xy: f64,
    pub(crate) shear_xz: f64,
    pub(crate) shear_yx: f64,
    pub(crate) shear_yz: f64,
    pub(crate) shear_zx: f64,
    pub(crate) shear_zy: f64,
    pub(crate) circle_rot_x: f64,
    pub(crate) circle_rot_y: f64,
    pub(crate) circle_thickness_z: f64,
    pub(crate) color_mode: i32,
    pub(crate) fixed_hue: f64,
    pub(crate) z_hue_scale: f64,
    pub(crate) random_hue_amount: f64,
}

#[derive(Clone, Copy)]
pub struct SuperShape3D {
    pub(crate) rho: f64,
    pub(crate) phi: f64,
    pub(crate) m1: f64,
    pub(crate) m2: f64,
    pub(crate) a1: f64,
    pub(crate) a2: f64,
    pub(crate) b1: f64,
    pub(crate) b2: f64,
    pub(crate) n1_1: f64,
    pub(crate) n1_2: f64,
    pub(crate) n2_1: f64,
    pub(crate) n2_2: f64,
    pub(crate) n3_1: f64,
    pub(crate) n3_2: f64,
    pub(crate) spiral: f64,
    pub(crate) toroidmap: i32,
}

#[derive(Clone, Copy)]
pub struct BusyBrad {
    pub(crate) mode: i32,
    pub(crate) grid_size: f64,
    pub(crate) x_offset: f64,
    pub(crate) y_offset: f64,
    pub(crate) spin: f64,
    pub(crate) twist: f64,
    pub(crate) space: f64,
    pub(crate) n: i32,
    pub(crate) mod_spin_strength: f64,
    pub(crate) mod_twist_strength: f64,
    pub(crate) sensen_post_effect: i32,
    pub(crate) sensen_fold: f64,
}

#[derive(Clone, Copy)]
pub struct CutWood {
    pub(crate) x0: f64,
    pub(crate) y0: f64,
    pub(crate) noise_freq: f64,
    pub(crate) noise_smoothing: f64,
    pub(crate) line_count: f64,
    pub(crate) line_width: f64,
    pub(crate) mode: i32,
    pub(crate) zoom: f64,
    pub(crate) invert: i32,
}

#[derive(Clone, Copy)]
pub struct RingSubFlame {
    pub(crate) plan: usize,
    pub(crate) scale: f64,
    pub(crate) cosa: f64,
    pub(crate) sina: f64,
    pub(crate) offset: [f64; 3],
    pub(crate) colorscale_z: f64,
    pub(crate) color_mode: i8,
    pub(crate) hide: i32,
    pub(crate) radius: f64,
    pub(crate) radius1: f64,
    pub(crate) radius2: f64,
    pub(crate) gamma: f64,
    pub(crate) contrast: f64,
    pub(crate) abs_pow: f64,
    pub(crate) cropradius: f64,
    pub(crate) ca: f64,
    pub(crate) zero: i32,
}

#[derive(Clone, Copy)]
pub enum VariationKind {
    StrangeAttractor,
    Linear3D,
    Affine3D(Affine3D),
    Spherical3D,
    Spherical,
    Cylinder,
    NBlur {
        edges: i32,
        stripes: i32,
        ratio_stripes: f64,
        hole: f64,
        circle: bool,
        linear: bool,
        equal: bool,
        exact_calc: bool,
        highlight: f64,
    },
    RadialBlur {
        angle: f64,
    },
    Curl {
        c1: f64,
        c2: f64,
    },
    GaussianBlur,
    Splits {
        x: f64,
        y: f64,
        lshear: f64,
        rshear: f64,
        ushear: f64,
        dshear: f64,
    },
    Waves,
    Bubble,
    LazySusan {
        space: f64,
        twist: f64,
        spin: f64,
        center: [f64; 2],
    },
    BWraps7 {
        cell: f64,
        space: f64,
        gain: f64,
        twist: [f64; 2],
    },
    Spiral,
    Pdj {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
    },
    Disc,
    Hemisphere,
    Swirl,
    Rectangles {
        x: f64,
        y: f64,
    },
    Curl3D {
        cx: f64,
        cy: f64,
        cz: f64,
    },
    Heart,
    Horseshoe,
    Cross,
    Bipolar {
        shift: f64,
    },
    EJulia {
        power: i32,
    },
    Acosh,
    Acoth,
    SqrtAtanh,
    MobiusDragon {
        divisor: [f64; 2],
        spread: [f64; 3],
        offset: [f64; 2],
        log_spread: f64,
        line_enable: bool,
        line_weight: f64,
        mag_color: bool,
        mag_color_scale: f64,
        iterations: u8,
    },
    Xerf,
    Glynnia,
    Waves22(Waves22),
    Waves2B(Waves2B),
    Waves23D {
        freq: f64,
        scale: f64,
    },
    Waves3([f64; 6]),
    Waves3Wf(Waves3Wf),
    Spherical3DWf {
        invert: bool,
        exponent: f64,
        regular_form: bool,
    },
    ZTranslate,
    PreBlur3D,
    PreWaves22(Waves22),
    Waves2Radial {
        scales: [f64; 2],
        frequencies: [f64; 2],
        inner: f64,
        outer: f64,
    },
    WaveBlur {
        count: i32,
        phase: f64,
        amplitude_z: f64,
        damping_z: f64,
        direct_color: bool,
        color_scale: f64,
        color_offset: f64,
    },
    DcCarpet {
        origin: f64,
    },
    DcCylinder2 {
        offset: f64,
        angle: f64,
        scale: f64,
        x: f64,
        y: f64,
        blur: f64,
    },
    Waves2 {
        sx: f64,
        sy: f64,
        fx: f64,
        fy: f64,
    },
    Square,
    Mobius {
        coeffs: [f64; 8],
    },
    PlusRecip {
        re: f64,
        im: f64,
    },
    PrePostCirclize {
        sides: f64,
        rotation: f64,
        reverse: bool,
    },
    Modulus {
        limits: [f64; 2],
    },
    PrePostMobius {
        coeffs: [f64; 8],
    },
    W {
        angle: f64,
        hypergon: [f64; 3],
        star: [f64; 3],
        lituus: [f64; 2],
        supershape: [f64; 5],
    },
    Hole2 {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        inside: bool,
        shape: u8,
    },
    PreSpherical,
    PreSphericalEnforced,
    PreZScale,
    PreZTranslate,
    ZCone,
    ZScale,
    BTransform {
        rotate: f64,
        power: i32,
        r#move: f64,
        split: f64,
    },
    Loonie,
    Eyefish,
    Rays,
    BSwirl {
        r#in: f64,
        out: f64,
    },
    SphericalN {
        power: f64,
        dist: f64,
    },
    Whorl {
        inside: f64,
        outside: f64,
    },
    Shredlin {
        xdistance: f64,
        xwidth: f64,
        ydistance: f64,
        ywidth: f64,
    },
    EMotion {
        r#move: f64,
        rotate: f64,
    },
    Butterfly,
    Julia3DZ {
        power: i32,
    },
    PostRBlur {
        s2: f64,
        offset: f64,
        center_x: f64,
        center_y: f64,
    },
    PostCurl {
        c1: f64,
        c2: f64,
    },
    PreCircleCrop {
        radius: f64,
        x: f64,
        y: f64,
        c_a: f64,
        zero: i32,
    },
    JuliaN2 {
        power: i32,
        abs_n: i32,
        c_n: f64,
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        e: f64,
        f: f64,
    },
    PostLogTile2 {
        spreadx: f64,
        spready: f64,
        spreadz: f64,
    },
    CPow {
        r: f64,
        i: f64,
        power: f64,
    },
    Log,
    Polar2,
    Flux {
        spread: f64,
    },
    PostTrig(PostTrig),
    LazyTravis {
        spin_in: f64,
        spin_out: f64,
        space: f64,
    },
    Polar,
    PostZTranslateWf,
    Acosech,
    Arch,
    PreRecip(PreRecip),
    PreBWraps2 {
        cellsize: f64,
        inner_twist: f64,
        outer_twist: f64,
        g2: f64,
        r2: f64,
        rfactor: f64,
    },
    Circlize {
        hole: f64,
    },
    Truchet(Truchet),
    Kaleidoscope {
        pull: f64,
        rotate: f64,
        line_up: f64,
        x: f64,
        y: f64,
    },
    Cos,
    PostRotateX,
    PostRotateY,
    Squish {
        power: i32,
        inv_power: f64,
    },
    Unpolar,
    Julia,
    SineBlur {
        power: f64,
    },
    Falloff2(Falloff2),
    PostFalloff2(Falloff2),
    Falloff3(Falloff3),
    PreFalloff3(Falloff3),
    PostFalloff3(Falloff3),
    Synth(Synth),
    Grid3DWf(Grid3DWf),
    PostGrid3DWf(Grid3DWf),
    PlaneWf(PlaneWf),
    Loonie2 {
        sides: i32,
        star: f64,
        circle: f64,
    },
    CircleRand {
        sc: f64,
        dens: f64,
        x: f64,
        y: f64,
        seed: i32,
    },
    Scrambly {
        l: i32,
        seed: i32,
        byrows: i32,
        cellsize: f64,
    },
    BCollide {
        num: i32,
        a: f64,
    },
    Rays1,
    Waffle {
        slices: i32,
        xthickness: f64,
        ythickness: f64,
        rotation: f64,
    },
    Rippled,
    Ripple(Ripple),
    BMod {
        radius: f64,
        distance: f64,
    },
    TwoFace,
    Murl2 {
        c: f64,
        power: i32,
    },
    Flatten,
    Inversion(Inversion),
    PostSmartCrop(PostSmartCrop),
    PostPointCrop {
        offset: [f64; 3],
        width: [f64; 3],
        hide: bool,
        restore: bool,
    },
    PostCircleCrop {
        center: [f64; 2],
        radius: f64,
        scatter: f64,
        hide: bool,
    },
    PostMirror {
        axis: [bool; 3],
        shift: [f64; 3],
        scale: [f64; 2],
        color_shift: [f64; 3],
    },
    PreMirror {
        axis: [bool; 3],
        shift: [f64; 3],
        scale: [f64; 2],
        color_shift: [f64; 3],
    },
    PostSpherical,
    PostInflateZ,
    PostCurl3D {
        cx: f64,
        cy: f64,
        cz: f64,
    },
    NativePostCurl3D {
        cx: f64,
        cy: f64,
        cz: f64,
    },
    PostWaves2B(Waves2B),
    PostWaves23D {
        freq: f64,
        scale: f64,
    },
    PostWaves2 {
        sx: f64,
        sy: f64,
        fx: f64,
        fy: f64,
    },
    PostMobius {
        coeffs: [f64; 8],
    },
    PostLinear3D,
    PostBlob3D {
        low: f64,
        high: f64,
        waves: f64,
    },
    PostHypertile3D2 {
        pa: f64,
        cx: f64,
        c2: f64,
        c2x: f64,
        s2x: f64,
        s2y: f64,
        s2z: f64,
    },
    PostSplits {
        x: f64,
        y: f64,
        lshear: f64,
        rshear: f64,
        ushear: f64,
        dshear: f64,
    },
    PostPointSymmetry {
        centre: [f64; 2],
        order: usize,
        colorshift: f64,
    },
    PreAuger {
        freq: f64,
        weight: f64,
        sym: f64,
        scale: f64,
    },
    Auger {
        freq: f64,
        weight: f64,
        sym: f64,
        scale: f64,
    },
    PostAuger {
        freq: f64,
        weight: f64,
        sym: f64,
        scale: f64,
    },
    Blob3D {
        low: f64,
        high: f64,
        waves: f64,
    },
    Extrude {
        root_face: f64,
    },
    FlowerDb {
        petals: f64,
        petal_split: f64,
        petal_spread: f64,
        stem_thickness: f64,
        stem_length: f64,
        petal_fold_strength: f64,
        petal_fold_radius: f64,
    },
    GlynnSim2 {
        radius: f64,
        thickness: f64,
        contrast: f64,
        phi10: f64,
        gamma: f64,
        delta: f64,
        abs_pow: f64,
    },
    LazyJess {
        n: i32,
        spin: f64,
        space: f64,
        vertex: f64,
        sin_vertex: f64,
        pie_slice: f64,
        half_slice: f64,
        corner_rotation: f64,
    },
    EscapeFract(EscapeFract),
    Hypertile3D2 {
        pa: f64,
        cx: f64,
        c2: f64,
        c2x: f64,
        s2x: f64,
        s2y: f64,
        s2z: f64,
    },
    Poincare3D {
        cx: f64,
        cy: f64,
        cz: f64,
        c2: f64,
        c2x: f64,
        c2y: f64,
        c2z: f64,
        s2x: f64,
        s2y: f64,
        s2z: f64,
    },
    Ovoid3D {
        x: f64,
        y: f64,
        z: f64,
    },
    Taurus {
        r: f64,
        n: f64,
        inv: f64,
        sor: f64,
    },
    BubbleT3D {
        number_of_stripes: i32,
        ratio_of_stripes: f64,
        angle_of_hole: f64,
        exponent_z: f64,
        symmetry_z: i32,
        modus_blur: i32,
        ang_hole_comp: f64,
        ang_strip1: f64,
        ang_strip2: f64,
        inv_hole: bool,
        s: f64,
        c: f64,
    },
    BrownianJs {
        level: i32,
        variation: f64,
        seed: i32,
        line_thickness: f64,
        point_thickness: f64,
        line_threshold: f64,
        point_threshold: f64,
    },
    ObjMeshWf {
        scale: [f64; 3],
        offset: [f64; 3],
    },
    ObjMeshPrimitiveWf {
        primitive: i32,
        scale: [f64; 3],
        offset: [f64; 3],
        subdiv_level: i32,
        subdiv_smooth_passes: i32,
        subdiv_smooth_lambda: f64,
        subdiv_smooth_mu: f64,
    },
    ParPlot2dWf {
        x_formula: usize,
        y_formula: usize,
        z_formula: usize,
        umin: f64,
        du: f64,
        vmin: f64,
        dv: f64,
        params: [f64; 6],
        direct_color: i32,
        color_mode: i32,
        solid: i32,
    },
    PolarPlot3dWf {
        formula: Option<usize>,
        tmin: f64,
        dt: f64,
        umin: f64,
        du: f64,
        rmin: f64,
        dr: f64,
        cylindrical: i32,
        params: [f64; 6],
        direct_color: i32,
        color_mode: i32,
    },
    YPlot3dWf {
        formula: Option<usize>,
        xmin: f64,
        dx: f64,
        ymin: f64,
        dy: f64,
        zmin: f64,
        dz: f64,
        params: [f64; 6],
        direct_color: i32,
        color_mode: i32,
    },
    SubFlameWf {
        plan: usize,
        scale: f64,
        cosa: f64,
        sina: f64,
        offset: [f64; 3],
        colorscale_z: f64,
        color_mode: i8,
    },
    Linear,
    Crackle {
        cellsize: f64,
        power: f64,
        distort: f64,
        scale: f64,
        z: f64,
    },
    BWRands(BWRands),
    PostBWRands(BWRands),
    JuliaScope {
        power: i32,
        abs_power: i32,
        c_power: f64,
    },
    Voron {
        k: f64,
        step: f64,
        num: i32,
        xseed: i32,
        yseed: i32,
    },
    PostVoron {
        k: f64,
        step: f64,
        num: i32,
        xseed: i32,
        yseed: i32,
    },
    DcCube {
        colors: [f64; 6],
        scale: [f64; 3],
    },
    Split {
        xsize: f64,
        ysize: f64,
    },
    Hypertile3D1 {
        pa: f64,
        r: f64,
        c2: f64,
        s2z: f64,
    },
    Bubble2 {
        x: f64,
        y: f64,
        z: f64,
    },
    PreWave3DWf {
        axis: u8,
        wavelen: f64,
        phase: f64,
        damping: f64,
        centre: [f64; 3],
    },
    PostNoopPreWave3DWf,
    CurlSp {
        power: f64,
        power_inv: f64,
        c1: f64,
        c2: f64,
        c2_x2: f64,
        sx: f64,
        sy: f64,
        dc_adjust: f64,
    },
    ZScaleWf {
        ztranslate: f64,
    },
    PostZScaleWf {
        ztranslate: f64,
    },
    DcCarpet3D(DcCarpet3D),
    Mobiq(Mobiq),
    PreMobiq(Mobiq),
    PostMobiq(Mobiq),
    Mobius3DWithInverse(Mobius3DWithInverse),
    PreMobius3DWithInverse(Mobius3DWithInverse),
    PostMobius3DWithInverse(Mobius3DWithInverse),
    NormalMandelbox3dCrop(PostMandelbox3dCrop),
    MobiusN(MobiusN),
    PostMobiusN(MobiusN),
    Square3D,
    TruchetAE(TruchetAE),
    ECollide {
        num: i32,
        a: f64,
    },
    Wedge {
        angle: f64,
        hole: f64,
        count: i32,
        swirl: f64,
    },
    Epispiral {
        n: f64,
        thickness: f64,
        holes: f64,
    },
    Separation {
        x: f64,
        xinside: f64,
        y: f64,
        yinside: f64,
    },
    Fan2 {
        x: f64,
        y: f64,
    },
    Diamond,
    Popcorn,
    Blur,
    Blur3D,
    PreBlur,
    PreCurl {
        c1: f64,
        c2: f64,
    },
    Scry,
    Scry2 {
        sides: i32,
        star: f64,
        circle: f64,
    },
    Line {
        delta: f64,
        phi: f64,
    },
    Crop {
        post: bool,
        bounds: [f64; 4],
        scatter: f64,
        zero: bool,
    },
    JuliaN {
        power: i32,
        dist: f64,
    },
    Julia3D {
        power: i32,
    },
    Foci,
    CSin {
        stretch: f64,
    },
    Eclipse {
        shift: f64,
    },
    Elliptic {
        mirror: bool,
    },
    JacCn {
        k: f64,
    },
    XTrb(XTrb),
    Squarize,
    DcDModulus(DcDModulus),
    Intersection(Intersection),
    LinearT3D {
        pow: [f64; 3],
    },
    StarBlur {
        power: i32,
        range: f64,
    },
    Circlize2 {
        hole: f64,
    },
    Murl {
        c: f64,
        power: i32,
    },
    Boarders2 {
        c: f64,
        left: f64,
        right: f64,
    },
    PreBoarders2 {
        c: f64,
        left: f64,
        right: f64,
    },
    CropNormal {
        bounds: [f64; 4],
        scatter: f64,
        zero: bool,
    },
    Handkerchief,
    Rays2,
    Ortho {
        in_p: f64,
        out_p: f64,
    },
    CylinderApo,
    Hyperbolic,
    TanhVar,
    ESwirl {
        in_p: f64,
        out_p: f64,
    },
    Butterfly3D,
    SphereNja {
        shift: [f64; 3],
        stretch: f64,
    },
    PostHeat(PostHeat),
    Target {
        even: f64,
        odd: f64,
        size: f64,
    },
    Asteria {
        alpha: f64,
    },
    GlynnSim3 {
        radius: f64,
        thickness: f64,
        contrast: f64,
        pow: f64,
    },
    JuliaQ {
        power: i32,
        divisor: i32,
    },
    Escher {
        beta: f64,
    },
    DcCylinder {
        offset: f64,
        angle: f64,
        scale: f64,
        x: f64,
        y: f64,
        blur: f64,
    },
    DcPerlin(DcPerlin),
    PostDcPerlin(DcPerlin),
    TqMirror(TqMirror),
    PrePostAffine(PrePostAffine),
    PostAxisSymmetryWf(PostAxisSymmetryWf),
    BubbleWf,
    Waves23 {
        scalex: f64,
        scaley: f64,
        freqx: f64,
        freqy: f64,
    },
    PreSinusoidal3D,
    PowerVar,
    Parabola {
        width: f64,
        height: f64,
    },
    Onion {
        centre_x: f64,
        centre_y: f64,
    },
    Spirograph(Spirograph),
    Octagon {
        x: f64,
        y: f64,
        z: f64,
        mode: i32,
    },
    PostAffine3D(Affine3D),
    Shredded(Shredded),
    Checks {
        x: f64,
        y: f64,
        size: f64,
        rnd: f64,
    },
    FDisc(FDisc),
    BBox3D {
        d: [f64; 3],
        r: f64,
    },
    PostColorScaleWf(PostColorScaleWf),
    Onion2(Onion2),
    Sph3D {
        x: f64,
        y: f64,
        z: f64,
    },
    DevilWarp(DevilWarp),
    Parallel(ParallelVar),
    PhoenixJulia {
        power: f64,
        dist: f64,
        x_distort: f64,
        y_distort: f64,
    },
    Glynnia3 {
        rscale: f64,
        dscale: f64,
        rthresh: f64,
        ythresh: f64,
    },
    Collideoscope {
        a: f64,
        num: i32,
    },
    PointGrid3DWf(PointGrid3DWf),
    PostSpinZ,
    PreSpinZ,
    Secant2,
    Csc,
    Sec,
    Sech,
    SinVar,
    Sinusoidal,
    TanVar,
    Fisheye,
    Bent,
    FlipCircle,
    SpiralWing,
    NoiseVar,
    Perspective {
        angle: f64,
        dist: f64,
    },
    Circus {
        scale: f64,
    },
    CircleSplit {
        cs_radius: f64,
        cs_split: f64,
    },
    Crop3D(Crop3D),
    LazySensen {
        scale: [f64; 3],
    },
    ExBlur(ExBlur),
    Pie {
        slices: f64,
        rotation: f64,
        thickness: f64,
    },
    Pie3D {
        slices: f64,
        rotation: f64,
        thickness: f64,
    },
    Blob {
        low: f64,
        high: f64,
        waves: f64,
    },
    Vogel {
        n: i32,
        scale: f64,
    },
    JuliaN3Dx(JuliaN3Dx),
    LogDb {
        base: f64,
        fix_period: f64,
    },
    CPow3(CPow3),
    Scry3D,
    Conic {
        eccentricity: f64,
        holes: f64,
    },
    LayeredSpiral {
        radius: f64,
    },
    Flower {
        holes: f64,
        petals: f64,
    },
    Loonie3D,
    EpispiralWf {
        waves: f64,
    },
    Waves2Wf(Waves2Wf),
    Waves4Wf(Waves2Wf),
    PostJulia3Dq {
        power: i32,
        divisor: i32,
    },
    Lissajous(Lissajous),
    Cell {
        size: f64,
    },
    Cell2(Cell2),
    Trade(TradeVar),
    YinYang(YinYang),
    PostMandelbox3dCrop(PostMandelbox3dCrop),
    Splits3D {
        x: f64,
        y: f64,
        z: f64,
    },
    WDisc,
    Hole {
        a: f64,
        inside: bool,
    },
    Curve(CurveVar),
    LogTile2 {
        spread: [f64; 3],
    },
    CannabisCurveWf {
        filled: f64,
    },
    Panorama1,
    BlockY {
        x: f64,
        y: f64,
        mp: f64,
    },
    Rational3(Rational3),
    // Wave v3 PR 3 deterministic variations
    Mandelbrot(MandelbrotVar),
    PrimitivesWf(PrimitivesWf),
    PixelFlow(PixelFlow),
    Hypertile3Db(Hypertile3Db),
    Hypertile3D2b(Hypertile3D2b),
    Glitchy1(Glitchy1),
    Glitchy2 { index: usize },
    PRose3D(PRose3D),
    CheckerboardWf(CheckerboardWf),
    JuliaScope3Db(JuliaScope3Db),
    Vibration2(Vibration2),
    DcGnarly(DcGnarly),
    DcKaleidotile(DcKaleidotile),
    Ngon(NgonVar),
    Gridout3D(Gridout3D),
    Rhodonea(Rhodonea),
    Hourglass3D(Hourglass3D),
    JubiQ(JubiQ),
    ExpMulti(ExpMulti),
    SqrtAcosh,
    SqrtAsinh,
    SqrtAsech,
    Sec2Bs([f64; 4]),
    Twintrian,
    Curliecue2 { seed: i32 },
    WhitneyUmbrella,
    Cosq,
    NPolar(NPolar),
    Cylinder2,
    Apollony,
    Panorama2,
    Coth,
    BiLinear,
    DcLinear { offset: f64, angle: f64, ldcs: f64 },
    Julia3Dq {
        inv_power: f64,
        abs_inv_power: f64,
        half_inv_power: f64,
        inv_power_2pi: f64,
    },
    Rings2 { dx: f64 },
    JacSn { k: f64 },
    Fibonacci2 { sc: f64, sc2: f64 },
    STwin(STwin),
    PostBWraps2(PostBWraps2),
    Tangent3D,
    Rays3,
    SinhVar,
    ColorScaleWf(PostColorScaleWf),
    Ennepers,
    LogApo { denom: f64 },
    RoseWf { amp: f64, waves: i32, filled: f64 },
    Csch,
    AtanVar { mode: i32, stretch: f64 },
    Bent2 { x: f64, y: f64 },
    Blade,
    Bulge { n: f64 },
    Cone(ConeVar),
    Cosine,
    Cot,
    Coshq,
    EDisc,
    Ex,
    ExpVar,
    Exponential,
    Fan,
    FlipY,
    IDisc,
    Ovoid { x: f64, y: f64 },
    Popcorn2 { x: f64, y: f64, c: f64 },
    Popcorn23D([f64; 4]),
    PreRotateX,
    PreRotateY,
    Hypertile { re: f64, im: f64 },
    Hypertile1 { pa: f64, r: f64 },
    Hypertile2 { pa: f64, r: f64 },
    Hypertile3D(Hypertile3Db),
    MCarpet { x: f64, y: f64, twist: f64, tilt: f64 },
    BSplit { x: f64, y: f64 },
    Arcsinh,
    Arcsech2,
    Coth2Bs([f64; 4]),
    Exp2Bs([f64; 3]),
    Disc3(Disc3),
    Disc3D { pi: f64 },
    PreDisc3D { pi: f64 },
    // Wave v4 PR 1 B1 deterministic variations
    AttractorFlow(AttractorFlow),
    Ho { xpow: f64, ypow: f64, zpow: f64 },
    XHeart { angle: f64, ratio: f64 },
    Stripes { space: f64, warp: f64 },
    PostDczTransl {
        x0: f64,
        x1_m_x0: f64,
        factor: f64,
        overwrite: bool,
        clamp: bool,
    },
    RoundSpher3D,
    Oscilloscope(Oscilloscope),
    Oscilloscope2(Oscilloscope2),
    PostBulbTorusCrop(PostBulbTorusCrop),
    MinkQM(MinkQM),
    InvPolar,
    CropTriangle(CropTriangle),
    CropVesica { width: f64, height: f64, invert: i32 },
    CircleLinear(CircleLinear),
    YVar(YZVar),
    ZVar(YZVar),
    Svf { n: f64 },
    GDOffs(GDOffs),
    DcBubble {
        centerx: f64,
        centery: f64,
        scale: f64,
        invert: i32,
    },
    EPush { push: f64, dist: f64, rotate: f64 },
    EMod { radius: f64, distance: f64 },
    InflateZ6,
    Barycentroid { coeffs: [f64; 4] },
    HeartWf {
        scale_x: f64,
        shift_t: f64,
        scale_r_left: f64,
        scale_r_right: f64,
    },
    TanCos,
    Squirrel { a: f64, b: f64 },
    PowBlock {
        numerator: f64,
        denominator: f64,
        root: f64,
        correctn: f64,
        correctd: f64,
    },
    WedgeJulia {
        power: f64,
        dist: f64,
        count: f64,
        angle: f64,
    },
    WedgeSph {
        angle: f64,
        hole: f64,
        count: f64,
        swirl: f64,
    },
    TileReverse {
        space: f64,
        reversal: f64,
        vertical: i32,
    },
    PointGridWf {
        xmin: f64,
        xmax: f64,
        xcount: i32,
        ymin: f64,
        ymax: f64,
        ycount: i32,
        distortion: f64,
        seed: i32,
    },
    WallpaperJs { a: f64, b: f64, c: f64 },
    Tanhq,
    Hypershift2 { p: i32, q: i32 },
    ZTwister { twist: f64, base: f64 },
    CombiMirror(CombiMirror),
    SuperShape(SuperShape),
    Projective(Projective),
    SqrtAcosech,
    SqrtAcoth,
    LaceJs,
    HexModulus { size: f64 },
    Lozi { a: f64, b: f64, c: f64 },
    DinisSurfaceWf { a: f64, b: f64 },
    DeltaA,
    Waves42 {
        scalex: f64,
        scaley: f64,
        freqx: f64,
        freqy: f64,
        cont: i32,
        yfact: f64,
        freqx2: f64,
    },
    QOde(QOde),
    AnamorphCyl { a: f64, b: f64, k: f64 },
    Stripfit { dx: f64 },
    BlurZoom { length: f64, x: f64, y: f64 },
    // Wave v4 PR 1 B2 deterministic variations
    Hexnix3D {
        majp: f64,
        scale: f64,
        zlift: f64,
        three_side: f64,
    },
    PreStabilize {
        table: usize,
        p: f64,
        dc: bool,
    },
    PostAsurfCrop(PostAsurfCrop),
    DcCrackleWf {
        cellsize: f64,
        power: f64,
        distort: f64,
        scale: f64,
        z: f64,
        color_scale: f64,
        color_offset: f64,
        preset_variant: bool,
    },
    PostCropPolygon {
        kind: i32,
        radius: f64,
        invert: i32,
    },
    ChaosCubes(ChaosCubes),
    PolySurf(PolySurf),
    Hexes {
        cellsize: f64,
        power: f64,
        rotate: f64,
        scale: f64,
    },
    TruchetFill(TruchetFill),
    TruchetHexFill(TruchetHexFill),
    Mandelbox2D(Mandelbox2D),
    Hypercrop {
        n: i32,
        rad: f64,
        zero: f64,
    },
    Minkowskope(Minkowskope),
    BlurCircle,
    GlynnSim1(GlynnSim1),
    GlynnSim2B(GlynnSim2B),
    SuperShape3D(SuperShape3D),
    Cubic3D {
        xpand: f64,
        style: f64,
    },
    CubicLattice3D {
        xpand: f64,
        style: f64,
    },
    CloverLeafWf {
        filled: f64,
    },
    Whirligig {
        mode: i32,
    },
    BusyBrad(BusyBrad),
    CutHexDots {
        mode: i32,
        size: f64,
        zoom: f64,
        invert: i32,
    },
    CutWood(CutWood),
    CutTileIllusion {
        time: f64,
        mode: i32,
        zoom: f64,
        invert: i32,
    },
    PreSubFlameWf {
        plan: usize,
        scale: f64,
        cosa: f64,
        sina: f64,
        offset: [f64; 3],
        colorscale_z: f64,
        color_mode: i8,
    },
    RingSubFlame(RingSubFlame),
    CropPolygon {
        kind: i32,
        radius: f64,
        invert: i32,
    },
    LinearT {
        pow_x: f64,
        pow_y: f64,
    },
    Cut2eWangTile {
        x0: f64,
        y0: f64,
        mode: i32,
        zoom: f64,
        invert: i32,
    },
    CutAlienText {
        x0: f64,
        y0: f64,
        mode: i32,
        subdivisions: i32,
        zoom: f64,
        invert: i32,
    },
    TruchetHexCrop {
        wd: f64,
        mode: i32,
        inv: i32,
        seed: i32,
    },
    Truchet2(Truchet2),
}

impl VariationKind {
    pub(crate) fn is_ordinary(self) -> bool {
        !matches!(
            self,
            Self::PrePostCirclize { .. }
                | Self::PrePostMobius { .. }
                | Self::PreWaves22(_)
                | Self::PreBlur
                | Self::PreBlur3D
                | Self::PreWave3DWf { .. }
                | Self::PreCurl { .. }
                | Self::PreSpherical
                | Self::PreSphericalEnforced
                | Self::PreMobiq(_)
                | Self::PreMobius3DWithInverse(_)
                | Self::PostMobiq(_)
                | Self::PostMobius3DWithInverse(_)
                | Self::PreZScale
                | Self::PreZTranslate
                | Self::PreCircleCrop { .. }
                | Self::PreAuger { .. }
                | Self::PreRecip(_)
                | Self::PreBWraps2 { .. }
                | Self::PreFalloff3(_)
                | Self::PreBoarders2 { .. }
                | Self::PreMirror { .. }
                | Self::PreSpinZ
                | Self::PreSinusoidal3D
                | Self::PreRotateX
                | Self::PreRotateY
                | Self::PreDisc3D { .. }
                | Self::PostBWraps2(_)
                | Self::PrePostAffine(_)
                | Self::PostDcPerlin(_)
                | Self::PostAxisSymmetryWf(_)
                | Self::PostAffine3D(_)
                | Self::PostColorScaleWf(_)
                | Self::PostSpinZ
                | Self::PostJulia3Dq { .. }
                | Self::PostMandelbox3dCrop(_)
                | Self::PostFalloff2(_)
                | Self::PostFalloff3(_)
                | Self::PostGrid3DWf(_)
                | Self::PostAuger { .. }
                | Self::PostRotateX
                | Self::PostRotateY
                | Self::Crop { .. }
                | Self::Flatten
                | Self::PostSmartCrop(_)
                | Self::PostRBlur { .. }
                | Self::PostCurl { .. }
                | Self::PostLogTile2 { .. }
                | Self::PostTrig(_)
                | Self::PostZTranslateWf
                | Self::PostPointCrop { .. }
                | Self::PostCircleCrop { .. }
                | Self::PostMirror { .. }
                | Self::PostHeat(_)
                | Self::PostInflateZ
                | Self::PostCurl3D { .. }
                | Self::NativePostCurl3D { .. }
                | Self::PostWaves2B(_)
                | Self::PostWaves23D { .. }
                | Self::PostWaves2 { .. }
                | Self::PostMobius { .. }
                | Self::PostLinear3D
                | Self::PostBlob3D { .. }
                | Self::PostHypertile3D2 { .. }
                | Self::PostSplits { .. }
                | Self::PostBWRands(_)
                | Self::PostVoron { .. }
                | Self::PostNoopPreWave3DWf
                | Self::PostZScaleWf { .. }
                | Self::PostMobiusN(_)
                | Self::PostSpherical
                | Self::PostPointSymmetry { .. }
                | Self::PostDczTransl { .. }
                | Self::PreStabilize { .. }
                | Self::PostAsurfCrop(_)
                | Self::PostCropPolygon { .. }
                | Self::PreSubFlameWf { .. }
        )
    }

    pub(crate) fn has_conditional_z(self) -> bool {
        match self {
            Self::Spherical
            | Self::Linear
            | Self::JuliaScope { .. }
            | Self::PixelFlow(_)
            | Self::Vibration2(_)
            | Self::DcKaleidotile(_)
            | Self::Ngon(_)
            | Self::Rhodonea(_)
            | Self::ExpMulti(_)
            | Self::SqrtAcosh
            | Self::SqrtAsinh
            | Self::SqrtAsech
            | Self::Twintrian
            | Self::Curliecue2 { .. }
            | Self::NPolar(_)
            | Self::Cylinder2
            | Self::Apollony
            | Self::Panorama2
            | Self::BiLinear
            | Self::DcLinear { .. }
            | Self::JacSn { .. }
            | Self::Fibonacci2 { .. }
            | Self::STwin(_)
            | Self::Rays3
            | Self::SinhVar
            | Self::Ennepers
            | Self::LogApo { .. }
            | Self::RoseWf { .. }
            | Self::AtanVar { .. }
            | Self::Bent2 { .. }
            | Self::Blade
            | Self::Bulge { .. }
            | Self::Cosine
            | Self::Cot
            | Self::EDisc
            | Self::Ex
            | Self::ExpVar
            | Self::Exponential
            | Self::Fan
            | Self::FlipY
            | Self::IDisc
            | Self::Ovoid { .. }
            | Self::Popcorn2 { .. }
            | Self::Hypertile { .. }
            | Self::Hypertile1 { .. }
            | Self::Hypertile2 { .. }
            | Self::MCarpet { .. }
            | Self::Arcsinh
            | Self::Arcsech2
            | Self::Exp2Bs(_)
            | Self::Disc3(_)
            | Self::XHeart { .. }
            | Self::Stripes { .. }
            | Self::Oscilloscope(_)
            | Self::Oscilloscope2(_)
            | Self::MinkQM(_)
            | Self::InvPolar
            | Self::CropVesica { .. }
            | Self::CircleLinear(_)
            | Self::YVar(_)
            | Self::ZVar(_)
            | Self::GDOffs(_)
            | Self::EPush { .. }
            | Self::EMod { .. }
            | Self::Barycentroid { .. }
            | Self::HeartWf { .. }
            | Self::TanCos
            | Self::Squirrel { .. }
            | Self::PowBlock { .. }
            | Self::WedgeJulia { .. }
            | Self::WedgeSph { .. }
            | Self::TileReverse { .. }
            | Self::PointGridWf { .. }
            | Self::WallpaperJs { .. }
            | Self::ZTwister { .. }
            | Self::SuperShape(_)
            | Self::Projective(_)
            | Self::SqrtAcosech
            | Self::SqrtAcoth
            | Self::HexModulus { .. }
            | Self::Lozi { .. }
            | Self::DeltaA
            | Self::Waves42 { .. }
            | Self::QOde(_)
            | Self::BlurZoom { .. }
            | Self::TruchetFill(_)
            | Self::Mandelbox2D(_)
            | Self::Minkowskope(_)
            | Self::BlurCircle
            | Self::GlynnSim1(_)
            | Self::CloverLeafWf { .. }
            | Self::Whirligig { .. }
            | Self::BusyBrad(_)
            | Self::CutHexDots { .. }
            | Self::CutWood(_)
            | Self::CutTileIllusion { .. }
            | Self::CropPolygon { .. }
            | Self::LinearT { .. }
            | Self::Cut2eWangTile { .. }
            | Self::CutAlienText { .. } => true,
            | Self::Voron { .. }
            | Self::Split { .. }
            | Self::MobiusN(_)
            | Self::TruchetAE(_)
            | Self::ECollide { .. }
            | Self::Wedge { .. }
            | Self::BTransform { .. }
            | Self::Loonie
            | Self::Eyefish
            | Self::Rays
            | Self::SphericalN { .. }
            | Self::Whorl { .. }
            | Self::Shredlin { .. }
            | Self::EMotion { .. }
            | Self::Butterfly
            | Self::CPow { .. }
            | Self::Log
            | Self::Polar2
            | Self::Flux { .. }
            | Self::Cylinder
            | Self::NBlur { .. }
            | Self::Scry
            | Self::Scry2 { .. }
            | Self::RadialBlur { .. }
            | Self::Curl { .. }
            | Self::GaussianBlur
            | Self::Splits { .. }
            | Self::Waves
            | Self::Spiral
            | Self::Pdj { .. }
            | Self::Disc
            | Self::Swirl
            | Self::Rectangles { .. }
            | Self::Heart
            | Self::Horseshoe
            | Self::Cross
            | Self::Bipolar { .. }
            | Self::EJulia { .. }
            | Self::Acosh
            | Self::Acoth
            | Self::SqrtAtanh
            | Self::DcCarpet { .. }
            | Self::Waves2Radial { .. }
            | Self::BWraps7 { .. }
            | Self::Waves22(_)
            | Self::Waves2B(_)
            | Self::Waves3(_)
            | Self::Waves3Wf(_)
            | Self::Waves2 { .. }
            | Self::Square
            | Self::PlusRecip { .. }
            | Self::Hole2 { .. }
            | Self::W { .. }
            | Self::Separation { .. }
            | Self::Fan2 { .. }
            | Self::Diamond
            | Self::Popcorn
            | Self::Blur
            | Self::CSin { .. }
            | Self::Eclipse { .. }
            | Self::Elliptic { .. }
            | Self::Modulus { .. }
            | Self::LazySusan { .. }
            | Self::JuliaN { .. }
            | Self::GlynnSim2 { .. }
            | Self::LazyJess { .. }
            | Self::BrownianJs { .. }
            | Self::Auger { .. }
            | Self::LazyTravis { .. }
            | Self::Polar
            | Self::Acosech
            | Self::Circlize { .. }
            | Self::Kaleidoscope { .. }
            | Self::Cos
            | Self::Squish { .. }
            | Self::Unpolar
            | Self::Julia
            | Self::SineBlur { .. }
            | Self::Synth(_)
            | Self::Loonie2 { .. }
            | Self::CircleRand { .. }
            | Self::Scrambly { .. }
            | Self::BCollide { .. }
            | Self::Rays1
            | Self::Waffle { .. }
            | Self::Rippled
            | Self::Ripple(_)
            | Self::TwoFace
            | Self::Murl2 { .. }
            | Self::JacCn { .. }
            | Self::XTrb(_)
            | Self::Squarize
            | Self::DcDModulus(_)
            | Self::Intersection(_)
            | Self::StarBlur { .. }
            | Self::Circlize2 { .. }
            | Self::Murl { .. }
            | Self::Boarders2 { .. }
            | Self::Handkerchief
            | Self::Rays2
            | Self::Ortho { .. }
            | Self::Hyperbolic
            | Self::ESwirl { .. }
            | Self::Target { .. }
            | Self::Asteria { .. }
            | Self::GlynnSim3 { .. }
            | Self::JuliaQ { .. }
            | Self::Escher { .. }
            | Self::DcPerlin(_)
            | Self::DevilWarp(_)
            | Self::Parallel(_)
            | Self::PhoenixJulia { .. }
            | Self::Collideoscope { .. }
            | Self::SinVar
            | Self::Sinusoidal
            | Self::Fisheye
            | Self::Bent
            | Self::FlipCircle
            | Self::SpiralWing
            | Self::NoiseVar
            | Self::Circus { .. }
            | Self::CircleSplit { .. }
            | Self::Pie { .. }
            | Self::Blob { .. }
            | Self::Vogel { .. }
            | Self::LogDb { .. }
            | Self::CPow3(_)
            | Self::Conic { .. }
            | Self::LayeredSpiral { .. }
            | Self::Waves2Wf(_)
            | Self::Waves4Wf(_)
            | Self::Lissajous(_)
            | Self::Cell { .. }
            | Self::Cell2(_)
            | Self::Trade(_)
            | Self::YinYang(_)
            | Self::WDisc
            | Self::Hole { .. }
            | Self::Curve(_)
            | Self::CannabisCurveWf { .. }
            | Self::Panorama1
            | Self::BlockY { .. }
            | Self::Rational3(_)
            | Self::Waves23 { .. }
            | Self::PowerVar
            | Self::Parabola { .. }
            | Self::Spirograph(_)
            | Self::Checks { .. }
            | Self::FDisc(_) => true,
            Self::Linear3D
            | Self::PostDcPerlin(_)
            | Self::TqMirror(_)
            | Self::PrePostAffine(_)
            | Self::PostAxisSymmetryWf(_)
            | Self::BubbleWf
            | Self::PreSinusoidal3D
            | Self::Onion { .. }
            | Self::Octagon { .. }
            | Self::PostAffine3D(_)
            | Self::Shredded(_)
            | Self::BBox3D { .. }
            | Self::PostColorScaleWf(_)
            | Self::Onion2(_)
            | Self::Sph3D { .. }
            | Self::Glynnia3 { .. }
            | Self::PointGrid3DWf(_)
            | Self::PostSpinZ
            | Self::PreSpinZ
            | Self::Secant2
            | Self::Csc
            | Self::Sec
            | Self::Sech
            | Self::TanVar
            | Self::Perspective { .. }
            | Self::Crop3D(_)
            | Self::LazySensen { .. }
            | Self::ExBlur(_)
            | Self::Pie3D { .. }
            | Self::JuliaN3Dx(_)
            | Self::Scry3D
            | Self::Flower { .. }
            | Self::Loonie3D
            | Self::EpispiralWf { .. }
            | Self::PostJulia3Dq { .. }
            | Self::PostMandelbox3dCrop(_)
            | Self::Splits3D { .. }
            | Self::LogTile2 { .. }
            | Self::LinearT3D { .. }
            | Self::CylinderApo
            | Self::Butterfly3D
            | Self::SphereNja { .. }
            | Self::PostHeat(_)
            | Self::DcCylinder { .. }
            | Self::PreBoarders2 { .. }
            | Self::PreMirror { .. }
            | Self::CropNormal { .. }
            | Self::TanhVar
            | Self::Affine3D(_)
            | Self::StrangeAttractor
            | Self::DcCylinder2 { .. }
            | Self::Xerf
            | Self::Glynnia
            | Self::Mobius { .. }
            | Self::Flatten
            | Self::PrePostCirclize { .. }
            | Self::PrePostMobius { .. }
            | Self::PostSmartCrop(_)
            | Self::PostPointCrop { .. }
            | Self::PostCircleCrop { .. }
            | Self::PostMirror { .. }
            | Self::PostInflateZ
            | Self::PostCurl3D { .. }
            | Self::NativePostCurl3D { .. }
            | Self::PostWaves2B(_)
            | Self::PostWaves23D { .. }
            | Self::PostWaves2 { .. }
            | Self::PostMobius { .. }
            | Self::PostLinear3D
            | Self::PostBlob3D { .. }
            | Self::PostHypertile3D2 { .. }
            | Self::PostSplits { .. }
            | Self::PostBWRands(_)
            | Self::PostVoron { .. }
            | Self::Inversion(_)
            | Self::PreRecip(_)
            | Self::PreBWraps2 { .. }
            | Self::Truchet(_)
            | Self::PostRotateX
            | Self::PostRotateY
            | Self::Falloff2(_)
            | Self::PostFalloff2(_)
            | Self::Falloff3(_)
            | Self::PreFalloff3(_)
            | Self::PostFalloff3(_)
            | Self::Grid3DWf(_)
            | Self::PostGrid3DWf(_)
            | Self::PlaneWf(_)
            | Self::BMod { .. }
            | Self::PostNoopPreWave3DWf
            | Self::PostZScaleWf { .. }
            | Self::PostMobiusN(_)
            | Self::PostSpherical
            | Self::PostPointSymmetry { .. }
            | Self::Blob3D { .. }
            | Self::Extrude { .. }
            | Self::FlowerDb { .. }
            | Self::EscapeFract(_)
            | Self::Hypertile3D2 { .. }
            | Self::Poincare3D { .. }
            | Self::Ovoid3D { .. }
            | Self::Taurus { .. }
            | Self::BubbleT3D { .. }
            | Self::ObjMeshWf { .. }
            | Self::ObjMeshPrimitiveWf { .. }
            | Self::ParPlot2dWf { .. }
            | Self::PolarPlot3dWf { .. }
            | Self::YPlot3dWf { .. }
            | Self::SubFlameWf { .. }
            | Self::Crackle { .. }
            | Self::BWRands(_)
            | Self::DcCube { .. }
            | Self::Hypertile3D1 { .. }
            | Self::Bubble2 { .. }
            | Self::PreWave3DWf { .. }
            | Self::CurlSp { .. }
            | Self::ZScaleWf { .. }
            | Self::DcCarpet3D(_)
            | Self::Mobiq(_)
            | Self::PreMobiq(_)
            | Self::PostMobiq(_)
            | Self::Mobius3DWithInverse(_)
            | Self::PreMobius3DWithInverse(_)
            | Self::PostMobius3DWithInverse(_)
            | Self::NormalMandelbox3dCrop(_)
            | Self::PreSphericalEnforced
            | Self::Square3D
            | Self::MobiusDragon { .. }
            | Self::Spherical3D
            | Self::Bubble
            | Self::Hemisphere
            | Self::Curl3D { .. }
            | Self::Crop { .. }
            | Self::WaveBlur { .. }
            | Self::PreWaves22(_)
            | Self::PreBlur
            | Self::PreBlur3D
            | Self::PreCurl { .. }
            | Self::PreSpherical
            | Self::PreZScale
            | Self::PreZTranslate
            | Self::ZCone
            | Self::ZScale
            | Self::BSwirl { .. }
            | Self::Julia3DZ { .. }
            | Self::PostRBlur { .. }
            | Self::PostCurl { .. }
            | Self::PreCircleCrop { .. }
            | Self::JuliaN2 { .. }
            | Self::PostLogTile2 { .. }
            | Self::PostTrig(_)
            | Self::PostZTranslateWf
            | Self::Arch
            | Self::PreAuger { .. }
            | Self::PostAuger { .. }
            | Self::Waves23D { .. }
            | Self::Spherical3DWf { .. }
            | Self::ZTranslate
            | Self::Line { .. }
            | Self::Blur3D
            | Self::Julia3D { .. }
            | Self::Epispiral { .. }
            | Self::Mandelbrot(_)
            | Self::PrimitivesWf(_)
            | Self::Glitchy2 { .. }
            | Self::Sec2Bs(_)
            | Self::Coth
            | Self::Coth2Bs(_)
            | Self::Csch
            | Self::Rings2 { .. }
            | Self::BSplit { .. }
            | Self::Hypertile3Db(_)
            | Self::Hypertile3D2b(_)
            | Self::Glitchy1(_)
            | Self::PRose3D(_)
            | Self::CheckerboardWf(_)
            | Self::JuliaScope3Db(_)
            | Self::DcGnarly(_)
            | Self::Gridout3D(_)
            | Self::Hourglass3D(_)
            | Self::JubiQ(_)
            | Self::WhitneyUmbrella
            | Self::Cosq
            | Self::Julia3Dq { .. }
            | Self::PostBWraps2(_)
            | Self::Tangent3D
            | Self::ColorScaleWf(_)
            | Self::Cone(_)
            | Self::Coshq
            | Self::Popcorn23D(_)
            | Self::PreRotateX
            | Self::PreRotateY
            | Self::Hypertile3D(_)
            | Self::Disc3D { .. }
            | Self::PreDisc3D { .. }
            | Self::AttractorFlow(_)
            | Self::Ho { .. }
            | Self::PostDczTransl { .. }
            | Self::RoundSpher3D
            | Self::PostBulbTorusCrop(_)
            | Self::CropTriangle(_)
            | Self::Svf { .. }
            | Self::DcBubble { .. }
            | Self::InflateZ6
            | Self::Tanhq
            | Self::Hypershift2 { .. }
            | Self::CombiMirror(_)
            | Self::LaceJs
            | Self::DinisSurfaceWf { .. }
            | Self::AnamorphCyl { .. }
            | Self::Stripfit { .. }
            | Self::Hexnix3D { .. }
            | Self::PreStabilize { .. }
            | Self::PostAsurfCrop(_)
            | Self::DcCrackleWf { .. }
            | Self::PostCropPolygon { .. }
            | Self::ChaosCubes(_)
            | Self::PolySurf(_)
            | Self::Hexes { .. }
            | Self::TruchetHexFill(_)
            | Self::Hypercrop { .. }
            | Self::GlynnSim2B(_)
            | Self::SuperShape3D(_)
            | Self::Cubic3D { .. }
            | Self::CubicLattice3D { .. }
            | Self::PreSubFlameWf { .. }
            | Self::RingSubFlame(_)
            | Self::TruchetHexCrop { .. }
            | Self::Truchet2(_)
            | Self::Foci => false,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Linear3D => "linear3D",
            Self::Linear => "linear",
            Self::Crackle { .. } => "crackle",
            Self::BWRands(_) | Self::PostBWRands(_) => "bwrands",
            Self::JuliaScope { .. } => "juliascope",
            Self::Voron { .. } | Self::PostVoron { .. } => "voron",
            Self::DcCube { .. } => "dc_cube",
            Self::Split { .. } => "split",
            Self::Hypertile3D1 { .. } => "hypertile3D1",
            Self::Bubble2 { .. } => "bubble2",
            Self::PreWave3DWf { .. } | Self::PostNoopPreWave3DWf => "pre_wave3D_wf",
            Self::CurlSp { .. } => "curl_sp",
            Self::ZScaleWf { .. } | Self::PostZScaleWf { .. } => "post_zscale_wf",
            Self::DcCarpet3D(_) => "dc_carpet3D",
            Self::Mobiq(_) | Self::PreMobiq(_) | Self::PostMobiq(_) => "mobiq",
            Self::Mobius3DWithInverse(_)
            | Self::PreMobius3DWithInverse(_)
            | Self::PostMobius3DWithInverse(_) => "mobius3D_with_inverse",
            Self::MobiusN(_) | Self::PostMobiusN(_) => "mobiusN",
            Self::Square3D => "square3D",
            Self::TruchetAE(_) => "truchet_ae",
            Self::ECollide { .. } => "eCollide",
            Self::Wedge { .. } => "wedge",
            Self::Epispiral { .. } => "epispiral",
            Self::Affine3D(_) => "affine3D",
            Self::Spherical3D => "spherical3D",
            Self::Spherical | Self::PreSphericalEnforced => "spherical",
            Self::Cylinder => "cylinder",
            Self::NBlur { .. } => "nBlur",
            Self::RadialBlur { .. } => "radial_blur",
            Self::Curl { .. } => "curl",
            Self::GaussianBlur => "gaussian_blur",
            Self::Splits { .. } => "splits",
            Self::Waves => "waves",
            Self::BWraps7 { .. } => "bwraps7",
            Self::StrangeAttractor => "sattractor3D",
            Self::LazySusan { .. } => "lazysusan",
            Self::Bubble => "bubble",
            Self::Spiral => "spiral",
            Self::Pdj { .. } => "pdj",
            Self::Disc => "disc",
            Self::Hemisphere => "hemisphere",
            Self::Swirl => "swirl",
            Self::Rectangles { .. } => "rectangles",
            Self::Curl3D { .. } => "curl3D",
            Self::Heart => "heart",
            Self::Horseshoe => "horseshoe",
            Self::Cross => "cross",
            Self::Bipolar { .. } => "bipolar",
            Self::EJulia { .. } => "eJulia",
            Self::Acosh => "acosh",
            Self::Acoth => "acoth",
            Self::SqrtAtanh => "sqrt_atanh",
            Self::MobiusDragon { .. } => "mobius_dragon_3D",
            Self::Xerf => "xerf",
            Self::Glynnia => "glynnia",
            Self::WaveBlur { .. } => "waveblur_wf",
            Self::DcCarpet { .. } => "dc_carpet",
            Self::DcCylinder2 { .. } => "dc_cylinder2",
            Self::Waves2Radial { .. } => "waves2_radial",
            Self::Waves22(_) | Self::PreWaves22(_) => "waves22",
            Self::Waves3(_) => "waves3",
            Self::Waves2 { .. } => "waves2",
            Self::Square => "square",
            Self::Mobius { .. } => "mobius",
            Self::Flatten => "flatten",
            Self::Hole2 { .. } => "hole2",
            Self::W { .. } => "w",
            Self::PreSpherical => "pre_spherical",
            Self::PreZScale => "pre_zscale",
            Self::PreZTranslate => "pre_ztranslate",
            Self::ZCone => "zcone",
            Self::ZScale => "zscale",
            Self::BTransform { .. } => "bTransform",
            Self::Loonie => "loonie",
            Self::Eyefish => "eyefish",
            Self::Rays => "rays",
            Self::BSwirl { .. } => "bSwirl",
            Self::SphericalN { .. } => "sphericalN",
            Self::Whorl { .. } => "whorl",
            Self::Shredlin { .. } => "shredlin",
            Self::EMotion { .. } => "eMotion",
            Self::Butterfly => "butterfly",
            Self::Julia3DZ { .. } => "julia3Dz",
            Self::PostRBlur { .. } => "post_rblur",
            Self::PostCurl { .. } => "post_curl",
            Self::PreCircleCrop { .. } => "pre_circlecrop",
            Self::JuliaN2 { .. } => "julian2",
            Self::PostLogTile2 { .. } => "post_log_tile2",
            Self::CPow { .. } => "cpow",
            Self::Log => "log",
            Self::Polar2 => "polar2",
            Self::Flux { .. } => "flux",
            Self::PostTrig(_) => "post_trig",
            Self::LazyTravis { .. } => "lazyTravis",
            Self::Polar => "polar",
            Self::PostZTranslateWf => "post_ztranslate_wf",
            Self::Acosech => "acosech",
            Self::Arch => "arch",
            Self::PreRecip(_) => "pre_recip",
            Self::PreBWraps2 { .. } => "pre_bwraps2",
            Self::Circlize { .. } => "circlize",
            Self::Truchet(_) => "truchet",
            Self::Kaleidoscope { .. } => "kaleidoscope",
            Self::Cos => "cos",
            Self::PostRotateX => "post_rotate_x",
            Self::PostRotateY => "post_rotate_y",
            Self::Squish { .. } => "squish",
            Self::Unpolar => "unpolar",
            Self::Julia => "julia",
            Self::SineBlur { .. } => "sineblur",
            Self::Falloff2(_) => "falloff2",
            Self::PostFalloff2(_) => "post_falloff2",
            Self::Falloff3(_) => "falloff3",
            Self::PreFalloff3(_) => "pre_falloff3",
            Self::PostFalloff3(_) => "post_falloff3",
            Self::Synth(_) => "synth",
            Self::Grid3DWf(_) | Self::PostGrid3DWf(_) => "grid3d_wf",
            Self::PlaneWf(_) => "plane_wf",
            Self::Loonie2 { .. } => "loonie2",
            Self::CircleRand { .. } => "circleRand",
            Self::Scrambly { .. } => "scrambly",
            Self::BCollide { .. } => "bCollide",
            Self::Rays1 => "rays1",
            Self::Waffle { .. } => "waffle",
            Self::Rippled => "rippled",
            Self::Ripple(_) => "ripple",
            Self::BMod { .. } => "bMod",
            Self::TwoFace => "twoface",
            Self::Murl2 { .. } => "murl2",
            Self::PlusRecip { .. } => "plusrecip",
            Self::PrePostCirclize { .. } => "prepost_circlize",
            Self::Modulus { .. } => "modulus",
            Self::PrePostMobius { .. } => "prepost_mobius",
            Self::Inversion(_) => "inversion",
            Self::PostSmartCrop(_) => "post_smartcrop",
            Self::PostPointCrop { .. } => "post_point_crop",
            Self::PostCircleCrop { .. } => "post_circlecrop",
            Self::PostMirror { .. } | Self::PreMirror { .. } => "post_mirror_wf",
            Self::PostSpherical => "post_spherical",
            Self::PostInflateZ => "inflateZ_1",
            Self::PostCurl3D { .. } => "curl3D",
            Self::NativePostCurl3D { .. } => "post_curl3D",
            Self::Waves2B(_) | Self::PostWaves2B(_) => "waves2b",
            Self::Waves23D { .. } | Self::PostWaves23D { .. } => "waves2_3D",
            Self::PostWaves2 { .. } => "waves2",
            Self::PostMobius { .. } => "mobius",
            Self::PostLinear3D => "linear3D",
            Self::PostBlob3D { .. } => "blob3D",
            Self::PostHypertile3D2 { .. } => "hypertile3D2",
            Self::PostSplits { .. } => "splits",
            Self::Waves3Wf(_) => "waves3_wf",
            Self::Spherical3DWf { .. } => "spherical3D_wf",
            Self::ZTranslate => "ztranslate",
            Self::PreBlur3D => "pre_blur3D",
            Self::PostPointSymmetry { .. } => "post_point_symmetry_wf",
            Self::PreAuger { .. } | Self::Auger { .. } | Self::PostAuger { .. } => "auger",
            Self::Blob3D { .. } => "blob3D",
            Self::Extrude { .. } => "extrude",
            Self::FlowerDb { .. } => "flower_db",
            Self::GlynnSim2 { .. } => "glynnSim2",
            Self::LazyJess { .. } => "lazyjess",
            Self::EscapeFract(f) => match f.kind {
                EscapeFractKind::Julia { .. } => "fract_julia_wf",
                EscapeFractKind::Dragon { .. } => "fract_dragon_wf",
                EscapeFractKind::Pearls { .. } => "fract_pearls_wf",
                EscapeFractKind::Salamander { .. } => "fract_salamander_wf",
            },
            Self::Hypertile3D2 { .. } => "hypertile3D2",
            Self::Poincare3D { .. } => "poincare3D",
            Self::Ovoid3D { .. } => "ovoid3d",
            Self::Taurus { .. } => "taurus",
            Self::BubbleT3D { .. } => "bubbleT3D",
            Self::BrownianJs { .. } => "brownian_js",
            Self::ObjMeshWf { .. } => "obj_mesh_wf",
            Self::ObjMeshPrimitiveWf { .. } => "obj_mesh_primitive_wf",
            Self::ParPlot2dWf { .. } => "parplot2d_wf",
            Self::PolarPlot3dWf { .. } => "polarplot3d_wf",
            Self::YPlot3dWf { .. } => "yplot3d_wf",
            Self::SubFlameWf { .. } => "subflame_wf",
            Self::Separation { .. } => "separation",
            Self::Fan2 { .. } => "fan2",
            Self::Diamond => "diamond",
            Self::Popcorn => "popcorn",
            Self::Blur => "blur",
            Self::Blur3D => "blur3D",
            Self::PreBlur => "pre_blur",
            Self::PreCurl { .. } => "pre_curl",
            Self::Scry => "scry",
            Self::Scry2 { .. } => "scry2",
            Self::Line { .. } => "line",
            Self::Crop { post: false, .. } => "pre_crop",
            Self::Crop { post: true, .. } => "post_crop",
            Self::Julia3D { .. } => "julia3D",
            Self::JuliaN { .. } => "julian",
            Self::Foci => "foci",
            Self::CSin { .. } => "csin",
            Self::Eclipse { .. } => "eclipse",
            Self::Elliptic { .. } => "elliptic",
            Self::JacCn { .. } => "jac_cn",
            Self::XTrb(_) => "xtrb",
            Self::Squarize => "squarize",
            Self::DcDModulus(_) => "dc_dmodulus",
            Self::Intersection(_) => "intersection",
            Self::LinearT3D { .. } => "linearT3D",
            Self::StarBlur { .. } => "starblur",
            Self::Circlize2 { .. } => "circlize2",
            Self::Murl { .. } => "murl",
            Self::Boarders2 { .. } => "boarders2",
            Self::PreBoarders2 { .. } => "pre_boarders2",
            Self::CropNormal { .. } => "crop",
            Self::Handkerchief => "handkerchief",
            Self::Rays2 => "rays2",
            Self::Ortho { .. } => "ortho",
            Self::CylinderApo => "cylinder_apo",
            Self::Hyperbolic => "hyperbolic",
            Self::TanhVar => "tanh",
            Self::ESwirl { .. } => "eSwirl",
            Self::Butterfly3D => "butterfly3D",
            Self::SphereNja { .. } => "sphere_nja",
            Self::PostHeat(_) => "post_heat",
            Self::Target { .. } => "target",
            Self::Asteria { .. } => "asteria",
            Self::GlynnSim3 { .. } => "glynnSim3",
            Self::JuliaQ { .. } => "juliaq",
            Self::Escher { .. } => "escher",
            Self::DcCylinder { .. } => "dc_cylinder",
            Self::DcPerlin(_) | Self::PostDcPerlin(_) => "dc_perlin",
            Self::TqMirror(_) => "tqmirror",
            Self::PrePostAffine(_) => "prepost_affine",
            Self::PostAxisSymmetryWf(_) => "post_axis_symmetry_wf",
            Self::BubbleWf => "bubble_wf",
            Self::Waves23 { .. } => "waves23",
            Self::PreSinusoidal3D => "pre_sinusoidal3d",
            Self::PowerVar => "power",
            Self::Parabola { .. } => "parabola",
            Self::Onion { .. } => "onion",
            Self::Spirograph(_) => "spirograph",
            Self::Octagon { .. } => "octagon",
            Self::PostAffine3D(_) => "post_affine3D",
            Self::Shredded(_) => "shredded",
            Self::Checks { .. } => "checks",
            Self::FDisc(_) => "fdisc",
            Self::BBox3D { .. } => "bbox3D",
            Self::PostColorScaleWf(_) => "post_colorscale_wf",
            Self::Onion2(_) => "onion2",
            Self::Sph3D { .. } => "sph3D",
            Self::DevilWarp(_) => "devil_warp",
            Self::Parallel(_) => "parallel",
            Self::PhoenixJulia { .. } => "phoenix_julia",
            Self::Glynnia3 { .. } => "glynnia3",
            Self::Collideoscope { .. } => "collideoscope",
            Self::PointGrid3DWf(_) => "pointgrid3d_wf",
            Self::PostSpinZ => "post_spin_z",
            Self::PreSpinZ => "pre_spin_z",
            Self::Secant2 => "secant2",
            Self::Csc => "csc",
            Self::Sec => "sec",
            Self::Sech => "sech",
            Self::SinVar => "sin",
            Self::Sinusoidal => "sinusoidal",
            Self::TanVar => "tan",
            Self::Fisheye => "fisheye",
            Self::Bent => "bent",
            Self::FlipCircle => "flipcircle",
            Self::SpiralWing => "spiralwing",
            Self::NoiseVar => "noise",
            Self::Perspective { .. } => "perspective",
            Self::Circus { .. } => "circus",
            Self::CircleSplit { .. } => "circlesplit",
            Self::Crop3D(_) => "crop3D",
            Self::LazySensen { .. } => "lazysensen",
            Self::ExBlur(_) => "exblur",
            Self::Pie { .. } => "pie",
            Self::Pie3D { .. } => "pie3D",
            Self::Blob { .. } => "blob",
            Self::Vogel { .. } => "vogel",
            Self::JuliaN3Dx(_) => "julian3Dx",
            Self::LogDb { .. } => "log_db",
            Self::CPow3(_) => "cpow3",
            Self::Scry3D => "scry_3D",
            Self::Conic { .. } => "conic",
            Self::LayeredSpiral { .. } => "layered_spiral",
            Self::Flower { .. } => "flower",
            Self::Loonie3D => "loonie_3D",
            Self::EpispiralWf { .. } => "epispiral_wf",
            Self::Waves2Wf(_) => "waves2_wf",
            Self::Waves4Wf(_) => "waves4_wf",
            Self::PostJulia3Dq { .. } => "post_julia3Dq",
            Self::Lissajous(_) => "lissajous",
            Self::Cell { .. } => "cell",
            Self::Cell2(_) => "cell2",
            Self::Trade(_) => "trade",
            Self::YinYang(_) => "yin_yang",
            Self::PostMandelbox3dCrop(_) | Self::NormalMandelbox3dCrop(_) => {
                "post_mandelbox3d_crop"
            }
            Self::Splits3D { .. } => "splits3D",
            Self::WDisc => "wdisc",
            Self::Hole { .. } => "hole",
            Self::Curve(_) => "curve",
            Self::LogTile2 { .. } => "log_tile2",
            Self::CannabisCurveWf { .. } => "cannabiscurve_wf",
            Self::Panorama1 => "panorama1",
            Self::BlockY { .. } => "blocky",
            Self::Rational3(_) => "rational3",
            Self::Mandelbrot(_) => "mandelbrot",
            Self::PrimitivesWf(_) => "primitives_wf",
            Self::PixelFlow(_) => "pixel_flow",
            Self::Hypertile3Db(_) => "hypertile3Db",
            Self::Hypertile3D2b(_) => "hypertile3D2b",
            Self::Glitchy1(_) => "glitchy1",
            Self::Glitchy2 { .. } => "glitchy2",
            Self::PRose3D(_) => "pRose3D",
            Self::CheckerboardWf(_) => "checkerboard_wf",
            Self::JuliaScope3Db(_) => "juliascope3Db",
            Self::Vibration2(_) => "vibration2",
            Self::DcGnarly(_) => "dc_gnarly",
            Self::DcKaleidotile(_) => "dc_kaleidotile",
            Self::Ngon(_) => "ngon",
            Self::Gridout3D(_) => "gridout3D",
            Self::Rhodonea(_) => "rhodonea",
            Self::Hourglass3D(_) => "hourglass3D",
            Self::JubiQ(_) => "jubiQ",
            Self::ExpMulti(_) => "exp_multi",
            Self::SqrtAcosh => "sqrt_acosh",
            Self::SqrtAsinh => "sqrt_asinh",
            Self::SqrtAsech => "sqrt_asech",
            Self::Sec2Bs(_) => "sec2_bs",
            Self::Twintrian => "twintrian",
            Self::Curliecue2 { .. } => "curliecue2",
            Self::WhitneyUmbrella => "whitney_umbrella",
            Self::Cosq => "cosq",
            Self::NPolar(_) => "npolar",
            Self::Cylinder2 => "cylinder2",
            Self::Apollony => "apollony",
            Self::Panorama2 => "panorama2",
            Self::Coth => "coth",
            Self::BiLinear => "bi_linear",
            Self::DcLinear { .. } => "dc_linear",
            Self::Julia3Dq { .. } => "julia3Dq",
            Self::Rings2 { .. } => "rings2",
            Self::JacSn { .. } => "jac_sn",
            Self::Fibonacci2 { .. } => "fibonacci2",
            Self::STwin(_) => "stwin",
            Self::PostBWraps2(_) => "post_bwraps2",
            Self::Tangent3D => "tangent3D",
            Self::Rays3 => "rays3",
            Self::SinhVar => "sinh",
            Self::ColorScaleWf(_) => "colorscale_wf",
            Self::Ennepers => "ennepers",
            Self::LogApo { .. } => "log_apo",
            Self::RoseWf { .. } => "rose_wf",
            Self::Csch => "csch",
            Self::AtanVar { .. } => "atan",
            Self::Bent2 { .. } => "bent2",
            Self::Blade => "blade",
            Self::Bulge { .. } => "bulge",
            Self::Cone(_) => "cone",
            Self::Cosine => "cosine",
            Self::Cot => "cot",
            Self::Coshq => "coshq",
            Self::EDisc => "edisc",
            Self::Ex => "ex",
            Self::ExpVar => "exp",
            Self::Exponential => "exponential",
            Self::Fan => "fan",
            Self::FlipY => "flipy",
            Self::IDisc => "idisc",
            Self::Ovoid { .. } => "ovoid",
            Self::Popcorn2 { .. } => "popcorn2",
            Self::Popcorn23D(_) => "popcorn2_3D",
            Self::PreRotateX => "pre_rotate_x",
            Self::PreRotateY => "pre_rotate_y",
            Self::Hypertile { .. } => "hypertile",
            Self::Hypertile1 { .. } => "hypertile1",
            Self::Hypertile2 { .. } => "hypertile2",
            Self::Hypertile3D(_) => "hypertile3D",
            Self::MCarpet { .. } => "mcarpet",
            Self::BSplit { .. } => "bsplit",
            Self::Arcsinh => "arcsinh",
            Self::Arcsech2 => "arcsech2",
            Self::Coth2Bs(_) => "coth2_bs",
            Self::Exp2Bs(_) => "exp2_bs",
            Self::Disc3(_) => "disc3",
            Self::Disc3D { .. } => "disc3d",
            Self::PreDisc3D { .. } => "pre_disc3d",
            Self::AttractorFlow(_) => "attractor_flow",
            Self::Ho { .. } => "ho",
            Self::XHeart { .. } => "xheart",
            Self::Stripes { .. } => "stripes",
            Self::PostDczTransl { .. } => "post_dcztransl",
            Self::RoundSpher3D => "roundspher3D",
            Self::Oscilloscope(_) => "oscilloscope",
            Self::Oscilloscope2(_) => "oscilloscope2",
            Self::PostBulbTorusCrop(_) => "post_bulbtorus_crop",
            Self::MinkQM(_) => "minkQM",
            Self::InvPolar => "invpolar",
            Self::CropTriangle(_) => "crop_triangle",
            Self::CropVesica { .. } => "crop_vesica",
            Self::CircleLinear(_) => "circleLinear",
            Self::YVar(_) => "y",
            Self::ZVar(_) => "z",
            Self::Svf { .. } => "svf",
            Self::GDOffs(_) => "gdoffs",
            Self::DcBubble { .. } => "dc_bubble",
            Self::EPush { .. } => "ePush",
            Self::EMod { .. } => "eMod",
            Self::InflateZ6 => "inflateZ_6",
            Self::Barycentroid { .. } => "barycentroid",
            Self::HeartWf { .. } => "heart_wf",
            Self::TanCos => "tancos",
            Self::Squirrel { .. } => "squirrel",
            Self::PowBlock { .. } => "pow_block",
            Self::WedgeJulia { .. } => "wedge_julia",
            Self::WedgeSph { .. } => "wedge_sph",
            Self::TileReverse { .. } => "tile_reverse",
            Self::PointGridWf { .. } => "pointgrid_wf",
            Self::WallpaperJs { .. } => "wallpaper_js",
            Self::Tanhq => "tanhq",
            Self::Hypershift2 { .. } => "hypershift2",
            Self::ZTwister { .. } => "ztwister",
            Self::CombiMirror(_) => "combimirror",
            Self::SuperShape(_) => "super_shape",
            Self::Projective(_) => "projective",
            Self::SqrtAcosech => "sqrt_acosech",
            Self::SqrtAcoth => "sqrt_acoth",
            Self::LaceJs => "lace_js",
            Self::HexModulus { .. } => "hex_modulus",
            Self::Lozi { .. } => "lozi",
            Self::DinisSurfaceWf { .. } => "dinis_surface_wf",
            Self::DeltaA => "deltaA",
            Self::Waves42 { .. } => "waves42",
            Self::QOde(_) => "q_ode",
            Self::AnamorphCyl { .. } => "anamorphcyl",
            Self::Stripfit { .. } => "stripfit",
            Self::BlurZoom { .. } => "blur_zoom",
            Self::Hexnix3D { .. } => "hexnix3D",
            Self::PreStabilize { .. } => "pre_stabilize",
            Self::PostAsurfCrop(_) => "post_asurf_crop",
            Self::DcCrackleWf {
                preset_variant: true,
                ..
            } => "dc_cracklep_wf",
            Self::DcCrackleWf {
                preset_variant: false,
                ..
            } => "dc_crackle_wf",
            Self::PostCropPolygon { .. } => "post_crop_polygon",
            Self::ChaosCubes(_) => "chaosCubes",
            Self::PolySurf(_) => "polySurf",
            Self::Hexes { .. } => "hexes",
            Self::TruchetFill(_) => "truchet_fill",
            Self::TruchetHexFill(_) => "truchet_hex_fill",
            Self::Mandelbox2D(_) => "mandelbox2D",
            Self::Hypercrop { .. } => "hypercrop",
            Self::Minkowskope(_) => "minkowskope",
            Self::BlurCircle => "blur_circle",
            Self::GlynnSim1(_) => "glynnSim1",
            Self::GlynnSim2B(_) => "glynnSim2B",
            Self::SuperShape3D(_) => "superShape3d",
            Self::Cubic3D { .. } => "cubic3D",
            Self::CubicLattice3D { .. } => "cubicLattice_3D",
            Self::CloverLeafWf { .. } => "cloverleaf_wf",
            Self::Whirligig { .. } => "whirligig",
            Self::BusyBrad(_) => "busybrad",
            Self::CutHexDots { .. } => "cut_hexdots",
            Self::CutWood(_) => "cut_wood",
            Self::CutTileIllusion { .. } => "cut_tileillusion",
            Self::PreSubFlameWf { .. } => "pre_subflame_wf",
            Self::RingSubFlame(_) => "ringsubflame",
            Self::CropPolygon { .. } => "crop_polygon",
            Self::LinearT { .. } => "linearT",
            Self::Cut2eWangTile { .. } => "cut_2ewangtile",
            Self::CutAlienText { .. } => "cut_alientext",
            Self::TruchetHexCrop { .. } => "truchet_hex_crop",
            Self::Truchet2(_) => "truchet2",
        }
    }
}
