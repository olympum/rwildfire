use roxmltree::{Document, Node};

pub struct Scene {
    pub width: usize,
    pub height: usize,
    pub ppu: f64,
    pub zoom: f64,
    pub roll_degrees: f64,
    pub(crate) bank_degrees: f64,
    pub(crate) preserve_z: bool,
    pub(crate) point_symmetry: Option<([f64; 2], usize)>,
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
    pub layers: Vec<Layer>,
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

fn read_affine3d<'a, 'i>(n: impl AttrLookup<'i>) -> Result<Affine3D, String> {
    let mut params = [0.0; 15];
    for (param, (name, default)) in params.iter_mut().zip(AFFINE3D_PARAMS) {
        *param = number(n, name, default)?;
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
    pub(crate) transforms: Vec<Transform>,
    pub(crate) final_transforms: Vec<Transform>,
}

pub struct Transform {
    pub(crate) draw_mode: DrawMode,
    pub(crate) diffuse_color: bool,
    pub weight: f64,
    pub(crate) chaos: Option<Vec<f64>>,
    pub color: f64,
    pub symmetry: f64,
    pub affine: [f64; 6],
    pub(crate) affine_yz_zx: [[f64; 6]; 2],
    pub(crate) post: [[f64; 6]; 3],
    pub variations: Vec<Variation>,
    pub(crate) affine_weight: Option<AffineWeight>,
    pub(crate) simplex_amount: Option<SimplexAmount>,
    pub(crate) cellular_color: Option<CellularColor>,
    pub(crate) cubic_color: Option<CubicColor>,
    pub(crate) attractor: Option<crate::strange_attractor::Attractor>,
    pub(crate) plot_formulas: Vec<crate::formula::CompiledFormula>,
    pub(crate) color_mods: [[f64; 2]; 4],
    pub(crate) subflames: Vec<SubFlamePlan>,
}
pub(crate) struct AffineWeight {
    pub(crate) sample: fn([f64; 3], i32, f64) -> f64,
    pub(crate) seed: i32,
    pub(crate) frequency: f64,
    pub(crate) amount: f64,
    pub(crate) color: f64,
    pub(crate) jitter: f64,
    pub(crate) eclipse_shift: f64,
}

impl AffineWeight {
    pub(crate) fn at(&self, point: [f64; 3]) -> f64 {
        (self.sample)(point, self.seed, self.frequency)
    }
}

pub(crate) struct CellularColor {
    pub(crate) scale: f64,
    pub(crate) seed: i32,
    pub(crate) frequency: f64,
    pub(crate) manhattan: bool,
}

pub(crate) struct CubicColor {
    pub(crate) scale: f64,
    pub(crate) seed: i32,
    pub(crate) frequency: f64,
    pub(crate) gain: f64,
    pub(crate) lacunarity: f64,
    pub(crate) octaves: i32,
}

pub(crate) struct SimplexAmount {
    pub intensity: f64,
    pub seed: i32,
    pub frequency: f64,
    pub gain: f64,
    pub lacunarity: f64,
    pub octaves: i32,
}

pub struct Variation {
    pub amount: f64,
    pub kind: VariationKind,
}

#[derive(Clone, Copy)]
pub enum EscapeFractKind {
    Julia { power: i32, xseed: f64, yseed: f64 },
    Dragon { xseed: f64, yseed: f64 },
    Pearls { xseed: f64, yseed: f64 },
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
pub enum VariationKind {
    StrangeAttractor,
    ZeroDcPerlin,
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
    Flatten,
    Inversion {
        shape_id: u8,
        scale: f64,
        rotation: f64,
        shape: [f64; 6],
        pnorm_shape: f64,
    },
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
        direct_color: bool,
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
    Mobius3DWithInverse(Mobius3DWithInverse),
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
}

impl VariationKind {
    fn is_ordinary(self) -> bool {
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
                | Self::PreZScale
                | Self::PreZTranslate
                | Self::PreCircleCrop { .. }
                | Self::PreAuger { .. }
                | Self::Crop { .. }
                | Self::Flatten
                | Self::PostSmartCrop(_)
                | Self::PostRBlur { .. }
                | Self::PostCurl { .. }
                | Self::PostLogTile2 { .. }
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
                | Self::PostNoopPreWave3DWf
                | Self::PostZScaleWf { .. }
                | Self::PostMobiusN(_)
                | Self::PostSpherical
                | Self::PostPointSymmetry { .. }
        )
    }

    pub(crate) fn has_conditional_z(self) -> bool {
        match self {
            Self::Spherical
            | Self::Linear
            | Self::JuliaScope { .. }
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
            | Self::Inversion { .. }
            | Self::Modulus { .. }
            | Self::LazySusan { .. }
            | Self::JuliaN { .. }
            | Self::GlynnSim2 { .. }
            | Self::LazyJess { .. }
            | Self::BrownianJs { .. } => true,
            Self::Linear3D
            | Self::Affine3D(_)
            | Self::StrangeAttractor
            | Self::ZeroDcPerlin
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
            | Self::Mobius3DWithInverse(_)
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
            | Self::PreAuger { .. }
            | Self::Waves23D { .. }
            | Self::Spherical3DWf { .. }
            | Self::ZTranslate
            | Self::Line { .. }
            | Self::Blur3D
            | Self::Julia3D { .. }
            | Self::Epispiral { .. }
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
            Self::Mobiq(_) => "mobiq",
            Self::Mobius3DWithInverse(_) => "mobius3D_with_inverse",
            Self::MobiusN(_) | Self::PostMobiusN(_) => "mobiusN",
            Self::Square3D => "square3D",
            Self::TruchetAE(_) => "truchet_ae",
            Self::ECollide { .. } => "eCollide",
            Self::Wedge { .. } => "wedge",
            Self::Epispiral { .. } => "epispiral",
            Self::Affine3D(_) => "affine3D",
            Self::Spherical3D => "spherical3D",
            Self::Spherical => "spherical",
            Self::Cylinder => "cylinder",
            Self::NBlur { .. } => "nBlur",
            Self::RadialBlur { .. } => "radial_blur",
            Self::Curl { .. } => "curl",
            Self::GaussianBlur => "gaussian_blur",
            Self::Splits { .. } => "splits",
            Self::Waves => "waves",
            Self::BWraps7 { .. } => "bwraps7",
            Self::StrangeAttractor => "sattractor3D",
            Self::ZeroDcPerlin => "dc_perlin",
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
            Self::PlusRecip { .. } => "plusrecip",
            Self::PrePostCirclize { .. } => "prepost_circlize",
            Self::Modulus { .. } => "modulus",
            Self::PrePostMobius { .. } => "prepost_mobius",
            Self::Inversion { .. } => "inversion",
            Self::PostSmartCrop(_) => "post_smartcrop",
            Self::PostPointCrop { .. } => "post_point_crop",
            Self::PostCircleCrop { .. } => "post_circlecrop",
            Self::PostMirror { .. } => "post_mirror_wf",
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
            Self::PreAuger { .. } => "auger",
            Self::Blob3D { .. } => "blob3D",
            Self::Extrude { .. } => "extrude",
            Self::FlowerDb { .. } => "flower_db",
            Self::GlynnSim2 { .. } => "glynnSim2",
            Self::LazyJess { .. } => "lazyjess",
            Self::EscapeFract(f) => match f.kind {
                EscapeFractKind::Julia { .. } => "fract_julia_wf",
                EscapeFractKind::Dragon { .. } => "fract_dragon_wf",
                EscapeFractKind::Pearls { .. } => "fract_pearls_wf",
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
        }
    }
}

type Element<'a, 'i> = Node<'a, 'i>;

pub(crate) use crate::indexed_xml::{normalize_indexed_attrs, IDX_MARKER};

trait AttrLookup<'a>: Copy {
    fn attribute(&self, key: &str) -> Option<&'a str>;
}

impl<'a, 'i> AttrLookup<'a> for Element<'a, 'i> {
    fn attribute(&self, key: &str) -> Option<&'a str> {
        Element::attribute(self, key)
    }
}

#[derive(Clone, Copy)]
struct VarScope<'a, 'i> {
    elem: Element<'a, 'i>,
    inst: Option<(&'a str, &'a str)>,
}

impl<'a, 'i> AttrLookup<'a> for VarScope<'a, 'i> {
    fn attribute(&self, key: &str) -> Option<&'a str> {
        if key.starts_with("wfield_") {
            return self.elem.attribute(key);
        }
        if let Some((inst_prefix, base)) = self.inst {
            if key == base {
                return self.elem.attribute(inst_prefix);
            }
            if let Some(rest) = key.strip_prefix(base) {
                if rest.starts_with('_') {
                    let mut buf = String::with_capacity(inst_prefix.len() + rest.len());
                    buf.push_str(inst_prefix);
                    buf.push_str(rest);
                    return self.elem.attribute(buf.as_str());
                }
            }
            return None;
        }
        self.elem.attribute(key)
    }
}

fn strip_index(raw: &str) -> (std::borrow::Cow<'_, str>, Option<(&str, &str)>) {
    let Some(start) = raw.find(IDX_MARKER) else {
        return (std::borrow::Cow::Borrowed(raw), None);
    };
    let after = &raw[start + IDX_MARKER.len()..];
    let Some(end_rel) = after.find("__") else {
        return (std::borrow::Cow::Borrowed(raw), None);
    };
    let end = start + IDX_MARKER.len() + end_rel + 2;
    let base = &raw[..start];
    let inst_prefix = &raw[..end];
    let rest = &raw[end..];
    if rest.is_empty() {
        (std::borrow::Cow::Borrowed(base), Some((inst_prefix, base)))
    } else {
        (
            std::borrow::Cow::Owned(format!("{base}{rest}")),
            Some((inst_prefix, base)),
        )
    }
}

fn display_attr_name(raw: &str) -> String {
    let Some(start) = raw.find(IDX_MARKER) else {
        return raw.to_owned();
    };
    let after = &raw[start + IDX_MARKER.len()..];
    let Some(end_rel) = after.find("__") else {
        return raw.to_owned();
    };
    let digits = &after[..end_rel];
    let rest = &after[end_rel + 2..];
    format!("{}#{digits}#{rest}", &raw[..start])
}

fn ftoi(v: f64) -> i32 {
    if v > 0.0 {
        (v + 0.5) as i32
    } else if v < 0.0 {
        (0.0 - (v.abs() + 0.5)) as i32
    } else {
        0
    }
}

fn required<'i>(n: impl AttrLookup<'i>, key: &str) -> Result<String, String> {
    n.attribute(key)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing {key}"))
}
fn finite(s: &str, key: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("invalid {key}: {s}"))
}
const CAMERA_CURVES: [&str; 2] = ["camYawCurve_", "camBankCurve_"];
const CURVE_FIELDS: [&str; 12] = [
    "enabled",
    "interpolation",
    "point_count",
    "x0",
    "x1",
    "y0",
    "y1",
    "view_xmin",
    "view_xmax",
    "view_ymin",
    "view_ymax",
    "selected_idx",
];

struct CameraEnvelope {
    xs: [f64; 2],
    ys: [f64; 2],
}

impl CameraEnvelope {
    fn read(n: Element<'_, '_>, prefix: &str) -> Result<Option<Self>, String> {
        let attr = |name| n.attribute(format!("{prefix}{name}").as_str());
        if !n.attributes().any(|a| a.name().starts_with(prefix)) {
            return Ok(None);
        }
        if attr("enabled") != Some("true")
            || attr("point_count") != Some("2")
            || !matches!(attr("interpolation"), Some("SPLINE" | "LINEAR"))
        {
            return Err(format!(
                "unsupported {prefix}: expected an enabled two-key envelope"
            ));
        }
        for field in ["view_xmin", "view_xmax", "selected_idx"] {
            if attr(field).is_some_and(|v| v.parse::<i32>().is_err()) {
                return Err(format!("invalid {prefix}{field}"));
            }
        }
        for field in ["view_ymin", "view_ymax"] {
            number(n, &format!("{prefix}{field}"), 0.0)?;
        }
        if !matches!(attr("locked"), None | Some("true" | "false")) {
            return Err(format!("invalid {prefix}locked"));
        }
        let key = |name| {
            attr(name)
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|v| (-10000..=10000).contains(v))
                .map(f64::from)
                .ok_or_else(|| format!("invalid {prefix}{name}"))
        };
        let value = |name| finite(&required(n, &format!("{prefix}{name}"))?, name);
        let xs = [key("x0")?, key("x1")?];
        let ys = [value("y0")?, value("y1")?];
        if !(1.0..=1024.0).contains(&(xs[1] - xs[0])) || ys.iter().any(|v| v.abs() > 10000.0) {
            return Err(format!("unsupported {prefix} key range"));
        }
        Ok(Some(Self { xs, ys }))
    }

    fn at(&self, time: f64) -> f64 {
        let [mut x, end] = self.xs;
        let [mut y, last] = self.ys;
        if time <= x {
            return y;
        }
        if time >= end {
            return last;
        }
        // Two SPLINE keys use LinearInterpolation; bracket on rounded sample X
        // but evaluate with the original accumulated knot coordinates.
        let samples = ((1.6 * (end - x) + 0.5) as usize).max(3);
        let dx = (end - x) / (samples - 1) as f64;
        let dy = (last - y) / (samples - 1) as f64;
        for _ in 1..samples {
            let next_x = x + dx;
            let next_y = y + dy;
            if next_x.round() > time {
                return y + (time - x) / (next_x - x) * (next_y - y);
            }
            x = next_x;
            y = next_y;
        }
        y
    }
}

fn motion_packets(
    n: Element<'_, '_>,
    angles: [f64; 2],
) -> Result<(Vec<MotionPacket>, [f64; 2]), String> {
    let yaw = CameraEnvelope::read(n, CAMERA_CURVES[0])?;
    let bank = CameraEnvelope::read(n, CAMERA_CURVES[1])?;
    let length = n
        .attribute("motion_blur_length")
        .unwrap_or("0")
        .parse::<u32>()
        .map_err(|_| "invalid motion_blur_length")?;
    let step = number(n, "motion_blur_timestep", 0.05)?;
    let decay = number(n, "motion_blur_decay", 0.03)?;
    if length > 32 || !(0.0..=1.0).contains(&step) || !(0.0..=1.0).contains(&decay) {
        return Err("unsupported motion blur settings".into());
    }
    if length == 0 && (yaw.is_some() || bank.is_some()) {
        return Err("camera curves require active motion blur".into());
    }
    let frame = f64::from(
        n.attribute("frame")
            .unwrap_or("1")
            .parse::<i32>()
            .map_err(|_| "invalid frame")?
            .max(0),
    );
    let evaluate = |t| {
        [
            yaw.as_ref().map_or(angles[0], |c| c.at(t)),
            bank.as_ref().map_or(angles[1], |c| c.at(t)),
        ]
    };
    let mut time = frame + f64::from(length) * step / 2.0;
    let packets = (1..=length)
        .map(|p| {
            time -= step;
            MotionPacket {
                yaw_bank: evaluate(time),
                weight_scale: (1.0 - f64::from(p * p) * decay * 0.07 / f64::from(length)).max(0.01),
            }
        })
        .collect();
    Ok((packets, evaluate(frame)))
}

fn number<'i>(n: impl AttrLookup<'i>, key: &str, default: f64) -> Result<f64, String> {
    n.attribute(key).map_or(Ok(default), |s| finite(s, key))
}
fn vector<T: std::str::FromStr, const N: usize>(
    n: Element<'_, '_>,
    key: &str,
) -> Result<[T; N], String> {
    required(n, key)?
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<Vec<_>, _>>()
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| format!("expected {N} values for {key}"))
}
fn allowed(n: Element<'_, '_>, keys: &[&str]) -> Result<(), String> {
    allowed_with(n, keys, |_, _| Ok(false))
}

const XFORM_HEADER_KEYS: &[&str] = &[
    "name",
    "weight",
    "color",
    "symmetry",
    "color_type",
    "material",
    "material_speed",
    "opacity",
    "mod_gamma",
    "mod_gamma_speed",
    "mod_contrast",
    "mod_contrast_speed",
    "mod_saturation",
    "mod_saturation_speed",
    "mod_hue",
    "mod_hue_speed",
    "coefs",
    "yzCoefs",
    "zxCoefs",
    "post",
    "yzPost",
    "zxPost",
    "chaos",
];

fn allowed_xform_attrs<'a, 'i>(
    n: Element<'a, 'i>,
    keys: &[&str],
    extra: impl Fn(&str, &str, VarScope<'a, 'i>) -> Result<bool, String>,
) -> Result<(), String> {
    if n.tag_name().namespace().is_some() {
        return Err("namespaced element is unsupported".into());
    }
    for a in n.attributes() {
        if a.namespace().is_some() {
            return Err(format!(
                "unsupported {} attribute: {}",
                n.tag_name().name(),
                display_attr_name(a.name())
            ));
        }
        let (canon, inst) = strip_index(a.name());
        if let Some((inst_prefix, base)) = inst {
            if XFORM_HEADER_KEYS.contains(&base)
                || base.starts_with("wfield_")
                || matches!(base, "sattractor3D" | "dc_perlin")
            {
                return Err(format!(
                    "unsupported indexed {} attribute: {}",
                    n.tag_name().name(),
                    display_attr_name(a.name())
                ));
            }
            if n.attribute(inst_prefix).is_none() {
                return Err(format!(
                    "indexed attribute {} requires matching {} variation",
                    display_attr_name(a.name()),
                    display_attr_name(inst_prefix)
                ));
            }
            if n.attribute("wfield_var_param1_var_name")
                .is_some_and(|w| w == base && w != "eclipse")
            {
                return Err(format!(
                    "unsupported weighting field parameter target on indexed variation: {base}"
                ));
            }
        }
        let scope = VarScope { elem: n, inst };
        if !keys.contains(&canon.as_ref()) && !extra(canon.as_ref(), a.value(), scope)? {
            return Err(format!(
                "unsupported {} attribute: {}",
                n.tag_name().name(),
                display_attr_name(a.name())
            ));
        }
    }
    Ok(())
}

fn allowed_with(
    n: Element<'_, '_>,
    keys: &[&str],
    extra: impl Fn(&str, &str) -> Result<bool, String>,
) -> Result<(), String> {
    if n.tag_name().namespace().is_some() {
        return Err("namespaced element is unsupported".into());
    }
    for a in n.attributes() {
        if a.namespace().is_some() || (!keys.contains(&a.name()) && !extra(a.name(), a.value())?) {
            return Err(format!(
                "unsupported {} attribute: {}",
                n.tag_name().name(),
                a.name()
            ));
        }
    }
    Ok(())
}
fn disabled_gradient_field(n: Element<'_, '_>, key: &str, value: &str) -> Result<bool, String> {
    let (prefix, field, require_disabled) = if let Some((curve, field)) = key.split_once("_curve_")
    {
        if !matches!(
            curve,
            "grad_edit_hue" | "grad_edit_saturation" | "grad_edit_luminosity"
        ) {
            return Ok(false);
        }
        (&key[..curve.len() + "_curve_".len()], field, false)
    } else if let Some((curve, field)) = key.split_once("Curve_") {
        if n.tag_name().name() != "layer"
            || !matches!(
                curve,
                "gradientEditorHue" | "gradientEditorSaturation" | "gradientEditorLuminosity"
            )
        {
            return Ok(false);
        }
        (&key[..curve.len() + "Curve_".len()], field, true)
    } else {
        return Ok(false);
    };
    let attr = |suffix: &str| n.attribute(format!("{prefix}{suffix}").as_str());
    let invalid = || format!("invalid {key}");
    if attr("enabled").map_or(require_disabled, |flag| flag != "false") {
        return Err(format!(
            "unsupported enabled gradient editor curve or missing disabled flag: {prefix}"
        ));
    }
    match field {
        "enabled" => {}
        "locked" if matches!(value, "true" | "false") => {}
        "interpolation" if matches!(value, "SPLINE" | "BEZIER" | "LINEAR") => {}
        "view_xmin" | "view_xmax" | "selected_idx" => {
            value.parse::<i32>().map_err(|_| invalid())?;
        }
        "view_ymin" | "view_ymax" => {
            finite(value, key)?;
        }
        "point_count" => {
            value
                .parse::<i32>()
                .ok()
                .filter(|v| (0..=256).contains(v))
                .ok_or_else(invalid)?;
        }
        _ => {
            let Some(axis) = field
                .as_bytes()
                .first()
                .filter(|axis| matches!(axis, b'x' | b'y'))
            else {
                return Ok(false);
            };
            let index_text = &field[1..];
            if index_text.is_empty() || !index_text.bytes().all(|v| v.is_ascii_digit()) {
                return Ok(false);
            }
            let count = attr("point_count")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let index = index_text.parse::<i32>().map_err(|_| invalid())?;
            if index >= count || index.to_string() != index_text {
                return Err(invalid());
            }
            if *axis == b'x' {
                value.parse::<i32>().map_err(|_| invalid())?;
            } else {
                finite(value, key)?;
            }
        }
    }
    Ok(true)
}

fn child_elements<'a, 'i>(n: Element<'a, 'i>) -> Result<Vec<Element<'a, 'i>>, String> {
    let mut elements = Vec::new();
    for child in n.children() {
        if child.is_element() {
            elements.push(child);
        } else if child.is_pi()
            || child.text().is_some_and(|s| !s.trim().is_empty()) && child.is_text()
        {
            return Err(format!("unexpected content inside {}", n.tag_name().name()));
        }
    }
    Ok(elements)
}

impl Scene {
    pub fn background_image_path(&self) -> Option<&str> {
        self.background_image_path.as_deref()
    }

    /// Bind a decoded backdrop supplied by the caller, without performing I/O.
    pub fn bind_background_image(&mut self, image: crate::BackdropImage) {
        self.background_image = Some(image);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct StillContract {
    density_radius_zero: bool,
    gradient_map_fallback: bool,
    denoiser_fallback: bool,
    writer_filter_defaults: bool,
    known_optix_metadata: bool,
}

impl StillContract {
    const STRICT: Self = Self {
        density_radius_zero: false,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: false,
        known_optix_metadata: false,
    };
    const DENSITY_RADIUS_ZERO: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: false,
        known_optix_metadata: false,
    };
    pub(crate) const LINUX_CORPUS: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: true,
        denoiser_fallback: true,
        writer_filter_defaults: true,
        known_optix_metadata: false,
    };
    pub(crate) const EXPLICIT_NO_DENOISING: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: true,
        known_optix_metadata: false,
    };
    pub(crate) const CPU_NO_DENOISING: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: true,
        known_optix_metadata: true,
    };
}

pub fn parse(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::STRICT)
}

/// Report whether `xml` is a solid-rendered flame root element, normalizing
/// JWildfire `#N#` indexed variation attributes before parsing.
pub fn is_solid_flame_xml(xml: &str) -> bool {
    normalize_indexed_attrs(xml).is_ok_and(|normalized| {
        Document::parse(&normalized)
            .is_ok_and(|doc| doc.root_element().attribute("sld_render_enabled") == Some("1"))
    })
}

/// Resolve an unchanged input under a still request that explicitly fixes
/// density estimation radius to zero, as the pinned corpus oracle does.
/// Invalid density settings and all other unsupported settings still fail.
pub fn parse_with_density_radius_zero(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::DENSITY_RADIUS_ZERO)
}

/// Resolve an unchanged input under the pinned Linux corpus contract.
/// JWildfire 9.20 resolves OPTIX and OIDN to NONE on Linux.
pub fn parse_linux_corpus_still(xml: &str) -> Result<Scene, String> {
    if !cfg!(target_os = "linux") {
        return Err("the pinned corpus still contract requires Linux".into());
    }
    parse_still(xml, StillContract::LINUX_CORPUS)
}

/// Resolve an unchanged input under the ordinary desktop preview's explicit
/// no-denoising contract.
///
/// The preview accepts a document that omits the denoiser fields or
/// explicitly selects `ai_post_denoiser="NONE"` with finite companion
/// settings. Active or legacy `OPTIX`/`OIDN` requests, and companion
/// settings without `NONE`, are rejected; unlike the Linux corpus contract,
/// they are never resolved to `NONE`. The effective density-estimation radius
/// is zero, the Windows gradient-map fallback is not applied, and Java writer
/// filter defaults are accepted. The source XML is never rewritten.
pub fn parse_explicit_no_denoising_still(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::EXPLICIT_NO_DENOISING)
}

/// Resolve an unchanged input for a per-job CPU render whose user explicitly
/// chose no denoising.
///
/// This extends parse_explicit_no_denoising_still with the one active request
/// the explicit choice can safely supersede: OPTIX selected with valid
/// ai_post_denoiser_only_for_cpu (absent, 0, or 1) and finite
/// post_optix_denoiser_blend metadata. That metadata is known and ignored,
/// because the job does not run a denoiser. OIDN, unknown selectors, malformed
/// companion values, companion settings without a selector, and every other
/// active unsupported feature still fail closed. The source XML is never
/// rewritten, so accepting the metadata does not alter document bytes.
pub fn parse_cpu_no_denoising_still(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::CPU_NO_DENOISING)
}

fn parse_still(xml: &str, contract: StillContract) -> Result<Scene, String> {
    let normalized = normalize_indexed_attrs(xml)?;
    let doc = Document::parse(&normalized).map_err(|err| err.to_string())?;
    parse_still_root(doc.root_element(), contract, false, |_, _| false)
}

const ZERO_PERLIN_SETTINGS: &[(&str, f64)] = &[
    ("dc_perlin_shape", 0.0),
    ("dc_perlin_map", 0.0),
    ("dc_perlin_select_centre", 0.0),
    ("dc_perlin_select_range", 1.0),
    ("dc_perlin_centre", 0.25),
    ("dc_perlin_range", 0.25),
    ("dc_perlin_edge", 0.0),
    ("dc_perlin_scale", 1.0),
    ("dc_perlin_octaves", 2.0),
    ("dc_perlin_amps", 2.0),
    ("dc_perlin_freqs", 2.0),
    ("dc_perlin_z", 0.0),
    ("dc_perlin_select_bailout", 10.0),
    ("dc_perlin_color_only", 0.0),
];

const ATTRACTOR_FIXED: &[(&str, &str)] = &[
    ("sattractor3D_presetId", "14"),
    ("sattractor3D_steps", "5"),
    ("sattractor3D_facets", "3"),
    ("sattractor3D_warmup", "1000"),
    ("sattractor3D_param_d", "0.0"),
    ("sattractor3D_param_e", "0.0"),
    ("sattractor3D_param_f", "0.0"),
    ("sattractor3D_param_g", "0.0"),
    ("sattractor3D_param_h", "0.0"),
    ("sattractor3D_scale_x", "1.0"),
    ("sattractor3D_scale_y", "1.0"),
    ("sattractor3D_scale_z", "1.0"),
    ("sattractor3D_offset_x", "0.0"),
    ("sattractor3D_offset_y", "0.0"),
    ("sattractor3D_offset_z", "0.0"),
    ("sattractor3D_subdiv_level", "0"),
    ("sattractor3D_subdiv_smooth_passes", "12"),
    ("sattractor3D_subdiv_smooth_lambda", "0.42"),
    ("sattractor3D_subdiv_smooth_mu", "-0.45"),
    ("sattractor3D_blend_colormap", "1"),
    ("sattractor3D_displ_amount", "0.1"),
    ("sattractor3D_blend_displ_map", "1"),
    ("sattractor3D_receive_only_shadows", "0"),
    (
        "sattractor3D_xformula",
        "28312F706172616D5F62202D20706172616D5F61292A78202B7A202B20782A79",
    ),
    ("sattractor3D_yformula", "2D706172616D5F622A79202D782A78"),
    ("sattractor3D_zformula", "2D78202D706172616D5F632A7A"),
];
const ATTRACTOR_NUMERIC: &[&str] = &[
    "sattractor3D_radius",
    "sattractor3D_stepTime",
    "sattractor3D_start_x",
    "sattractor3D_start_y",
    "sattractor3D_start_z",
    "sattractor3D_param_a",
    "sattractor3D_param_b",
    "sattractor3D_param_c",
];

fn read_attractor(c: Element<'_, '_>) -> Result<crate::strange_attractor::Attractor, String> {
    for &(key, expected) in ATTRACTOR_FIXED {
        let actual = c.attribute(key).ok_or_else(|| format!("missing {key}"))?;
        let matches = if let Ok(expected) = expected.parse::<f64>() {
            finite(actual, key)? == expected
        } else {
            actual.eq_ignore_ascii_case(expected)
        };
        if !matches {
            return Err(format!("unsupported {key}"));
        }
    }
    let read = |key| {
        finite(
            c.attribute(key).ok_or_else(|| format!("missing {key}"))?,
            key,
        )
    };
    let radius = read("sattractor3D_radius")?;
    let dt = read("sattractor3D_stepTime")?;
    if !(0.001..=1.0).contains(&radius) || !(0.001..=0.1).contains(&dt) {
        return Err("unsupported sattractor3D integration settings".into());
    }
    crate::strange_attractor::Attractor::build(
        5000,
        1000,
        radius,
        dt,
        [
            read("sattractor3D_start_x")?,
            read("sattractor3D_start_y")?,
            read("sattractor3D_start_z")?,
        ],
        [
            read("sattractor3D_param_a")?,
            read("sattractor3D_param_b")?,
            read("sattractor3D_param_c")?,
        ],
    )
}

pub(crate) fn parse_still_root(
    n: Element<'_, '_>,
    contract: StillContract,
    allow_solid_focus: bool,
    extra_root_attribute: impl Fn(&str, &str) -> bool,
) -> Result<Scene, String> {
    let layered = match n.tag_name().name() {
        "jwf-flame" => true,
        "flame" => false,
        _ => return Err("expected a single flame or jwf-flame element".into()),
    };
    // Quality is a CLI setting; legacy estimator fields are not implemented.
    allowed_with(
        n,
        &[
            "name",
            "version",
            "size",
            "center",
            "scale",
            "rotate",
            "oversample",
            "filter",
            "filter_kernel",
            "filter_type",
            "filter_sharpness",
            "filter_low_density",
            "quality",
            "background",
            "background_image",
            "background_type",
            "background_ul",
            "background_ur",
            "background_ll",
            "background_lr",
            "background_cc",
            "bg_transparency",
            "fg_opacity",
            "brightness",
            "balancing_red",
            "balancing_green",
            "balancing_blue",
            "white_level",
            "contrast",
            "vibrancy",
            "low_density_brightness",
            "gamma",
            "gamma_threshold",
            "smooth_gradient",
            "saturation",
            "estimator_enabled",
            "estimator_radius",
            "estimator_minimum",
            "estimator_curve",
            "de_radius",
            "de_curve",
            "de_comparison_line",
            "filter_comparison_line",
            "orientation",
            "swarm_size",
            "hue",
            "lightness",
            "temporal_samples",
            "resolution_profile",
            "quality_profile",
            "zbuffer_scale",
            "zbuffer_bias",
            "zbuffer_shift",
            "zbuffer_filename",
            "post_blur_radius",
            "post_blur_fade",
            "post_blur_falloff",
            "mixer_mode",
            "ai_post_denoiser",
            "ai_post_denoiser_only_for_cpu",
            "post_optix_denoiser_blend",
            "frame",
            "frame_count",
            "fps",
            "post_symmetry_type",
            "post_symmetry_order",
            "post_symmetry_centre_x",
            "post_symmetry_centre_y",
            "post_symmetry_distance",
            "post_symmetry_rotation",
            "antialias_amount",
            "antialias_radius",
            "cam_zoom",
            "cam_pitch",
            "cam_roll",
            "preserve_z",
            "cam_yaw",
            "cam_dof",
            "cam_dof_shape",
            "new_dof",
            "cam_xfocus",
            "cam_yfocus",
            "cam_zfocus",
            "cam_zpos",
            // These legacy fields have no reader in JWildfire 9.20.
            "color_oversample",
            "shading_shading",
            "sample_jittering",
            "estimator_kernel",
            "post_noise_filter",
            "post_noise_filter_threshold",
            "de_filter_radius",
            "meta_info_uuid",
            "meta_info_author",
            "meta_info_creation_time",
            "meta_info_comment",
            "meta_info_tags",
            "filter_indicator",
            "cam_dof_area",
            "cam_dof_exponent",
            "cam_dof_scale",
            "cam_dof_rotate",
            "cam_dof_fade",
            "cam_dof_param1",
            "cam_dof_param2",
            "cam_dof_param3",
            "cam_dof_param4",
            "cam_dof_param5",
            "cam_persp",
            "cam_perspective",
            "cam_pos_x",
            "cam_pos_y",
            "cam_pos_z",
        ],
        |key, value| {
            if !layered
                && !allow_solid_focus
                && (matches!(
                    key,
                    "motion_blur_length" | "motion_blur_timestep" | "motion_blur_decay"
                ) || CAMERA_CURVES.iter().any(|prefix| {
                    key.strip_prefix(prefix)
                        .is_some_and(|field| field == "locked" || CURVE_FIELDS.contains(&field))
                }))
            {
                return Ok(true);
            }
            if extra_root_attribute(key, value) {
                return Ok(true);
            }
            if contract.gradient_map_fallback
                && !layered
                && n.attribute("gradient_map").is_some()
                && matches!(
                    key,
                    "gradient_map"
                        | "gradient_map_hoffset"
                        | "gradient_map_hscale"
                        | "gradient_map_voffset"
                        | "gradient_map_vscale"
                        | "gradient_map_lcolor_add"
                        | "gradient_map_lcolor_scale"
                )
            {
                Ok(true)
            } else {
                disabled_gradient_field(n, key, value)
            }
        },
    )?;
    for key in ["estimator_enabled", "filter_indicator"] {
        if n.attribute(key).is_some_and(|value| value != "0") {
            return Err(format!("unsupported non-default {key}"));
        }
    }
    if n.attribute("de_filter_radius").is_some() && !canonical_opening_tag(n) {
        return Err("de_filter_radius requires canonical double-quoted attributes".into());
    }
    number(n, "de_filter_radius", 0.0)?;
    if number(n, "de_radius", 0.0)? != 0.0 && !contract.density_radius_zero {
        return Err("active density estimation is unsupported".into());
    }
    for key in [
        "de_curve",
        "de_comparison_line",
        "filter_comparison_line",
        "hue",
        "lightness",
    ] {
        number(n, key, 0.0)?;
    }
    match n.attribute("ai_post_denoiser") {
        Some("NONE") => {
            number(n, "post_optix_denoiser_blend", 0.0)?;
        }
        Some("OPTIX") if contract.known_optix_metadata => {
            if !matches!(
                n.attribute("ai_post_denoiser_only_for_cpu"),
                None | Some("0" | "1")
            ) {
                return Err("invalid ai_post_denoiser_only_for_cpu".into());
            }
            number(n, "post_optix_denoiser_blend", 0.0)?;
        }
        Some("OPTIX" | "OIDN") | None if contract.denoiser_fallback => {
            if !matches!(
                n.attribute("ai_post_denoiser_only_for_cpu"),
                None | Some("0" | "1")
            ) {
                return Err("invalid ai_post_denoiser_only_for_cpu".into());
            }
            number(n, "post_optix_denoiser_blend", 0.0)?;
        }
        None if n.attribute("ai_post_denoiser_only_for_cpu").is_none()
            && n.attribute("post_optix_denoiser_blend").is_none() => {}
        _ => return Err("unsupported ai_post_denoiser settings".into()),
    }
    if !matches!(n.attribute("mixer_mode"), None | Some("OFF")) {
        return Err("unsupported mixer_mode".into());
    }
    let saturation = number(n, "saturation", 1.0)?;
    let solid_supported = is_supported_solid_root(n, allow_solid_focus);
    let max_oversample = if solid_supported { 6 } else { 3 };
    let oversample = n
        .attribute("oversample")
        .unwrap_or("1")
        .parse::<usize>()
        .map_err(|_| format!("oversample must be an integer in 1..={max_oversample}"))?;
    if !(1..=max_oversample).contains(&oversample) {
        return Err(format!("oversample must be in 1..={max_oversample}"));
    }
    if number(n, "temporal_samples", 1.0)? != 1.0 {
        return Err("unsupported non-default temporal_samples".into());
    }
    let background = read_background_color(n, "background")?;
    let gradient = match n.attribute("background_type") {
        None | Some("SINGLE_COLOR") => None,
        Some(kind @ ("GRADIENT_2X2" | "GRADIENT_2X2_C")) => Some(Gradient {
            corners: [
                read_background_color(n, "background_ul")?,
                read_background_color(n, "background_ur")?,
                read_background_color(n, "background_ll")?,
                read_background_color(n, "background_lr")?,
            ],
            center: if kind == "GRADIENT_2X2_C" {
                Some(read_background_color(n, "background_cc")?)
            } else {
                None
            },
        }),
        _ => return Err("unsupported background_type".into()),
    };
    let [width, height] = vector::<usize, 2>(n, "size")?;
    let center = vector::<f64, 2>(n, "center")?;
    let root_supported_solid = is_supported_solid_root(n, allow_solid_focus);
    let root_dof = number(n, "cam_dof", 0.0)?;
    let dof_shape = n.attribute("cam_dof_shape").unwrap_or("BUBBLE");
    let valid_dof_shape = if allow_solid_focus {
        if root_supported_solid {
            matches!(dof_shape, "BUBBLE" | "RECT" | "CLOVERLEAF" | "SINEBLUR")
        } else {
            dof_shape == "BUBBLE"
        }
    } else {
        matches!(
            dof_shape,
            "BUBBLE" | "RECT" | "CLOVERLEAF" | "SINEBLUR" | "NBLUR"
        )
    };
    if !valid_dof_shape {
        return Err("unsupported cam_dof_shape".into());
    }
    if n.attribute("cam_dof_param1").is_some() {
        let allow_p1 = if allow_solid_focus {
            root_supported_solid && matches!(dof_shape, "RECT" | "SINEBLUR")
        } else {
            matches!(dof_shape, "RECT" | "SINEBLUR" | "NBLUR")
        };
        if !allow_p1 {
            return Err("unsupported flame attribute: cam_dof_param1".into());
        }
    }
    for key in [
        "cam_dof_param2",
        "cam_dof_param3",
        "cam_dof_param4",
        "cam_dof_param5",
    ] {
        if n.attribute(key).is_some() && (allow_solid_focus || dof_shape != "NBLUR") {
            return Err(format!("unsupported flame attribute: {key}"));
        }
    }
    if root_supported_solid
        && (root_dof != 0.0
            || dof_shape != "BUBBLE"
            || n.attribute("cam_dof").is_some()
            || n.attribute("cam_dof_shape").is_some()
            || n.attribute("cam_dof_param1").is_some()
            || n.attribute("new_dof").is_some())
        && !canonical_solid_xml(n)
    {
        return Err("solid DOF settings require canonical double-quoted attributes".into());
    }
    if n.attribute("new_dof")
        .is_some_and(|v| !matches!(v, "0" | "1"))
    {
        return Err("unsupported new_dof value".into());
    }
    let cam_xfocus = number(n, "cam_xfocus", 0.0)?;
    let cam_yfocus = number(n, "cam_yfocus", 0.0)?;
    let cam_zfocus = number(n, "cam_zfocus", 0.0)?;
    let cam_zpos = number(n, "cam_zpos", 0.0)?;
    let cam_dof_area = number(n, "cam_dof_area", 0.5)?;
    let cam_dof_exponent = number(n, "cam_dof_exponent", 2.0)?;
    let cam_dof_scale = number(n, "cam_dof_scale", 1.0)?;
    let cam_dof_rotate = number(n, "cam_dof_rotate", 0.0)?;
    let cam_dof_fade = number(n, "cam_dof_fade", 1.0)?;
    let cam_dof_param1 = number(n, "cam_dof_param1", 0.0)?;
    let cam_dof_param2 = number(n, "cam_dof_param2", 0.0)?;
    let cam_dof_param3 = number(n, "cam_dof_param3", 0.0)?;
    let cam_dof_param4 = number(n, "cam_dof_param4", 0.0)?;
    let cam_dof_param5 = number(n, "cam_dof_param5", 0.0)?;
    let dof = if !allow_solid_focus && root_dof.abs() > 1.0e-8 {
        if !canonical_attr_tokens(
            n,
            &[
                "cam_dof",
                "new_dof",
                "cam_dof_shape",
                "cam_xfocus",
                "cam_yfocus",
                "cam_zfocus",
                "cam_zpos",
                "cam_dof_area",
                "cam_dof_exponent",
                "cam_dof_scale",
                "cam_dof_rotate",
                "cam_dof_fade",
                "cam_dof_param1",
                "cam_dof_param2",
                "cam_dof_param3",
                "cam_dof_param4",
                "cam_dof_param5",
            ],
        ) {
            return Err(
                "ordinary active DOF settings require canonical double-quoted attributes".into(),
            );
        }
        let clamped_fade = cam_dof_fade.clamp(0.0, 1.0);
        let fade_random = if clamped_fade <= 1.0e-8 {
            false
        } else if clamped_fade >= 1.0 - 1.0e-8 {
            true
        } else {
            return Err("unsupported non-deterministic cam_dof_fade".into());
        };
        let is_x86_64_verified = cfg!(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ));
        let focus = if n.attribute("new_dof") == Some("1") {
            if !is_x86_64_verified {
                return Err("active new_dof requires Linux or Windows x86-64".into());
            }
            CameraDofFocus::New {
                center: [cam_xfocus, cam_yfocus, cam_zfocus],
                area: cam_dof_area,
                exponent: cam_dof_exponent,
            }
        } else {
            CameraDofFocus::Legacy { cam_z: cam_zpos }
        };
        let shape = match dof_shape {
            "BUBBLE" => CameraDofShape::Bubble,
            "RECT" => CameraDofShape::Rect {
                width: cam_dof_param1,
            },
            "CLOVERLEAF" => CameraDofShape::Cloverleaf,
            "SINEBLUR" => {
                if cam_dof_param1.max(0.0) != 1.0 && !is_x86_64_verified {
                    return Err(
                        "SINEBLUR DOF with power != 1 requires Linux or Windows x86-64".into(),
                    );
                }
                CameraDofShape::SineBlur {
                    power: cam_dof_param1,
                }
            }
            "NBLUR" => {
                let edges = ftoi(cam_dof_param1).max(3);
                if edges > 16_384 {
                    return Err("nBlur DOF supports at most 16384 edges".into());
                }
                let stripes = ftoi(cam_dof_param2);
                if stripes.unsigned_abs() > 1024 {
                    return Err("nBlur DOF supports at most 1024 stripes".into());
                }
                CameraDofShape::NBlur {
                    edges,
                    stripes,
                    ratio_stripes: cam_dof_param3.clamp(0.0, 2.0),
                    hole: cam_dof_param4.clamp(0.0, 1.0),
                    circle: ftoi(cam_dof_param5).clamp(0, 1) != 0,
                }
            }
            _ => return Err("unsupported cam_dof_shape".into()),
        };
        Some(CameraDof {
            amount_10: 0.1 * root_dof,
            scale: cam_dof_scale,
            rotate: cam_dof_rotate,
            fade_random,
            focus,
            shape,
        })
    } else {
        None
    };
    let order = n
        .attribute("post_symmetry_order")
        .unwrap_or("3")
        .parse::<i32>()
        .map_err(|_| "invalid post_symmetry_order")?;
    let symmetry_center = [
        number(n, "post_symmetry_centre_x", 0.0)?,
        number(n, "post_symmetry_centre_y", 0.0)?,
    ];
    let point_symmetry = match n.attribute("post_symmetry_type") {
        None | Some("NONE") => None,
        Some("POINT") if !layered && !allow_solid_focus && (1..=16).contains(&order) => {
            Some((symmetry_center, order as usize))
        }
        _ => return Err("unsupported post_symmetry_type or order".into()),
    };
    number(n, "post_symmetry_distance", 0.0)?;
    number(n, "post_symmetry_rotation", 0.0)?;
    for key in ["zbuffer_scale", "zbuffer_bias", "zbuffer_shift"] {
        number(n, key, 0.0)?;
    }
    if !matches!(
        n.attribute("zbuffer_filename"),
        None | Some("PRE_ZBUF" | "POST_DEPTH")
    ) {
        return Err("unsupported zbuffer_filename".into());
    }
    if let Some(radius) = n.attribute("post_blur_radius") {
        if radius
            .parse::<i32>()
            .map_err(|_| "invalid post_blur_radius")?
            > 0
        {
            return Err("active post blur is unsupported".into());
        }
    }
    number(n, "post_blur_fade", 0.95)?;
    number(n, "post_blur_falloff", 2.0)?;
    for key in ["frame", "frame_count", "fps"] {
        if let Some(value) = n.attribute(key) {
            value.parse::<i32>().map_err(|_| format!("invalid {key}"))?;
        }
    }
    let ppu = finite(&required(n, "scale")?, "scale")?;
    let zoom = number(n, "cam_zoom", 1.)?;
    let roll_degrees = number(n, "rotate", 0.)?;
    // Legacy pitch/yaw are radians in XML; Java stores them in degrees.
    let bank_degrees = number(n, "cam_roll", 0.)? * 180.0 / std::f64::consts::PI;
    let pitch_degrees = number(n, "cam_pitch", 0.)? * 180.0 / std::f64::consts::PI;
    let yaw_degrees = number(n, "cam_yaw", 0.)? * 180.0 / std::f64::consts::PI;
    let (shutter, [yaw_degrees, bank_degrees]) = motion_packets(n, [yaw_degrees, bank_degrees])?;
    let perspective = number(n, "cam_perspective", number(n, "cam_persp", 0.)?)?;
    let bg_transparency = match n.attribute("bg_transparency") {
        None | Some("0") => false,
        Some("1") => true,
        _ => return Err("bg_transparency must be 0 or 1".into()),
    };
    let foreground_opacity = number(n, "fg_opacity", 1.0)?;
    let brightness = number(n, "brightness", 4.)?;
    let white_level = number(n, "white_level", 220.0)?;
    let contrast = number(n, "contrast", 1.0)?;
    let vibrancy = number(n, "vibrancy", 1.0)?;
    let low_density_brightness = number(n, "low_density_brightness", 0.24)?;
    let gamma = number(n, "gamma", 4.)?;
    let threshold = number(n, "gamma_threshold", 0.04)?;
    let filter_radius = number(n, "filter", 0.0)?;
    use crate::filter::PrimaryKernel;
    let (primary_kernel, adaptive_filter) =
        match (n.attribute("filter_kernel"), n.attribute("filter_type")) {
            (
                Some(kernel @ ("GAUSSIAN" | "MITCHELL")),
                None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING"),
            ) if n.attribute("filter").is_some() => {
                // Thresholds are read but the fixed kernels never run the adaptive selector.
                number(n, "filter_sharpness", 4.0)?;
                number(n, "filter_low_density", 0.025)?;
                (
                    if kernel == "GAUSSIAN" {
                        PrimaryKernel::Gaussian
                    } else {
                        PrimaryKernel::Mitchell
                    },
                    None,
                )
            }
            (Some("SINEPOW10"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING"))
                if filter_radius == 0.0 && n.attribute("filter").is_some() =>
            {
                number(n, "filter_sharpness", 4.0)?;
                number(n, "filter_low_density", 0.025)?;
                (PrimaryKernel::SinePow10, None)
            }
            (Some("MITCHELL_SINEPOW"), None | Some("ADAPTIVE")) => (
                PrimaryKernel::MitchellSmooth,
                Some(AdaptiveFilter {
                    sharpness: number(n, "filter_sharpness", 4.0)?,
                    low_density: number(n, "filter_low_density", 0.025)?,
                }),
            ),
            (Some("MITCHELL_SMOOTH"), None | Some("GLOBAL_SHARPENING"))
                if filter_radius == 0.75
                    || (contract.writer_filter_defaults
                        && number(n, "filter_sharpness", 4.0)? == 4.0
                        && number(n, "filter_low_density", 0.025)? == 0.025) =>
            {
                number(n, "filter_sharpness", 4.0)?;
                number(n, "filter_low_density", 0.025)?;
                (PrimaryKernel::MitchellSmooth, None)
            }
            (None | Some("MITCHELL_SMOOTH"), None | Some("GLOBAL_SHARPENING"))
                if n.attribute("filter_sharpness").is_none()
                    && n.attribute("filter_low_density").is_none() =>
            {
                (PrimaryKernel::MitchellSmooth, None)
            }
            _ => return Err("unsupported filter kernel, type or thresholds".into()),
        };
    if !primary_kernel.supports_radius(filter_radius)
        || (filter_radius == 0.75
            && (adaptive_filter.is_some() || n.attribute("filter_kernel").is_none()))
    {
        return Err("unsupported radius for filter kernel".into());
    }
    if !(1..=2048).contains(&width)
        || !(1..=2048).contains(&height)
        || center.iter().any(|v| !v.is_finite())
        || ppu <= 0.
        || zoom <= 0.
        || brightness <= 0.
        || white_level <= 0.
        || contrast <= 0.
        || low_density_brightness < 0.
        || gamma < 0.
        || threshold < 0.
        || !(ppu * zoom).is_finite()
        || [roll_degrees, bank_degrees, pitch_degrees, yaw_degrees]
            .iter()
            .any(|angle| !(angle * std::f64::consts::PI).is_finite())
    {
        return Err("invalid size, camera or tone settings".into());
    }
    let mut antialias_amount = number(n, "antialias_amount", 0.25)?;
    let mut antialias_radius = number(n, "antialias_radius", 0.5)?;
    let layers = if layered {
        if n.attribute("smooth_gradient").is_some_and(|v| v != "0") {
            return Err("smooth_gradient belongs on individual layers of a jwf-flame".into());
        }
        let nodes = child_elements(n)?;
        if !(1..=16).contains(&nodes.len()) {
            return Err("expected 1..=16 layers".into());
        }
        nodes
            .into_iter()
            .map(|node| {
                if node.tag_name().name() != "layer" {
                    return Err("expected layer inside jwf-flame".into());
                }
                allowed_with(
                    node,
                    &["name", "visible", "weight", "density", "smooth_gradient"],
                    |key, value| {
                        if key.starts_with("gradientEditor") {
                            disabled_gradient_field(node, key, value)
                        } else {
                            Ok(false)
                        }
                    },
                )?;
                if node.attribute("visible").is_some_and(|v| v != "1") {
                    return Err("only visible layers are supported".into());
                }
                let weight = number(node, "weight", 1.0)?;
                let density = number(node, "density", 1.0)?;
                if !(0.0..=1.0).contains(&weight) || !(0.0..=1.0).contains(&density) {
                    return Err("layer weight and density must be in 0..=1".into());
                }
                read_layer(
                    node,
                    weight,
                    density,
                    false,
                    &mut antialias_amount,
                    &mut antialias_radius,
                )
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        vec![read_layer(
            n,
            1.0,
            1.0,
            allow_solid_focus,
            &mut antialias_amount,
            &mut antialias_radius,
        )?]
    };
    if layers
        .iter()
        .any(|layer| !layer.background_transforms.is_empty())
        && (!layered
            || layers.len() != 1
            || saturation != 1.0
            || n.attribute("background_image")
                .is_some_and(|v| !v.is_empty())
            || gradient
                .as_ref()
                .is_some_and(|g| g.corners != [[0; 3]; 4] || g.center.is_some_and(|c| c != [0; 3])))
    {
        return Err("bgxform requires a single-layer jwf-flame with solid or black gradient background and default saturation".into());
    }
    if !shutter.is_empty() {
        for layer in &layers {
            for transform in &layer.transforms {
                if transform.chaos.as_ref().is_some_and(|row| {
                    row.iter()
                        .zip(&layer.transforms)
                        .all(|(m, target)| m * target.weight == 0.0)
                }) {
                    return Err("motion blur with a null chaos row is unsupported".into());
                }
            }
            if layer
                .transforms
                .iter()
                .chain(&layer.final_transforms)
                .flat_map(|t| &t.variations)
                .any(|v| {
                    matches!(
                        v.kind,
                        VariationKind::PreBlur
                            | VariationKind::PreBlur3D
                            | VariationKind::Blur3D
                            | VariationKind::RadialBlur { .. }
                            | VariationKind::SubFlameWf { .. }
                    )
                })
            {
                return Err("motion blur with random variation setup is unsupported".into());
            }
        }
    }
    Ok(Scene {
        width,
        height,
        ppu,
        zoom,
        roll_degrees,
        bank_degrees,
        preserve_z: n.attribute("preserve_z") == Some("1"),
        point_symmetry,
        shutter,
        pitch_degrees,
        yaw_degrees,
        perspective,
        antialias: crate::Antialias {
            amount: antialias_amount,
            radius: antialias_radius,
        },
        camera_position: [
            number(n, "cam_pos_x", 0.0)?,
            number(n, "cam_pos_y", 0.0)?,
            number(n, "cam_pos_z", 0.0)?,
        ],
        dof,
        center,
        brightness,
        balance: [
            number(n, "balancing_red", 1.0)?,
            number(n, "balancing_green", 1.0)?,
            number(n, "balancing_blue", 1.0)?,
        ],
        white_level,
        bg_transparency,
        background,
        background_image_path: n
            .attribute("background_image")
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        background_image: None,
        gradient,
        foreground_opacity,
        contrast,
        vibrancy,
        saturation,
        low_density_brightness,
        gamma,
        threshold,
        filter_radius,
        primary_kernel,
        adaptive_filter,
        oversample,
        solid_supported,
        layers,
    })
}

fn read_background_color(n: Element<'_, '_>, key: &str) -> Result<[u8; 3], String> {
    if n.attribute(key).is_none() {
        return Ok([0; 3]);
    }
    let channels = vector::<f64, 3>(n, key)?;
    if channels.iter().any(|value| !value.is_finite()) {
        return Err(format!("{key} channels must be finite"));
    }
    Ok(channels.map(|value| (255.0 * value + 0.5) as u8))
}

fn affine_plane(n: Element<'_, '_>, key: &str, required: bool) -> Result<[f64; 6], String> {
    if !required && n.attribute(key).is_none() {
        return Ok([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
    let plane = vector::<f64, 6>(n, key)?;
    if plane.iter().any(|coef| !coef.is_finite()) {
        return Err(format!("{key} coefficients must be finite"));
    }
    Ok(plane)
}

fn has_non_element_angle_brackets(elem: Element<'_, '_>) -> bool {
    elem.document().root().descendants().any(|node| {
        if node.is_comment() || node.is_text() {
            node.text()
                .is_some_and(|t| t.contains('<') || t.contains('>'))
        } else if node.is_pi() {
            node.pi()
                .and_then(|pi| pi.value)
                .is_some_and(|v| v.contains('<') || v.contains('>'))
        } else {
            false
        }
    })
}

fn canonical_opening_tag(elem: Element<'_, '_>) -> bool {
    if elem.namespaces().next().is_some() || has_non_element_angle_brackets(elem) {
        return false;
    }
    let text = elem.document().input_text();
    let range = elem.range();
    let raw = &text[range.clone()];
    let tag = elem.tag_name().name();
    let Some(after_tag) = raw.strip_prefix('<').and_then(|s| s.strip_prefix(tag)) else {
        return false;
    };
    if !after_tag.starts_with(' ') {
        return false;
    }
    let is_xform = matches!(tag, "xform" | "finalxform");
    if is_xform
        && (!raw.ends_with("/>") || text.contains("</xform>") || text.contains("</finalxform>"))
    {
        return false;
    }
    let mut cursor = range.start + 1 + tag.len();
    for a in elem.attributes() {
        let arange = a.range();
        if arange.start < cursor || arange.end > range.end {
            return false;
        }
        if !text[cursor..arange.start]
            .bytes()
            .all(|b| b.is_ascii_whitespace())
        {
            return false;
        }
        let ar = &text[arange.clone()];
        let k = a.name();
        if !ar.starts_with(k)
            || ar.len() < k.len() + 3
            || ar.as_bytes()[k.len()..k.len() + 2] != *b"=\""
            || !ar.ends_with('"')
        {
            return false;
        }
        let inner = &ar[k.len() + 2..ar.len() - 1];
        if inner.contains('>') {
            return false;
        }
        if k != "name" && !k.starts_with("meta_info_") && inner != a.value() {
            return false;
        }
        cursor = arange.end;
    }
    let tail = &text[cursor..range.end];
    let after_ws = tail.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if is_xform {
        after_ws == "/>"
    } else {
        after_ws.starts_with('>') || after_ws.starts_with("/>")
    }
}

fn canonical_attr_tokens(elem: Element<'_, '_>, keys: &[&str]) -> bool {
    if has_non_element_angle_brackets(elem) {
        return false;
    }
    let text = elem.document().input_text();
    for a in elem.attributes() {
        let (canon, _) = strip_index(a.name());
        if !keys.contains(&canon.as_ref()) {
            continue;
        }
        let raw = &text[a.range()];
        let k = a.name();
        let v = a.value();
        if raw.len() != k.len() + v.len() + 3
            || !raw.starts_with(k)
            || raw.as_bytes()[k.len()..k.len() + 2] != *b"=\""
            || !raw.ends_with('"')
            || &raw[k.len() + 2..raw.len() - 1] != v
        {
            return false;
        }
    }
    true
}

fn canonical_solid_xml(n: Element<'_, '_>) -> bool {
    let text = n.document().input_text();
    if text.contains("<!--") || text.contains("<?") || text.contains("<![CDATA[") {
        return false;
    }
    let flame = if n.tag_name().name() == "flame" {
        n
    } else {
        match n.parent_element() {
            Some(parent) => parent,
            None => return false,
        }
    };
    if flame.tag_name().name() != "flame" || !text[flame.range()].ends_with("</flame>") {
        return false;
    }
    let root = n.document().root_element();
    root.descendants().filter(|d| d.is_element()).all(|elem| {
        if elem.namespaces().next().is_some() {
            return false;
        }
        let range = elem.range();
        if range.start > 0 && text.as_bytes()[range.start - 1] == b'>' {
            return false;
        }
        let raw = &text[range.clone()];
        let tag = elem.tag_name().name();
        let Some(after_tag) = raw.strip_prefix('<').and_then(|s| s.strip_prefix(tag)) else {
            return false;
        };
        let needs_space = matches!(tag, "flame" | "xform" | "finalxform" | "palette");
        let starts_ok = if needs_space {
            after_tag.starts_with(' ')
        } else {
            after_tag.starts_with(' ') || after_tag.starts_with('>') || after_tag.starts_with("/>")
        };
        if !starts_ok {
            return false;
        }
        if matches!(tag, "xform" | "finalxform") && !raw.ends_with("/>") {
            return false;
        }
        if tag == "palette" {
            let Some(body) = raw.strip_suffix("</palette>") else {
                return false;
            };
            let Some(gt) = body.find('>') else {
                return false;
            };
            if !body[gt + 1..]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b.is_ascii_whitespace())
            {
                return false;
            }
        }
        // Walk exact attribute ranges so gaps must be pure ASCII whitespace (catching
        // hidden xmlns:xml declarations without false-positiving on values like name="xmlns ...").
        let mut cursor = range.start + 1 + tag.len();
        for a in elem.attributes() {
            let arange = a.range();
            if arange.start < cursor || arange.end > range.end {
                return false;
            }
            if !text[cursor..arange.start]
                .bytes()
                .all(|b| b.is_ascii_whitespace())
            {
                return false;
            }
            let ar = &text[arange.clone()];
            let k = a.name();
            let v = a.value();
            if ar.len() != k.len() + v.len() + 3
                || !ar.starts_with(k)
                || ar.as_bytes()[k.len()..k.len() + 2] != *b"=\""
                || !ar.ends_with('"')
                || &ar[k.len() + 2..ar.len() - 1] != v
                || v.contains("/>")
                || v.contains('>')
            {
                return false;
            }
            if matches!(
                k,
                "chaos"
                    | "coefs"
                    | "post"
                    | "yzCoefs"
                    | "zxCoefs"
                    | "yzPost"
                    | "zxPost"
                    | "size"
                    | "center"
                    | "background"
                    | "bg_color_ul"
                    | "bg_color_ur"
                    | "bg_color_ll"
                    | "bg_color_lr"
                    | "bg_color_cc"
            ) && (v.is_empty()
                || v.starts_with(' ')
                || v.ends_with(' ')
                || v.contains("  ")
                || !v.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
            {
                return false;
            }
            cursor = arange.end;
        }
        let tail = &text[cursor..range.end];
        let trimmed = tail.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        if matches!(tag, "xform" | "finalxform") {
            trimmed == "/>"
        } else {
            trimmed.starts_with("/>") || trimmed.starts_with('>')
        }
    })
}

const MAX_SUBFLAME_DEPTH: usize = 3;
const MAX_SUBFLAME_NODES: usize = 64;
const MAX_SUBFLAME_XML_BYTES: usize = 512 * 1024;
const MAX_TOTAL_SUBFLAME_XML_BYTES: usize = 2 * 1024 * 1024;
const MAX_SUBFLAME_STEP_FANOUT: usize = 100_000;
const SUBFLAME_ATTRACTOR_FACE_WEIGHT: usize = 50_000;

#[derive(Default)]
struct SubFlameBudget {
    depth: usize,
    nodes: usize,
    total_xml_bytes: usize,
}

fn canonical_elem_attrs(elem: Element<'_, '_>) -> bool {
    if has_non_element_angle_brackets(elem) {
        return false;
    }
    let text = elem.document().input_text();
    elem.attributes().all(|a| {
        let raw = &text[a.range()];
        let k = a.name();
        if !raw.starts_with(k)
            || raw.len() < k.len() + 3
            || raw.as_bytes()[k.len()..k.len() + 2] != *b"=\""
            || !raw.ends_with('"')
        {
            return false;
        }
        let inner = &raw[k.len() + 2..raw.len() - 1];
        k == "name" || inner == a.value()
    })
}

fn validate_subflame_root_attrs(root: Element<'_, '_>) -> Result<(), String> {
    let parse_bool_int = |k: &str, v: &str| -> Result<(), String> {
        match v {
            "0" | "1" => Ok(()),
            _ => Err(format!("invalid subflame {k}: {v}")),
        }
    };
    let parse_i32 = |k: &str, v: &str| -> Result<(), String> {
        v.parse::<i32>()
            .map(|_| ())
            .map_err(|_| format!("invalid subflame {k}: {v}"))
    };
    let parse_vec = |k: &str, v: &str, n: usize| -> Result<(), String> {
        let parts: Vec<&str> = v.split_whitespace().collect();
        if parts.len() != n {
            return Err(format!("invalid subflame {k}: {v}"));
        }
        for part in parts {
            finite(part, k)?;
        }
        Ok(())
    };
    for attr in root.attributes() {
        let k = attr.name();
        let v = attr.value();
        if k.starts_with("gradient_map") || k == "background_image" {
            return Err(format!("unsupported subflame root attribute: {k}"));
        }
        if k.starts_with("grad_edit_") {
            continue;
        }
        if k.to_ascii_lowercase().contains("curve") && k != "estimator_curve" {
            return Err(format!("unsupported subflame motion curve attribute: {k}"));
        }
        if let Some(rest) = k.strip_prefix("sld_render_") {
            if rest.starts_with("material_refl_map_filename") {
                if !v.is_empty() {
                    return Err(format!("unsupported subflame {k}"));
                }
            } else if rest.starts_with("material_light_diif_func")
                || rest.starts_with("material_refl_mappping")
                || rest == "shadow_type"
            {
                if v.is_empty() {
                    return Err(format!("invalid subflame {k}"));
                }
            } else if matches!(
                rest,
                "enabled"
                    | "ao_enabled"
                    | "shadows_enabled"
                    | "ssao_enabled"
                    | "shadowmap_size"
                    | "material_count"
                    | "ligtht_count"
                    | "light_count"
                    | "ao_azimuth_samples"
                    | "ao_radius_samples"
            ) || rest.starts_with("light_shadows")
            {
                parse_i32(k, v)?;
            } else {
                finite(v, k)?;
            }
            continue;
        }
        match k {
            "name"
            | "version"
            | "resolution_profile"
            | "quality_profile"
            | "meta_info_uuid"
            | "shading_shading"
            | "filter_kernel"
            | "filter_type"
            | "estimator_kernel"
            | "background_type"
            | "cam_dof_shape"
            | "post_symmetry_type"
            | "post_bokeh_filter_kernel"
            | "ai_post_denoiser"
            | "zbuffer_filename" => {}
            "mixer_mode" => {
                if v != "OFF" {
                    return Err(format!("unsupported subflame mixer_mode: {v}"));
                }
            }
            "preserve_z"
            | "new_linear"
            | "new_dof"
            | "smooth_gradient"
            | "bg_transparency"
            | "sample_jittering"
            | "estimator_enabled"
            | "filter_indicator"
            | "post_noise_filter"
            | "ai_post_denoiser_only_for_cpu" => parse_bool_int(k, v)?,
            "size" | "center" => parse_vec(k, v, 2)?,
            "background" | "background_ul" | "background_ur" | "background_ll"
            | "background_lr" | "background_cc" => parse_vec(k, v, 3)?,
            "oversample"
            | "color_oversample"
            | "batches"
            | "frame"
            | "frame_count"
            | "post_symmetry_order" => parse_i32(k, v)?,
            "estimator_radius"
            | "estimator_minimum"
            | "scale"
            | "rotate"
            | "zoom"
            | "filter"
            | "filter_low_density"
            | "filter_sharpness"
            | "quality"
            | "brightness"
            | "low_density_brightness"
            | "contrast"
            | "gamma"
            | "gamma_threshold"
            | "vibrancy"
            | "saturation"
            | "white_level"
            | "fg_opacity"
            | "balancing_red"
            | "balancing_green"
            | "balancing_blue"
            | "temporal_samples"
            | "time"
            | "fps"
            | "antialias_amount"
            | "antialias_radius"
            | "estimator_curve"
            | "de_filter_radius"
            | "de_filter_amount"
            | "de_filter_curve"
            | "cam_zoom"
            | "cam_pitch"
            | "cam_yaw"
            | "cam_roll"
            | "cam_bank"
            | "cam_persp"
            | "cam_zpos"
            | "cam_pos_x"
            | "cam_pos_y"
            | "cam_pos_z"
            | "cam_xfocus"
            | "cam_yfocus"
            | "cam_zfocus"
            | "cam_dof"
            | "cam_dof_area"
            | "cam_dof_exponent"
            | "cam_dof_fade"
            | "cam_dof_rotate"
            | "cam_dof_scale"
            | "cam_dof_param1"
            | "post_blur_radius"
            | "post_blur_fade"
            | "post_blur_falloff"
            | "post_bokeh_activation"
            | "post_bokeh_brightness"
            | "post_bokeh_intensity"
            | "post_bokeh_size"
            | "post_noise_filter_threshold"
            | "post_optix_denoiser_blend"
            | "post_symmetry_distance"
            | "post_symmetry_centre_x"
            | "post_symmetry_centre_y"
            | "post_symmetry_rotation"
            | "zbuffer_scale"
            | "zbuffer_bias"
            | "zbuffer_shift" => {
                finite(v, k)?;
            }
            _ => return Err(format!("unsupported subflame root attribute: {k}")),
        }
    }
    Ok(())
}

fn parse_subflame_xml(raw_hex: &str, budget: &mut SubFlameBudget) -> Result<SubFlamePlan, String> {
    if raw_hex.is_empty() {
        return Err("subflame_wf requires non-empty inline subflame_wf_flame XML".into());
    }
    if !raw_hex.len().is_multiple_of(2) || !raw_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid subflame_wf_flame hex".into());
    }
    let byte_len = raw_hex.len() / 2;
    if byte_len > MAX_SUBFLAME_XML_BYTES {
        return Err("subflame_wf_flame exceeds maximum XML size".into());
    }
    if budget.depth >= MAX_SUBFLAME_DEPTH {
        return Err("subflame_wf exceeds maximum recursion depth".into());
    }
    if budget.nodes >= MAX_SUBFLAME_NODES {
        return Err("subflame_wf exceeds maximum subflame node budget".into());
    }
    if budget.total_xml_bytes.saturating_add(byte_len) > MAX_TOTAL_SUBFLAME_XML_BYTES {
        return Err("subflame_wf exceeds total subflame XML budget".into());
    }
    budget.nodes += 1;
    budget.total_xml_bytes += byte_len;

    let mut bytes = Vec::with_capacity(byte_len);
    for chunk in raw_hex.as_bytes().as_chunks::<2>().0 {
        let hex_val = |b: u8| match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => unreachable!(),
        };
        bytes.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
    }
    let xml =
        String::from_utf8(bytes).map_err(|_| "non-UTF-8 subflame_wf_flame XML".to_string())?;
    let normalized =
        normalize_indexed_attrs(&xml).map_err(|e| format!("invalid subflame_wf_flame XML: {e}"))?;
    let doc =
        Document::parse(&normalized).map_err(|e| format!("invalid subflame_wf_flame XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "flame" {
        return Err("subflame_wf_flame must contain a single flame element".into());
    }
    if !canonical_solid_xml(root) {
        return Err("subflame_wf_flame requires canonical double-quoted XML".into());
    }
    validate_subflame_root_attrs(root)?;
    let mut preserve_z = match root.attribute("preserve_z") {
        None | Some("0") => false,
        Some("1") => true,
        Some(_) => return Err("unsupported subflame preserve_z".into()),
    };
    if let Some(nl) = root.attribute("new_linear") {
        preserve_z = match nl {
            "0" => false,
            "1" => true,
            _ => return Err("unsupported subflame new_linear".into()),
        };
    }
    budget.depth += 1;
    let mut sub_aa_amount = 0.25;
    let mut sub_aa_radius = 0.5;
    let parsed = read_layer_inner(
        root,
        1.0,
        1.0,
        true,
        budget,
        &mut sub_aa_amount,
        &mut sub_aa_radius,
    );
    budget.depth -= 1;
    let layer = parsed?;
    Ok(SubFlamePlan {
        preserve_z,
        transforms: layer.transforms,
        final_transforms: layer.final_transforms,
    })
}

fn read_layer(
    n: Element<'_, '_>,
    weight: f64,
    density: f64,
    allow_solid_focus: bool,
    flame_aa_amount: &mut f64,
    flame_aa_radius: &mut f64,
) -> Result<Layer, String> {
    read_layer_inner(
        n,
        weight,
        density,
        allow_solid_focus,
        &mut SubFlameBudget::default(),
        flame_aa_amount,
        flame_aa_radius,
    )
}

fn is_supported_solid_root(n: Element<'_, '_>, allow_solid_focus: bool) -> bool {
    allow_solid_focus
        && matches!(
            n.attribute("sld_render_shadow_type"),
            None | Some("OFF" | "FAST" | "SMOOTH")
        )
}

fn read_layer_inner(
    n: Element<'_, '_>,
    weight: f64,
    density: f64,
    allow_solid_focus: bool,
    budget: &mut SubFlameBudget,
    flame_aa_amount: &mut f64,
    flame_aa_radius: &mut f64,
) -> Result<Layer, String> {
    let in_subflame = budget.depth > 0;
    let is_solid_root = is_supported_solid_root(n, allow_solid_focus);
    let shadow_free_solid = in_subflame || !allow_solid_focus || is_solid_root;
    let canonical_solid = std::cell::OnceCell::new();
    let is_canonical_root = || *canonical_solid.get_or_init(|| canonical_solid_xml(n));
    let mut transforms = Vec::new();
    let mut final_transforms = Vec::new();
    let mut finals = Vec::new();
    let mut background_transforms = Vec::new();
    let mut palette = None;
    let mut xforms = Vec::new();
    for c in child_elements(n)? {
        match c.tag_name().name() {
            "xform" => xforms.push(c),
            "finalxform" => finals.push(c),
            "bgxform" if !in_subflame => background_transforms.push(read_background_transform(c)?),
            "palette" if palette.is_none() => palette = Some(read_palette(c)?),
            name => return Err(format!("unsupported or duplicate flame child: {name}")),
        }
    }
    if !(1..=64).contains(&xforms.len()) {
        return Err("expected 1..=64 xforms".into());
    }
    if finals.len() > 64 {
        return Err("expected at most 64 finalxforms".into());
    }
    for (c, is_final) in xforms
        .iter()
        .map(|&c| (c, false))
        .chain(finals.into_iter().map(|c| (c, true)))
    {
        // Enforce the per-transform variation cap before attribute validation to avoid
        // quadratic work on adversarial multi-instance indexed inputs.
        let mut indexed_var_count = 0usize;
        for a in c.attributes() {
            if let Some((prefix, _)) = strip_index(a.name()).1 {
                if a.name() == prefix {
                    indexed_var_count += 1;
                    if indexed_var_count > 128 {
                        return Err("transform exceeds maximum supported variation count".into());
                    }
                }
            }
        }
        let canonical_tag = std::cell::OnceCell::new();
        let is_canonical_tag = || *canonical_tag.get_or_init(|| canonical_opening_tag(c));
        // Legacy JWildfire Flam3Reader/JWFFlameReader parse all ordinary xforms before
        // final xforms and update flame antialias settings whenever value > 0.
        if let Some(raw) = c.attribute("antialias_amount") {
            if !is_canonical_tag() {
                return Err(
                    "xform antialias_amount requires canonical double-quoted attributes".into(),
                );
            }
            let v = finite(raw, "antialias_amount")?;
            if v > 0.0 {
                *flame_aa_amount = v;
            }
        }
        if let Some(raw) = c.attribute("antialias_radius") {
            if !is_canonical_tag() {
                return Err(
                    "xform antialias_radius requires canonical double-quoted attributes".into(),
                );
            }
            let v = finite(raw, "antialias_radius")?;
            if v > 0.0 {
                *flame_aa_radius = v;
            }
        }
        let canonical_xform = std::cell::OnceCell::new();
        let is_canonical_solid = || {
            if in_subflame {
                true
            } else if is_solid_root {
                is_canonical_root()
            } else {
                *canonical_xform.get_or_init(|| canonical_elem_attrs(c))
            }
        };
        allowed_xform_attrs(
            c,
            &[
                "name",
                "weight",
                "color",
                "symmetry",
                "color_type",
                "material",
                "material_speed",
                "opacity",
                "mod_gamma",
                "mod_gamma_speed",
                "mod_contrast",
                "mod_contrast_speed",
                "mod_saturation",
                "mod_saturation_speed",
                "mod_hue",
                "mod_hue_speed",
                "antialias_amount",
                "antialias_radius",
                "coefs",
                "yzCoefs",
                "zxCoefs",
                "post",
                "yzPost",
                "zxPost",
                "chaos",
                "linear3D",
                "affine3D",
                "spherical3D",
                "spherical",
                "cylinder",
                "nBlur",
                "nBlur_numEdges",
                "nBlur_numStripes",
                "nBlur_ratioStripes",
                "nBlur_ratioHole",
                "nBlur_circumCircle",
                "nBlur_adjustToLinear",
                "nBlur_equalBlur",
                "nBlur_exactCalc",
                "nBlur_highlightEdges",
                "nb_numEdges",
                "nb_numStripes",
                "nb_ratioStripes",
                "nb_ratioHole",
                "nb_circumCircle",
                "nb_adjustToLinear",
                "nb_equalBlur",
                "nb_exactCalc",
                "nb_highlightEdges",
                "radial_blur",
                "radial_blur_angle",
                "curl",
                "curl_c1",
                "curl_c2",
                "gaussian_blur",
                "splits",
                "splits_x",
                "splits_y",
                "splits_lshear",
                "splits_rshear",
                "splits_ushear",
                "splits_dshear",
                "waves",
                "bubble",
                "lazysusan",
                "lazysusan_space",
                "lazysusan_twist",
                "lazysusan_spin",
                "lazysusan_x",
                "lazysusan_y",
                "bwraps7",
                "bwraps7_cellsize",
                "bwraps7_space",
                "bwraps7_gain",
                "bwraps7_inner_twist",
                "bwraps7_outer_twist",
                "spiral",
                "pdj",
                "pdj_a",
                "pdj_b",
                "pdj_c",
                "pdj_d",
                "disc",
                "hemisphere",
                "swirl",
                "rectangles",
                "rectangles_x",
                "rectangles_y",
                "curl3D",
                "curl3D_cx",
                "curl3D_cy",
                "curl3D_cz",
                "heart",
                "horseshoe",
                "cross",
                "bipolar",
                "bipolar_shift",
                "eJulia",
                "eJulia_power",
                "acosh",
                "acoth",
                "sqrt_atanh",
                "separation",
                "mobius_dragon_3D",
                "mobius_dragon_3D_re",
                "mobius_dragon_3D_im",
                "mobius_dragon_3D_x_spread",
                "mobius_dragon_3D_y_spread",
                "mobius_dragon_3D_z_spread",
                "mobius_dragon_3D_x_add",
                "mobius_dragon_3D_y_add",
                "mobius_dragon_3D_log_spread",
                "mobius_dragon_3D_line_enable",
                "mobius_dragon_3D_line_weight",
                "mobius_dragon_3D_line_color_shift",
                "mobius_dragon_3D_mag_color",
                "mobius_dragon_3D_mag_color_scale",
                "mobius_dragon_3D_iterations",
                "separation_x",
                "separation_xinside",
                "separation_y",
                "separation_yinside",
                "fan2",
                "fan2_x",
                "fan2_y",
                "diamond",
                "popcorn",
                "blur",
                "blur3D",
                "pre_blur",
                "pre_curl",
                "pre_curl_c1",
                "pre_curl_c2",
                "scry",
                "scry2",
                "scry2_sides",
                "scry2_star",
                "scry2_circle",
                "line",
                "line_delta",
                "line_phi",
                "pre_crop",
                "pre_crop_left",
                "pre_crop_right",
                "pre_crop_top",
                "pre_crop_bottom",
                "pre_crop_scatter_area",
                "pre_crop_zero",
                "xerf",
                "glynnia",
                "waveblur_wf",
                "waveblur_wf_count",
                "waveblur_wf_phase",
                "waveblur_wf_amplitude_z",
                "waveblur_wf_damping_z",
                "waveblur_wf_direct_color",
                "waveblur_wf_color_scale",
                "waveblur_wf_color_offset",
                "dc_carpet",
                "dc_carpet_origin",
                "dc_cylinder2",
                "dc_cylinder2_offset",
                "dc_cylinder2_angle",
                "dc_cylinder2_scale",
                "dc_cylinder2_x",
                "dc_cylinder2_y",
                "dc_cylinder2_blur",
                "waves2_radial",
                "waves2_radial_w2r_scalex",
                "waves2_radial_w2r_scaley",
                "waves2_radial_w2r_freqx",
                "waves2_radial_w2r_freqy",
                "waves2_radial_w2r_null",
                "waves2_radial_w2r_distance",
                "waves22",
                "waves22_scalex",
                "waves22_scaley",
                "waves22_freqx",
                "waves22_freqy",
                "waves22_modex",
                "waves22_modey",
                "waves22_powerx",
                "waves22_powery",
                "waves3",
                "waves3_scalex",
                "waves3_scaley",
                "waves3_freqx",
                "waves3_freqy",
                "waves3_sx_freq",
                "waves3_sy_freq",
                "waves2",
                "square",
                "mobius",
                "flatten",
                "w",
                "w_angle",
                "w_hypergon",
                "w_hypergon_n",
                "w_hypergon_r",
                "w_star",
                "w_star_n",
                "w_star_slope",
                "w_lituus",
                "w_lituus_a",
                "w_super",
                "w_super_m",
                "w_super_n1",
                "w_super_n2",
                "w_super_n3",
                "pre_spherical",
                "hole2",
                "hole2_a",
                "hole2_b",
                "hole2_c",
                "hole2_d",
                "hole2_inside",
                "hole2_shape",
                "plusrecip",
                "plusrecip_ar",
                "plusrecip_ai",
                "prepost_circlize",
                "prepost_circlize_n",
                "prepost_circlize_rotation",
                "prepost_circlize_reverse",
                "modulus",
                "modulus_x",
                "modulus_y",
                "prepost_mobius",
                "prepost_mobius_re_a",
                "prepost_mobius_im_a",
                "prepost_mobius_re_b",
                "prepost_mobius_im_b",
                "prepost_mobius_re_c",
                "prepost_mobius_im_c",
                "prepost_mobius_re_d",
                "prepost_mobius_im_d",
                "inversion",
                "inversion_scale",
                "inversion_rotation",
                "inversion_shape",
                "inversion_imode",
                "inversion_hide_uninverted",
                "inversion_a",
                "inversion_b",
                "inversion_c",
                "inversion_d",
                "inversion_e",
                "inversion_f",
                "inversion_ring_mode",
                "inversion_ring_scale",
                "inversion_pnorm_point",
                "inversion_pnorm_shape",
                "inversion_pnorm_pmod",
                "inversion_pnorm_smod",
                "inversion_draw_shape",
                "inversion_shape_thickness",
                "inversion_passthrough",
                "inversion_guides_enabled",
                "inversion_color_measure",
                "inversion_color_gradient",
                "inversion_color_low_threshold",
                "inversion_color_high_threshold",
                "post_smartcrop",
                "post_smartcrop_power",
                "post_smartcrop_radius",
                "post_smartcrop_roundstr",
                "post_smartcrop_roundwidth",
                "post_smartcrop_distortion",
                "post_smartcrop_edge",
                "post_smartcrop_scatter",
                "post_smartcrop_offset",
                "post_smartcrop_cropmode",
                "post_smartcrop_static",
                "post_scrop_power",
                "post_scrop_radius",
                "post_scrop_roundstr",
                "post_scrop_roundwidth",
                "post_scrop_distortion",
                "post_scrop_edge",
                "post_scrop_scatter",
                "post_scrop_offset",
                "post_scrop_cropmode",
                "post_scrop_static",
                "post_point_crop",
                "post_point_crop_x_offset",
                "post_point_crop_y_offset",
                "post_point_crop_z_offset",
                "post_point_crop_point_hide_enable",
                "post_point_crop_point_crop_enable",
                "post_point_crop_x_width",
                "post_point_crop_y_width",
                "post_point_crop_z_width",
                "post_circlecrop",
                "post_circlecrop_radius",
                "post_circlecrop_x",
                "post_circlecrop_y",
                "post_circlecrop_scatter_area",
                "post_circlecrop_zero",
                "post_mirror_wf",
                "post_mirror_wf_xaxis",
                "post_mirror_wf_yaxis",
                "post_mirror_wf_zaxis",
                "post_mirror_wf_xshift",
                "post_mirror_wf_yshift",
                "post_mirror_wf_zshift",
                "post_mirror_wf_xscale",
                "post_mirror_wf_yscale",
                "post_mirror_wf_xcolorshift",
                "post_mirror_wf_ycolorshift",
                "post_mirror_wf_zcolorshift",
                "post_spherical",
                "waves2_scalex",
                "waves2_scaley",
                "waves2_freqx",
                "waves2_freqy",
                "mobius_re_a",
                "mobius_im_a",
                "mobius_re_b",
                "mobius_im_b",
                "mobius_re_c",
                "mobius_im_c",
                "mobius_re_d",
                "mobius_im_d",
                "post_crop",
                "post_crop_left",
                "post_crop_right",
                "post_crop_top",
                "post_crop_bottom",
                "post_crop_scatter_area",
                "post_crop_zero",
                "julia3D",
                "julia3D_power",
                "julian",
                "julian_power",
                "julian_dist",
                "foci",
                "csin",
                "csin_stretch",
                "eclipse",
                "eclipse_shift",
                "elliptic",
                "elliptic_mode",
            ],
            |key, value, c| {
                if AFFINE3D_PARAMS.iter().any(|&(name, _)| key == name) {
                    if c.attribute("affine3D").is_none() {
                        return Err("affine3D parameters require an affine3D variation".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "pre_zscale" | "pre_zscale_fx_priority") {
                    if !shadow_free_solid || is_final {
                        return Err("pre_zscale requires a supported solid xform".into());
                    }
                    if !matches!(c.attribute("wfield_type"), None | Some("NONE")) {
                        return Err("pre_zscale does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "inflateZ_1" | "inflateZ_1_fx_priority") {
                    if !shadow_free_solid || is_final {
                        return Err("inflateZ_1 requires a supported solid xform".into());
                    }
                    if c.attribute("inflateZ_1_fx_priority") != Some("1") {
                        return Err("inflateZ_1 requires explicit post priority 1".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("inflateZ_1 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "post_point_symmetry_wf"
                        | "post_point_symmetry_wf_fx_priority"
                        | "post_point_symmetry_wf_centre_x"
                        | "post_point_symmetry_wf_centre_y"
                        | "post_point_symmetry_wf_order"
                        | "post_point_symmetry_wf_colorshift"
                ) {
                    if c.attribute("post_point_symmetry_wf").is_none() {
                        return Err(
                            "post_point_symmetry_wf parameters require a post_point_symmetry_wf variation"
                                .into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err(
                            "post_point_symmetry_wf requires a supported solid xform".into()
                        );
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "post_point_symmetry_wf requires canonical double-quoted attributes"
                                .into(),
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err(
                            "post_point_symmetry_wf does not support weighting fields".into()
                        );
                    }
                    return Ok(true);
                }
                if matches!(key, "extrude" | "extrude_fx_priority" | "extrude_root_face") {
                    if c.attribute("extrude").is_none() {
                        return Err("extrude parameters require an extrude variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("extrude requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("extrude requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("extrude does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "flower_db"
                        | "flower_db_fx_priority"
                        | "flower_db_petals"
                        | "flower_db_petal_split"
                        | "flower_db_petal_spread"
                        | "flower_db_stem_thickness"
                        | "flower_db_stem_length"
                        | "flower_db_petal_fold_strength"
                        | "flower_db_petal_fold_radius"
                ) {
                    if c.attribute("flower_db").is_none() {
                        return Err("flower_db parameters require a flower_db variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("flower_db requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("flower_db requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("flower_db does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "glynnSim2"
                        | "glynnSim2_fx_priority"
                        | "glynnSim2_radius"
                        | "glynnSim2_thickness"
                        | "glynnSim2_contrast"
                        | "glynnSim2_pow"
                        | "glynnSim2_phi1"
                        | "glynnSim2_phi2"
                ) {
                    if c.attribute("glynnSim2").is_none() {
                        return Err("glynnSim2 parameters require a glynnSim2 variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("glynnSim2 requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("glynnSim2 requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("glynnSim2 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "lazyjess"
                        | "lazyjess_fx_priority"
                        | "lazyjess_n"
                        | "lazyjess_spin"
                        | "lazyjess_space"
                        | "lazyjess_corner"
                ) {
                    if c.attribute("lazyjess").is_none() {
                        return Err("lazyjess parameters require a lazyjess variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("lazyjess requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("lazyjess requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("lazyjess does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "fract_julia_wf"
                        | "fract_julia_wf_fx_priority"
                        | "fract_julia_wf_power"
                        | "fract_julia_wf_xseed"
                        | "fract_julia_wf_yseed"
                        | "fract_julia_wf_max_iter"
                        | "fract_julia_wf_xmin"
                        | "fract_julia_wf_xmax"
                        | "fract_julia_wf_ymin"
                        | "fract_julia_wf_ymax"
                        | "fract_julia_wf_buddhabrot_mode"
                        | "fract_julia_wf_buddhabrot_min_iter"
                        | "fract_julia_wf_direct_color"
                        | "fract_julia_wf_scalez"
                        | "fract_julia_wf_clip_iter_min"
                        | "fract_julia_wf_clip_iter_max"
                        | "fract_julia_wf_max_clip_iter"
                        | "fract_julia_wf_scale"
                        | "fract_julia_wf_offsetx"
                        | "fract_julia_wf_offsety"
                        | "fract_julia_wf_offsetz"
                        | "fract_julia_wf_z_fill"
                        | "fract_julia_wf_z_logscale"
                        | "fract_julia_wf_color_only"
                ) {
                    if c.attribute("fract_julia_wf").is_none() {
                        return Err(
                            "fract_julia_wf parameters require a fract_julia_wf variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("fract_julia_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "fract_julia_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("fract_julia_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "fract_dragon_wf"
                        | "fract_dragon_wf_fx_priority"
                        | "fract_dragon_wf_xseed"
                        | "fract_dragon_wf_yseed"
                        | "fract_dragon_wf_max_iter"
                        | "fract_dragon_wf_xmin"
                        | "fract_dragon_wf_xmax"
                        | "fract_dragon_wf_ymin"
                        | "fract_dragon_wf_ymax"
                        | "fract_dragon_wf_buddhabrot_mode"
                        | "fract_dragon_wf_buddhabrot_min_iter"
                        | "fract_dragon_wf_direct_color"
                        | "fract_dragon_wf_scalez"
                        | "fract_dragon_wf_clip_iter_min"
                        | "fract_dragon_wf_clip_iter_max"
                        | "fract_dragon_wf_max_clip_iter"
                        | "fract_dragon_wf_scale"
                        | "fract_dragon_wf_offsetx"
                        | "fract_dragon_wf_offsety"
                        | "fract_dragon_wf_offsetz"
                        | "fract_dragon_wf_z_fill"
                        | "fract_dragon_wf_z_logscale"
                        | "fract_dragon_wf_color_only"
                ) {
                    if c.attribute("fract_dragon_wf").is_none() {
                        return Err(
                            "fract_dragon_wf parameters require a fract_dragon_wf variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("fract_dragon_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "fract_dragon_wf requires canonical double-quoted attributes".into(),
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("fract_dragon_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "fract_pearls_wf"
                        | "fract_pearls_wf_fx_priority"
                        | "fract_pearls_wf_xseed"
                        | "fract_pearls_wf_yseed"
                        | "fract_pearls_wf_max_iter"
                        | "fract_pearls_wf_xmin"
                        | "fract_pearls_wf_xmax"
                        | "fract_pearls_wf_ymin"
                        | "fract_pearls_wf_ymax"
                        | "fract_pearls_wf_buddhabrot_mode"
                        | "fract_pearls_wf_buddhabrot_min_iter"
                        | "fract_pearls_wf_direct_color"
                        | "fract_pearls_wf_scalez"
                        | "fract_pearls_wf_clip_iter_min"
                        | "fract_pearls_wf_clip_iter_max"
                        | "fract_pearls_wf_max_clip_iter"
                        | "fract_pearls_wf_scale"
                        | "fract_pearls_wf_offsetx"
                        | "fract_pearls_wf_offsety"
                        | "fract_pearls_wf_offsetz"
                        | "fract_pearls_wf_z_fill"
                        | "fract_pearls_wf_z_logscale"
                        | "fract_pearls_wf_color_only"
                ) {
                    if c.attribute("fract_pearls_wf").is_none() {
                        return Err(
                            "fract_pearls_wf parameters require a fract_pearls_wf variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("fract_pearls_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "fract_pearls_wf requires canonical double-quoted attributes".into(),
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("fract_pearls_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "hypertile3D2"
                        | "hypertile3D2_fx_priority"
                        | "hypertile3D2_p"
                        | "hypertile3D2_q"
                ) {
                    if c.attribute("hypertile3D2").is_none() {
                        return Err(
                            "hypertile3D2 parameters require a hypertile3D2 variation".into()
                        );
                    }
                    if !shadow_free_solid {
                        return Err("hypertile3D2 requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "hypertile3D2 requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("hypertile3D2 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "poincare3D"
                        | "poincare3D_fx_priority"
                        | "poincare3D_r"
                        | "poincare3D_a"
                        | "poincare3D_b"
                ) {
                    if c.attribute("poincare3D").is_none() {
                        return Err("poincare3D parameters require a poincare3D variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("poincare3D requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("poincare3D requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("poincare3D does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "ovoid3d" | "ovoid3d_fx_priority" | "ovoid3d_x" | "ovoid3d_y" | "ovoid3d_z"
                ) {
                    if c.attribute("ovoid3d").is_none() {
                        return Err("ovoid3d parameters require an ovoid3d variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("ovoid3d requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("ovoid3d requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("ovoid3d does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "taurus"
                        | "taurus_fx_priority"
                        | "taurus_r"
                        | "taurus_n"
                        | "taurus_inv"
                        | "taurus_sor"
                ) {
                    if c.attribute("taurus").is_none() {
                        return Err("taurus parameters require a taurus variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("taurus requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("taurus requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("taurus does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "bubbleT3D"
                        | "bubbleT3D_fx_priority"
                        | "bubbleT3D_number_of_stripes"
                        | "bubbleT3D_ratio_of_stripes"
                        | "bubbleT3D_angle_of_hole"
                        | "bubbleT3D_exponent_z"
                        | "bubbleT3D_symmetry_z"
                        | "bubbleT3D_modus_blur"
                ) {
                    if c.attribute("bubbleT3D").is_none() {
                        return Err("bubbleT3D parameters require a bubbleT3D variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("bubbleT3D requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("bubbleT3D requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("bubbleT3D does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "brownian_js"
                        | "brownian_js_fx_priority"
                        | "brownian_js_level"
                        | "brownian_js_variation"
                        | "brownian_js_seed"
                        | "brownian_js_line_thickness"
                        | "brownian_js_show_lines"
                        | "brownian_js_show_points"
                        | "brownian_js_point_thickness"
                ) {
                    if c.attribute("brownian_js").is_none() {
                        return Err("brownian_js parameters require a brownian_js variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("brownian_js requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "brownian_js requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("brownian_js does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "obj_mesh_wf"
                        | "obj_mesh_wf_fx_priority"
                        | "obj_mesh_wf_scale_x"
                        | "obj_mesh_wf_scale_y"
                        | "obj_mesh_wf_scale_z"
                        | "obj_mesh_wf_offset_x"
                        | "obj_mesh_wf_offset_y"
                        | "obj_mesh_wf_offset_z"
                        | "obj_mesh_wf_subdiv_level"
                        | "obj_mesh_wf_subdiv_smooth_passes"
                        | "obj_mesh_wf_subdiv_smooth_lambda"
                        | "obj_mesh_wf_subdiv_smooth_mu"
                        | "obj_mesh_wf_blend_colormap"
                        | "obj_mesh_wf_displ_amount"
                        | "obj_mesh_wf_blend_displ_map"
                        | "obj_mesh_wf_receive_only_shadows"
                        | "obj_mesh_wf_obj_filename"
                        | "obj_mesh_wf_colormap_filename"
                        | "obj_mesh_wf_displ_map_filename"
                ) {
                    if c.attribute("obj_mesh_wf").is_none() {
                        return Err(
                            "obj_mesh_wf parameters require an obj_mesh_wf variation".into()
                        );
                    }
                    if !shadow_free_solid {
                        return Err("obj_mesh_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "obj_mesh_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("obj_mesh_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "obj_mesh_primitive_wf"
                        | "obj_mesh_primitive_wf_fx_priority"
                        | "obj_mesh_primitive_wf_primitive"
                        | "obj_mesh_primitive_wf_scale_x"
                        | "obj_mesh_primitive_wf_scale_y"
                        | "obj_mesh_primitive_wf_scale_z"
                        | "obj_mesh_primitive_wf_offset_x"
                        | "obj_mesh_primitive_wf_offset_y"
                        | "obj_mesh_primitive_wf_offset_z"
                        | "obj_mesh_primitive_wf_subdiv_level"
                        | "obj_mesh_primitive_wf_subdiv_smooth_passes"
                        | "obj_mesh_primitive_wf_subdiv_smooth_lambda"
                        | "obj_mesh_primitive_wf_subdiv_smooth_mu"
                        | "obj_mesh_primitive_wf_blend_colormap"
                        | "obj_mesh_primitive_wf_displ_amount"
                        | "obj_mesh_primitive_wf_blend_displ_map"
                        | "obj_mesh_primitive_wf_receive_only_shadows"
                        | "obj_mesh_primitive_wf_colormap_filename"
                        | "obj_mesh_primitive_wf_displ_map_filename"
                        | "obj_mesh_primitive_wf_primitive_reference"
                ) {
                    if c.attribute("obj_mesh_primitive_wf").is_none() {
                        return Err(
                            "obj_mesh_primitive_wf parameters require an obj_mesh_primitive_wf variation"
                                .into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("obj_mesh_primitive_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "obj_mesh_primitive_wf requires canonical double-quoted attributes"
                                .into(),
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err(
                            "obj_mesh_primitive_wf does not support weighting fields".into()
                        );
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "parplot2d_wf"
                        | "parplot2d_wf_fx_priority"
                        | "parplot2d_wf_preset_id"
                        | "parplot2d_wf_use_preset"
                        | "parplot2d_wf_umin"
                        | "parplot2d_wf_umax"
                        | "parplot2d_wf_vmin"
                        | "parplot2d_wf_vmax"
                        | "parplot2d_wf_direct_color"
                        | "parplot2d_wf_color_mode"
                        | "parplot2d_wf_blend_colormap"
                        | "parplot2d_wf_displ_amount"
                        | "parplot2d_wf_blend_displ_map"
                        | "parplot2d_wf_solid"
                        | "parplot2d_wf_param_a"
                        | "parplot2d_wf_param_b"
                        | "parplot2d_wf_param_c"
                        | "parplot2d_wf_param_d"
                        | "parplot2d_wf_param_e"
                        | "parplot2d_wf_param_f"
                        | "parplot2d_wf_xformula"
                        | "parplot2d_wf_yformula"
                        | "parplot2d_wf_zformula"
                        | "parplot2d_wf_colormap_filename"
                        | "parplot2d_wf_displ_map_filename"
                        | "parplot2d_wf_preset_id_reference"
                ) {
                    if c.attribute("parplot2d_wf").is_none() {
                        return Err(
                            "parplot2d_wf parameters require a parplot2d_wf variation".into()
                        );
                    }
                    if !shadow_free_solid {
                        return Err("parplot2d_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "parplot2d_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("parplot2d_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "polarplot3d_wf"
                        | "polarplot3d_wf_fx_priority"
                        | "polarplot3d_wf_preset_id"
                        | "polarplot3d_wf_tmin"
                        | "polarplot3d_wf_tmax"
                        | "polarplot3d_wf_umin"
                        | "polarplot3d_wf_umax"
                        | "polarplot3d_wf_rmin"
                        | "polarplot3d_wf_rmax"
                        | "polarplot3d_wf_cylindrical"
                        | "polarplot3d_wf_direct_color"
                        | "polarplot3d_wf_color_mode"
                        | "polarplot3d_wf_blend_colormap"
                        | "polarplot3d_wf_displ_amount"
                        | "polarplot3d_wf_blend_displ_map"
                        | "polarplot3d_wf_param_a"
                        | "polarplot3d_wf_param_b"
                        | "polarplot3d_wf_param_c"
                        | "polarplot3d_wf_param_d"
                        | "polarplot3d_wf_param_e"
                        | "polarplot3d_wf_param_f"
                        | "polarplot3d_wf_formula"
                        | "polarplot3d_wf_colormap_filename"
                        | "polarplot3d_wf_displ_map_filename"
                ) {
                    if c.attribute("polarplot3d_wf").is_none() {
                        return Err(
                            "polarplot3d_wf parameters require a polarplot3d_wf variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("polarplot3d_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "polarplot3d_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("polarplot3d_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "yplot3d_wf"
                        | "yplot3d_wf_fx_priority"
                        | "yplot3d_wf_preset_id"
                        | "yplot3d_wf_xmin"
                        | "yplot3d_wf_xmax"
                        | "yplot3d_wf_ymin"
                        | "yplot3d_wf_ymax"
                        | "yplot3d_wf_zmin"
                        | "yplot3d_wf_zmax"
                        | "yplot3d_wf_direct_color"
                        | "yplot3d_wf_color_mode"
                        | "yplot3d_wf_blend_colormap"
                        | "yplot3d_wf_displ_amount"
                        | "yplot3d_wf_blend_displ_map"
                        | "yplot3d_wf_param_a"
                        | "yplot3d_wf_param_b"
                        | "yplot3d_wf_param_c"
                        | "yplot3d_wf_param_d"
                        | "yplot3d_wf_param_e"
                        | "yplot3d_wf_param_f"
                        | "yplot3d_wf_formula"
                        | "yplot3d_wf_colormap_filename"
                        | "yplot3d_wf_displ_map_filename"
                        | "yplot3d_wf_preset_id_reference"
                ) {
                    if c.attribute("yplot3d_wf").is_none() {
                        return Err("yplot3d_wf parameters require a yplot3d_wf variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("yplot3d_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("yplot3d_wf requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("yplot3d_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "waves2b"
                        | "waves2b_fx_priority"
                        | "waves2b_freqx"
                        | "waves2b_freqy"
                        | "waves2b_pwx"
                        | "waves2b_pwy"
                        | "waves2b_scalex"
                        | "waves2b_scaleinfx"
                        | "waves2b_scaley"
                        | "waves2b_scaleinfy"
                        | "waves2b_unity"
                        | "waves2b_jacok"
                        | "waves2b_description"
                ) {
                    if c.attribute("waves2b").is_none() {
                        return Err("waves2b parameters require a waves2b variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("waves2b requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("waves2b requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("waves2b does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                for (var_name, allowed_keys) in [
                    ("ztranslate", &["ztranslate", "ztranslate_fx_priority"][..]),
                    ("pre_blur3D", &["pre_blur3D", "pre_blur3D_fx_priority"][..]),
                    (
                        "waves2_3D",
                        &[
                            "waves2_3D",
                            "waves2_3D_fx_priority",
                            "waves2_3D_freq",
                            "waves2_3D_scale",
                        ][..],
                    ),
                    (
                        "spherical3D_wf",
                        &[
                            "spherical3D_wf",
                            "spherical3D_wf_fx_priority",
                            "spherical3D_wf_invert",
                            "spherical3D_wf_exponent",
                        ][..],
                    ),
                    (
                        "waves3_wf",
                        &[
                            "waves3_wf",
                            "waves3_wf_fx_priority",
                            "waves3_wf_scalex",
                            "waves3_wf_scaley",
                            "waves3_wf_freqx",
                            "waves3_wf_freqy",
                            "waves3_wf_use_cos_x",
                            "waves3_wf_use_cos_y",
                            "waves3_wf_dampx",
                            "waves3_wf_dampy",
                        ][..],
                    ),
                    (
                        "post_curl3D",
                        &[
                            "post_curl3D",
                            "post_curl3D_fx_priority",
                            "post_curl3D_cx",
                            "post_curl3D_cy",
                            "post_curl3D_cz",
                        ][..],
                    ),
                ] {
                    if allowed_keys.contains(&key) {
                        if c.attribute(var_name).is_none() {
                            return Err(format!(
                                "{var_name} parameters require a {var_name} variation"
                            ));
                        }
                        if !shadow_free_solid {
                            return Err(format!("{var_name} requires a supported solid xform"));
                        }
                        if !is_canonical_solid() {
                            return Err(format!(
                                "{var_name} requires canonical double-quoted attributes"
                            ));
                        }
                        if c.attribute("wfield_type").is_some() {
                            return Err(format!("{var_name} does not support weighting fields"));
                        }
                        return Ok(true);
                    }
                }
                if matches!(
                    key,
                    "subflame_wf"
                        | "subflame_wf_fx_priority"
                        | "subflame_wf_scale"
                        | "subflame_wf_angle"
                        | "subflame_wf_offset_x"
                        | "subflame_wf_offset_y"
                        | "subflame_wf_offset_z"
                        | "subflame_wf_colorscale_z"
                        | "subflame_wf_color_mode"
                        | "subflame_wf_flame_is_sequence"
                        | "subflame_wf_flame_sequence_start"
                        | "subflame_wf_flame_sequence_end"
                        | "subflame_wf_flame_sequence_repeat"
                        | "subflame_wf_flame_sequence_digits"
                        | "subflame_wf_flame"
                        | "subflame_wf_flame_filename"
                ) {
                    if c.attribute("subflame_wf").is_none() {
                        return Err("subflame_wf parameters require a subflame_wf variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("subflame_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "subflame_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("subflame_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "linear" | "linear_fx_priority") {
                    if c.attribute("linear").is_none() {
                        return Err("linear parameters require a linear variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("linear requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("linear requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("linear does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "crackle"
                        | "crackle_fx_priority"
                        | "crackle_cellsize"
                        | "crackle_power"
                        | "crackle_distort"
                        | "crackle_scale"
                        | "crackle_z"
                ) {
                    if c.attribute("crackle").is_none() {
                        return Err("crackle parameters require a crackle variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("crackle requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("crackle requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("crackle does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "bwrands"
                        | "bwrands_fx_priority"
                        | "bwrands_cellsize"
                        | "bwrands_space"
                        | "bwrands_gain"
                        | "bwrands_inner_twist"
                        | "bwrands_outer_twist"
                        | "bwrands_seed"
                        | "bwrands_rrot"
                        | "bwrands_rmin"
                        | "bwrands_loonie_chance"
                        | "bwrands_petals_chance"
                        | "bwrands_minpetals"
                        | "bwrands_maxpetals"
                ) {
                    if c.attribute("bwrands").is_none() {
                        return Err("bwrands parameters require a bwrands variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("bwrands requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("bwrands requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("bwrands does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "juliascope"
                        | "juliascope_fx_priority"
                        | "juliascope_power"
                        | "juliascope_dist"
                ) {
                    if c.attribute("juliascope").is_none() {
                        return Err("juliascope parameters require a juliascope variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("juliascope requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("juliascope requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("juliascope does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "voron"
                        | "voron_fx_priority"
                        | "voron_k"
                        | "voron_step"
                        | "voron_num"
                        | "voron_xseed"
                        | "voron_yseed"
                ) {
                    if c.attribute("voron").is_none() {
                        return Err("voron parameters require a voron variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("voron requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("voron requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("voron does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "dc_cube"
                        | "dc_cube_fx_priority"
                        | "dc_cube_c1"
                        | "dc_cube_c2"
                        | "dc_cube_c3"
                        | "dc_cube_c4"
                        | "dc_cube_c5"
                        | "dc_cube_c6"
                        | "dc_cube_x"
                        | "dc_cube_y"
                        | "dc_cube_z"
                ) {
                    if c.attribute("dc_cube").is_none() {
                        return Err("dc_cube parameters require a dc_cube variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("dc_cube requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("dc_cube requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("dc_cube does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "split" | "split_fx_priority" | "split_xsize" | "split_ysize"
                ) {
                    if c.attribute("split").is_none() {
                        return Err("split parameters require a split variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("split requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("split requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("split does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "hypertile3D1"
                        | "hypertile3D1_fx_priority"
                        | "hypertile3D1_p"
                        | "hypertile3D1_q"
                ) {
                    if c.attribute("hypertile3D1").is_none() {
                        return Err(
                            "hypertile3D1 parameters require a hypertile3D1 variation".into()
                        );
                    }
                    if !shadow_free_solid {
                        return Err("hypertile3D1 requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "hypertile3D1 requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("hypertile3D1 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "bubble2" | "bubble2_fx_priority" | "bubble2_x" | "bubble2_y" | "bubble2_z"
                ) {
                    if c.attribute("bubble2").is_none() {
                        return Err("bubble2 parameters require a bubble2 variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("bubble2 requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("bubble2 requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("bubble2 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "pre_wave3D_wf"
                        | "pre_wave3D_wf_fx_priority"
                        | "pre_wave3D_wf_axis"
                        | "pre_wave3D_wf_wavelen"
                        | "pre_wave3D_wf_phase"
                        | "pre_wave3D_wf_damping"
                        | "pre_wave3D_wf_centre_x"
                        | "pre_wave3D_wf_centre_y"
                        | "pre_wave3D_wf_centre_z"
                ) {
                    if c.attribute("pre_wave3D_wf").is_none() {
                        return Err(
                            "pre_wave3D_wf parameters require a pre_wave3D_wf variation".into()
                        );
                    }
                    if !shadow_free_solid {
                        return Err("pre_wave3D_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "pre_wave3D_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("pre_wave3D_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "curl_sp"
                        | "curl_sp_fx_priority"
                        | "curl_sp_pow"
                        | "curl_sp_c1"
                        | "curl_sp_c2"
                        | "curl_sp_sx"
                        | "curl_sp_sy"
                        | "curl_sp_dc"
                ) {
                    if c.attribute("curl_sp").is_none() {
                        return Err("curl_sp parameters require a curl_sp variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("curl_sp requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("curl_sp requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("curl_sp does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "post_zscale_wf" | "post_zscale_wf_fx_priority" | "post_zscale_wf_ztranslate"
                ) {
                    if c.attribute("post_zscale_wf").is_none() {
                        return Err(
                            "post_zscale_wf parameters require a post_zscale_wf variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("post_zscale_wf requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "post_zscale_wf requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("post_zscale_wf does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "dc_carpet3D"
                        | "dc_carpet3D_fx_priority"
                        | "dc_carpet3D_origin"
                        | "dc_carpet3D_color_a"
                        | "dc_carpet3D_color_b"
                        | "dc_carpet3D_color_c"
                        | "dc_carpet3D_color_d"
                        | "dc_carpet3D_color_e"
                        | "dc_carpet3D_color_f"
                        | "dc_carpet3D_stretch_x"
                        | "dc_carpet3D_stretch_y"
                        | "dc_carpet3D_scale_x"
                        | "dc_carpet3D_scale_y"
                        | "dc_carpet3D_scale_z"
                        | "dc_carpet3D_offset_z"
                        | "dc_carpet3D_reset_z"
                        | "dc_carpet3D_sides"
                ) {
                    if c.attribute("dc_carpet3D").is_none() {
                        return Err("dc_carpet3D parameters require a dc_carpet3D variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("dc_carpet3D requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "dc_carpet3D requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("dc_carpet3D does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "mobiq"
                        | "mobiq_fx_priority"
                        | "mobiq_qat"
                        | "mobiq_qax"
                        | "mobiq_qay"
                        | "mobiq_qaz"
                        | "mobiq_qbt"
                        | "mobiq_qbx"
                        | "mobiq_qby"
                        | "mobiq_qbz"
                        | "mobiq_qct"
                        | "mobiq_qcx"
                        | "mobiq_qcy"
                        | "mobiq_qcz"
                        | "mobiq_qdt"
                        | "mobiq_qdx"
                        | "mobiq_qdy"
                        | "mobiq_qdz"
                ) {
                    if c.attribute("mobiq").is_none() {
                        return Err("mobiq parameters require a mobiq variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("mobiq requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("mobiq requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("mobiq does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "mobius3D_with_inverse"
                        | "mobius3D_with_inverse_fx_priority"
                        | "mobius3D_with_inverse_a_re"
                        | "mobius3D_with_inverse_a_im"
                        | "mobius3D_with_inverse_aj"
                        | "mobius3D_with_inverse_ak"
                        | "mobius3D_with_inverse_b_re"
                        | "mobius3D_with_inverse_b_im"
                        | "mobius3D_with_inverse_bj"
                        | "mobius3D_with_inverse_bk"
                        | "mobius3D_with_inverse_c_re"
                        | "mobius3D_with_inverse_c_im"
                        | "mobius3D_with_inverse_cj"
                        | "mobius3D_with_inverse_ck"
                        | "mobius3D_with_inverse_d_re"
                        | "mobius3D_with_inverse_d_im"
                        | "mobius3D_with_inverse_dj"
                        | "mobius3D_with_inverse_dk"
                        | "mobius3D_with_inverse_normalize"
                ) {
                    if c.attribute("mobius3D_with_inverse").is_none() {
                        return Err(
                            "mobius3D_with_inverse parameters require a mobius3D_with_inverse variation"
                                .into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("mobius3D_with_inverse requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err(
                            "mobius3D_with_inverse requires canonical double-quoted attributes"
                                .into(),
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err(
                            "mobius3D_with_inverse does not support weighting fields".into()
                        );
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "mobiusN"
                        | "mobiusN_fx_priority"
                        | "mobiusN_re_a"
                        | "mobiusN_re_b"
                        | "mobiusN_re_c"
                        | "mobiusN_re_d"
                        | "mobiusN_im_a"
                        | "mobiusN_im_b"
                        | "mobiusN_im_c"
                        | "mobiusN_im_d"
                        | "mobiusN_power"
                        | "mobiusN_dist"
                ) {
                    if c.attribute("mobiusN").is_none() {
                        return Err("mobiusN parameters require a mobiusN variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("mobiusN requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("mobiusN requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("mobiusN does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "square3D" | "square3D_fx_priority") {
                    if c.attribute("square3D").is_none() {
                        return Err("square3D parameters require a square3D variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("square3D requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("square3D requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("square3D does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "truchet_ae"
                        | "truchet_ae_fx_priority"
                        | "truchet_ae_seed"
                        | "truchet_ae_step"
                        | "truchet_ae_width"
                        | "truchet_ae_angle"
                        | "truchet_ae_layout"
                        | "truchet_ae_style"
                        | "truchet_ae_K01A"
                        | "truchet_ae_K02A"
                        | "truchet_ae_K01B"
                        | "truchet_ae_K02B"
                        | "truchet_ae_K11A"
                        | "truchet_ae_K12A"
                        | "truchet_ae_K11B"
                        | "truchet_ae_K12B"
                        | "truchet_ae_K21A"
                        | "truchet_ae_K22A"
                        | "truchet_ae_K21B"
                        | "truchet_ae_K22B"
                        | "truchet_ae_K31A"
                        | "truchet_ae_K32A"
                        | "truchet_ae_K31B"
                        | "truchet_ae_K32B"
                ) {
                    if c.attribute("truchet_ae").is_none() {
                        return Err("truchet_ae parameters require a truchet_ae variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("truchet_ae requires a supported solid xform".into());
                    }
                    if !is_canonical_solid() {
                        return Err("truchet_ae requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("truchet_ae does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "eCollide" | "eCollide_fx_priority" | "eCollide_num" | "eCollide_a"
                ) {
                    if c.attribute("eCollide").is_none() {
                        return Err("eCollide parameters require an eCollide variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("eCollide requires a supported solid xform".into());
                    }
                    if !canonical_attr_tokens(
                        c.elem,
                        &[
                            "eCollide",
                            "eCollide_fx_priority",
                            "eCollide_num",
                            "eCollide_a",
                        ],
                    ) {
                        return Err("eCollide requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("eCollide does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "wedge"
                        | "wedge_fx_priority"
                        | "wedge_angle"
                        | "wedge_hole"
                        | "wedge_count"
                        | "wedge_swirl"
                ) {
                    if c.attribute("wedge").is_none() {
                        return Err("wedge parameters require a wedge variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("wedge requires a supported solid xform".into());
                    }
                    if !canonical_attr_tokens(
                        c.elem,
                        &[
                            "wedge",
                            "wedge_fx_priority",
                            "wedge_angle",
                            "wedge_hole",
                            "wedge_count",
                            "wedge_swirl",
                        ],
                    ) {
                        return Err("wedge requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("wedge does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "epispiral"
                        | "epispiral_fx_priority"
                        | "epispiral_n"
                        | "epispiral_thickness"
                        | "epispiral_holes"
                ) {
                    if c.attribute("epispiral").is_none() {
                        return Err("epispiral parameters require an epispiral variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("epispiral requires a supported solid xform".into());
                    }
                    if !canonical_attr_tokens(
                        c.elem,
                        &[
                            "epispiral",
                            "epispiral_fx_priority",
                            "epispiral_n",
                            "epispiral_thickness",
                            "epispiral_holes",
                        ],
                    ) {
                        return Err("epispiral requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("epispiral does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "zcone" | "zcone_fx_priority") {
                    if c.attribute("zcone").is_none() {
                        return Err("zcone parameters require a zcone variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("zcone requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("zcone requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("zcone does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "zscale" | "zscale_fx_priority") {
                    if c.attribute("zscale").is_none() {
                        return Err("zscale parameters require a zscale variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("zscale requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("zscale requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("zscale does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "pre_ztranslate" | "pre_ztranslate_fx_priority") {
                    if c.attribute("pre_ztranslate").is_none() {
                        return Err(
                            "pre_ztranslate parameters require a pre_ztranslate variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("pre_ztranslate requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err(
                            "pre_ztranslate requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("pre_ztranslate does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "bTransform"
                        | "bTransform_fx_priority"
                        | "bTransform_rotate"
                        | "bTransform_power"
                        | "bTransform_move"
                        | "bTransform_split"
                ) {
                    if c.attribute("bTransform").is_none() {
                        return Err("bTransform parameters require a bTransform variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("bTransform requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("bTransform requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("bTransform does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "loonie" | "loonie_fx_priority") {
                    if c.attribute("loonie").is_none() {
                        return Err("loonie parameters require a loonie variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("loonie requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("loonie requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("loonie does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "eyefish" | "eyefish_fx_priority") {
                    if c.attribute("eyefish").is_none() {
                        return Err("eyefish parameters require an eyefish variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("eyefish requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("eyefish requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("eyefish does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "rays" | "rays_fx_priority") {
                    if c.attribute("rays").is_none() {
                        return Err("rays parameters require a rays variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("rays requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("rays requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("rays does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "bSwirl" | "bSwirl_fx_priority" | "bSwirl_in" | "bSwirl_out"
                ) {
                    if c.attribute("bSwirl").is_none() {
                        return Err("bSwirl parameters require a bSwirl variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("bSwirl requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("bSwirl requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("bSwirl does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "sphericalN"
                        | "sphericalN_fx_priority"
                        | "sphericalN_power"
                        | "sphericalN_dist"
                ) {
                    if c.attribute("sphericalN").is_none() {
                        return Err("sphericalN parameters require a sphericalN variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("sphericalN requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("sphericalN requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("sphericalN does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "SphericalN_Power" | "SphericalN_Dist") {
                    if c.inst.is_some()
                        || !c
                            .elem
                            .attributes()
                            .any(|a| strip_index(a.name()).0 == "sphericalN")
                    {
                        return Err("sphericalN parameters require a sphericalN variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("sphericalN requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("sphericalN requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("sphericalN does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "whorl" | "whorl_fx_priority" | "whorl_inside" | "whorl_outside"
                ) {
                    if c.attribute("whorl").is_none() {
                        return Err("whorl parameters require a whorl variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("whorl requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("whorl requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("whorl does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "shredlin"
                        | "shredlin_fx_priority"
                        | "shredlin_xdistance"
                        | "shredlin_xwidth"
                        | "shredlin_ydistance"
                        | "shredlin_ywidth"
                ) {
                    if c.attribute("shredlin").is_none() {
                        return Err("shredlin parameters require a shredlin variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("shredlin requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("shredlin requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("shredlin does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "eMotion" | "eMotion_fx_priority" | "eMotion_move" | "eMotion_rotate"
                ) {
                    if c.attribute("eMotion").is_none() {
                        return Err("eMotion parameters require an eMotion variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("eMotion requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("eMotion requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("eMotion does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "butterfly" | "butterfly_fx_priority") {
                    if c.attribute("butterfly").is_none() {
                        return Err("butterfly parameters require a butterfly variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("butterfly requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("butterfly requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("butterfly does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "julia3Dz" | "julia3Dz_fx_priority" | "julia3Dz_power") {
                    if c.attribute("julia3Dz").is_none() {
                        return Err("julia3Dz parameters require a julia3Dz variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("julia3Dz requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("julia3Dz requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("julia3Dz does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "post_rblur"
                        | "post_rblur_fx_priority"
                        | "post_rblur_strength"
                        | "post_rblur_offset"
                        | "post_rblur_center_x"
                        | "post_rblur_center_y"
                ) {
                    if c.attribute("post_rblur").is_none() {
                        return Err("post_rblur parameters require a post_rblur variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("post_rblur requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("post_rblur requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("post_rblur does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "post_curl" | "post_curl_fx_priority" | "post_curl_c1" | "post_curl_c2"
                ) {
                    if c.attribute("post_curl").is_none() {
                        return Err("post_curl parameters require a post_curl variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("post_curl requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("post_curl requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("post_curl does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "pre_circlecrop"
                        | "pre_circlecrop_fx_priority"
                        | "pre_circlecrop_radius"
                        | "pre_circlecrop_x"
                        | "pre_circlecrop_y"
                        | "pre_circlecrop_scatter_area"
                        | "pre_circlecrop_zero"
                ) {
                    if c.attribute("pre_circlecrop").is_none() {
                        return Err(
                            "pre_circlecrop parameters require a pre_circlecrop variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("pre_circlecrop requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err(
                            "pre_circlecrop requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("pre_circlecrop does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "julian2"
                        | "julian2_fx_priority"
                        | "julian2_power"
                        | "julian2_dist"
                        | "julian2_a"
                        | "julian2_b"
                        | "julian2_c"
                        | "julian2_d"
                        | "julian2_e"
                        | "julian2_f"
                ) {
                    if c.attribute("julian2").is_none() {
                        return Err("julian2 parameters require a julian2 variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("julian2 requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("julian2 requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("julian2 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "post_log_tile2"
                        | "post_log_tile2_fx_priority"
                        | "post_log_tile2_spreadx"
                        | "post_log_tile2_spready"
                        | "post_log_tile2_spreadz"
                ) {
                    if c.attribute("post_log_tile2").is_none() {
                        return Err(
                            "post_log_tile2 parameters require a post_log_tile2 variation".into(),
                        );
                    }
                    if !shadow_free_solid {
                        return Err("post_log_tile2 requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err(
                            "post_log_tile2 requires canonical double-quoted attributes".into()
                        );
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("post_log_tile2 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "cpow" | "cpow_fx_priority" | "cpow_r" | "cpow_i" | "cpow_power"
                ) {
                    if c.attribute("cpow").is_none() {
                        return Err("cpow parameters require a cpow variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("cpow requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("cpow requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("cpow does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "log" | "log_fx_priority") {
                    if c.attribute("log").is_none() {
                        return Err("log parameters require a log variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("log requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("log requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("log does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "polar2" | "polar2_fx_priority") {
                    if c.attribute("polar2").is_none() {
                        return Err("polar2 parameters require a polar2 variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("polar2 requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("polar2 requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("polar2 does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(key, "flux" | "flux_fx_priority" | "flux_spread") {
                    if c.attribute("flux").is_none() {
                        return Err("flux parameters require a flux variation".into());
                    }
                    if !shadow_free_solid {
                        return Err("flux requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("flux requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("flux does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "blob3D" | "blob3D_fx_priority" | "blob3D_low" | "blob3D_high" | "blob3D_waves"
                ) {
                    if c.attribute("blob3D").is_none() {
                        return Err("blob3D parameters require a blob3D variation".into());
                    }
                    if !shadow_free_solid || is_final {
                        return Err("blob3D requires a supported solid xform".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("blob3D does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if matches!(
                    key,
                    "auger"
                        | "auger_fx_priority"
                        | "auger_freq"
                        | "auger_weight"
                        | "auger_sym"
                        | "auger_scale"
                ) {
                    if c.attribute("auger").is_none() {
                        return Err("auger parameters require an auger variation".into());
                    }
                    if !shadow_free_solid || is_final {
                        return Err("auger requires a supported solid xform".into());
                    }
                    let elem = c.elem;
                    let canonical = |a: roxmltree::Attribute<'_, '_>| {
                        let raw = &elem.document().input_text()[a.range()];
                        let k = a.name();
                        raw.len() == k.len() + a.value().len() + 3
                            && raw.starts_with(k)
                            && raw.as_bytes()[k.len()..k.len() + 2] == *b"=\""
                            && raw.ends_with('"')
                            && &raw[k.len() + 2..raw.len() - 1] == a.value()
                    };
                    if !in_subflame && !elem.attributes().all(canonical) {
                        return Err("auger requires canonical double-quoted attributes".into());
                    }
                    if c.attribute("auger_fx_priority") != Some("-1") {
                        return Err("auger requires explicit pre priority -1".into());
                    }
                    if c.attribute("wfield_type").is_some() {
                        return Err("auger does not support weighting fields".into());
                    }
                    return Ok(true);
                }
                if key == "dc_perlin" || key.starts_with("dc_perlin_") {
                    return Ok(allow_solid_focus
                        && !is_final
                        && c.attribute("dc_perlin").is_some()
                        && (matches!(key, "dc_perlin" | "dc_perlin_fx_priority")
                            || ZERO_PERLIN_SETTINGS.iter().any(|&(known, _)| key == known)));
                }
                if key == "sattractor3D" || key.starts_with("sattractor3D_") {
                    return Ok(allow_solid_focus
                        && !is_final
                        && c.attribute("sattractor3D").is_some()
                        && (matches!(key, "sattractor3D" | "sattractor3D_fx_priority")
                            || ATTRACTOR_NUMERIC.contains(&key)
                            || ATTRACTOR_FIXED.iter().any(|&(known, _)| key == known)));
                }
                if key.starts_with("wfield_") {
                    if matches!(
                        c.attribute("wfield_type"),
                        Some("VALUE_NOISE" | "PERLIN_NOISE")
                    ) {
                        return Ok(matches!(
                            key,
                            "wfield_type"
                                | "wfield_input"
                                | "wfield_noise_seed"
                                | "wfield_noise_frequency"
                                | "wfield_var_amount_intensity"
                                | "wfield_color_intensity"
                                | "wfield_jitter_intensity"
                                | "wfield_var_param1_intensity"
                                | "wfield_var_param1_var_name"
                                | "wfield_var_param1_param_name"
                                | "wfield_var_param2_intensity"
                                | "wfield_var_param3_intensity"
                        ));
                    }
                    if !is_final && c.attribute("wfield_type") == Some("SIMPLEX_FRACTAL_NOISE") {
                        return match key {
                            "wfield_type"
                            | "wfield_var_amount_intensity"
                            | "wfield_noise_seed"
                            | "wfield_noise_frequency"
                            | "wfield_fract_noise_gain"
                            | "wfield_fract_noise_lacunarity"
                            | "wfield_fract_noise_octaves" => Ok(true),
                            "wfield_input" => Ok(value == "AFFINE"),
                            "wfield_fract_noise_fract_type" => Ok(value == "FBM"),
                            "wfield_color_intensity"
                            | "wfield_jitter_intensity"
                            | "wfield_var_param1_intensity"
                            | "wfield_var_param2_intensity"
                            | "wfield_var_param3_intensity" => Ok(finite(value, key)? == 0.0),
                            _ => Ok(false),
                        };
                    }
                    if c.attribute("wfield_type") == Some("CUBIC_FRACTAL_NOISE") {
                        return match key {
                            "wfield_type"
                            | "wfield_color_intensity"
                            | "wfield_noise_seed"
                            | "wfield_noise_frequency"
                            | "wfield_fract_noise_gain"
                            | "wfield_fract_noise_lacunarity"
                            | "wfield_fract_noise_octaves" => Ok(true),
                            "wfield_input" => Ok(value == "POSITION"),
                            "wfield_fract_noise_fract_type" => Ok(value == "FBM"),
                            "wfield_var_amount_intensity"
                            | "wfield_jitter_intensity"
                            | "wfield_var_param1_intensity"
                            | "wfield_var_param2_intensity"
                            | "wfield_var_param3_intensity" => Ok(finite(value, key)? == 0.0),
                            _ => Ok(false),
                        };
                    }
                    if c.attribute("wfield_type") != Some("CELLULAR_NOISE") {
                        return Ok(false);
                    }
                    return match key {
                        "wfield_type" => Ok(true),
                        "wfield_input" => Ok(value == "AFFINE"),
                        "wfield_color_intensity" => {
                            finite(value, key)?;
                            Ok(true)
                        }
                        "wfield_var_amount_intensity"
                        | "wfield_var_param1_intensity"
                        | "wfield_var_param2_intensity"
                        | "wfield_var_param3_intensity"
                        | "wfield_jitter_intensity" => {
                            if finite(value, key)? == 0.0 {
                                Ok(true)
                            } else {
                                Err(format!("unsupported active weighting field: {key}"))
                            }
                        }
                        "wfield_noise_seed" => Ok(value.parse::<i32>().is_ok()),
                        "wfield_noise_frequency" => {
                            finite(value, key)?;
                            Ok(true)
                        }
                        "wfield_cell_noise_return_type" => Ok(value == "DISTANCE2"),
                        "wfield_cell_noise_dist_function" => {
                            Ok(matches!(value, "EUCLIDIAN" | "MANHATTAN"))
                        }
                        _ => Ok(false),
                    };
                }
                Ok(key.ends_with("_fx_priority"))
            },
        )?;
        if !child_elements(c)?.is_empty() {
            return Err("xform children are unsupported".into());
        }
        let mut color_mods = [[0.5, 0.0]; 4];
        for (slot, (val_key, speed_key)) in [
            ("mod_gamma", "mod_gamma_speed"),
            ("mod_contrast", "mod_contrast_speed"),
            ("mod_saturation", "mod_saturation_speed"),
            ("mod_hue", "mod_hue_speed"),
        ]
        .into_iter()
        .enumerate()
        {
            let val = number(c, val_key, 0.0)?;
            let speed = number(c, speed_key, 0.0)?;
            for (key, num) in [(val_key, val), (speed_key, speed)] {
                if num != 0.0 {
                    if !shadow_free_solid {
                        return Err(format!("unsupported non-default {key}"));
                    }
                    if !is_canonical_solid() {
                        return Err(format!("{key} requires canonical double-quoted attributes"));
                    }
                } else if c.attribute(key).is_some() && !is_canonical_solid() {
                    return Err(format!("{key} requires canonical double-quoted attributes"));
                }
            }
            color_mods[slot] = [(1.0 + speed) * 0.5, val * (1.0 - speed) * 0.5];
        }
        let chaos = if let Some(chaos) = c.attribute("chaos") {
            let values = chaos
                .split_whitespace()
                .map(|v| finite(v, "chaos"))
                .collect::<Result<Vec<_>, _>>()?;
            if values.len() != xforms.len() || values.iter().any(|v| *v < 0.0) {
                return Err("chaos requires one nonnegative multiplier per xform".into());
            }
            // Layer.refreshModWeightTables only reads ordinary rows. Finals
            // run in document order without a weighted selection.
            if is_final {
                None
            } else {
                Some(values)
            }
        } else {
            None
        };
        let (weight, color) = if is_final {
            (number(c, "weight", 0.0)?, number(c, "color", 0.0)?)
        } else {
            (
                finite(&required(c, "weight")?, "weight")?,
                finite(&required(c, "color")?, "color")?,
            )
        };
        // Material does not enter the supported nonsolid raster. Only admit defaults.
        for key in ["material", "material_speed"] {
            if number(c, key, 0.0)? != 0.0 {
                return Err(format!("unsupported nonzero {key}"));
            }
        }
        let symmetry = number(c, "symmetry", 0.)?;
        let diffuse_color = match c.attribute("color_type") {
            None | Some("UNSET") => in_subflame || !is_final,
            Some("DIFFUSION") => true,
            Some("NONE") => false,
            Some(mode) => return Err(format!("unsupported color_type: {mode}")),
        };
        let affine = affine_plane(c, "coefs", true)?;
        let affine_yz_zx = [
            affine_plane(c, "yzCoefs", false)?,
            affine_plane(c, "zxCoefs", false)?,
        ];
        let post = [
            affine_plane(c, "post", false)?,
            affine_plane(c, "yzPost", false)?,
            affine_plane(c, "zxPost", false)?,
        ];
        if c.attribute("pdj").is_none()
            && ["pdj_a", "pdj_b", "pdj_c", "pdj_d"]
                .iter()
                .any(|key| c.attribute(*key).is_some())
        {
            return Err("pdj parameters require a pdj variation".into());
        }
        if c.attribute("rectangles").is_none()
            && (c.attribute("rectangles_x").is_some() || c.attribute("rectangles_y").is_some())
        {
            return Err("rectangles parameters require a rectangles variation".into());
        }
        if c.attribute("curl3D").is_none()
            && ["curl3D_cx", "curl3D_cy", "curl3D_cz"]
                .iter()
                .any(|key| c.attribute(*key).is_some())
        {
            return Err("curl3D parameters require a curl3D variation".into());
        }
        if c.attribute("fan2").is_none()
            && (c.attribute("fan2_x").is_some() || c.attribute("fan2_y").is_some())
        {
            return Err("fan2 parameters require a fan2 variation".into());
        }
        if c.attribute("julia3D").is_none() && c.attribute("julia3D_power").is_some() {
            return Err("julia3D_power requires a julia3D variation".into());
        }
        if c.attribute("splits").is_none()
            && [
                "splits_x",
                "splits_y",
                "splits_lshear",
                "splits_rshear",
                "splits_ushear",
                "splits_dshear",
            ]
            .iter()
            .any(|key| c.attribute(*key).is_some())
        {
            return Err("splits parameters require a splits variation".into());
        }
        if c.attribute("mobius_dragon_3D").is_none()
            && [
                "mobius_dragon_3D_re",
                "mobius_dragon_3D_im",
                "mobius_dragon_3D_x_spread",
                "mobius_dragon_3D_y_spread",
                "mobius_dragon_3D_z_spread",
                "mobius_dragon_3D_x_add",
                "mobius_dragon_3D_y_add",
                "mobius_dragon_3D_log_spread",
                "mobius_dragon_3D_line_enable",
                "mobius_dragon_3D_line_weight",
                "mobius_dragon_3D_line_color_shift",
                "mobius_dragon_3D_mag_color",
                "mobius_dragon_3D_mag_color_scale",
                "mobius_dragon_3D_iterations",
            ]
            .iter()
            .any(|key| c.attribute(*key).is_some())
        {
            return Err("mobius_dragon_3D parameters require the variation".into());
        }
        if c.attribute("separation").is_none()
            && [
                "separation_x",
                "separation_xinside",
                "separation_y",
                "separation_yinside",
            ]
            .iter()
            .any(|key| c.attribute(*key).is_some())
        {
            return Err("separation parameters require a separation variation".into());
        }
        if c.attribute("csin").is_none() && c.attribute("csin_stretch").is_some() {
            return Err("csin_stretch requires a csin variation".into());
        }
        if c.attribute("eclipse").is_none() && c.attribute("eclipse_shift").is_some() {
            return Err("eclipse_shift requires an eclipse variation".into());
        }
        if c.attribute("elliptic").is_none() && c.attribute("elliptic_mode").is_some() {
            return Err("elliptic_mode requires an elliptic variation".into());
        }
        if c.attribute("julian").is_none()
            && ["julian_power", "julian_dist"]
                .iter()
                .any(|key| c.attribute(*key).is_some())
        {
            return Err("julian parameters require a julian variation".into());
        }
        for (kind, params) in [
            (
                "hole2",
                &[
                    "hole2_a",
                    "hole2_b",
                    "hole2_c",
                    "hole2_d",
                    "hole2_inside",
                    "hole2_shape",
                ][..],
            ),
            (
                "w",
                &[
                    "w_angle",
                    "w_hypergon",
                    "w_hypergon_n",
                    "w_hypergon_r",
                    "w_star",
                    "w_star_n",
                    "w_star_slope",
                    "w_lituus",
                    "w_lituus_a",
                    "w_super",
                    "w_super_m",
                    "w_super_n1",
                    "w_super_n2",
                    "w_super_n3",
                ][..],
            ),
            ("pre_curl", &["pre_curl_c1", "pre_curl_c2"][..]),
            ("scry2", &["scry2_sides", "scry2_star", "scry2_circle"][..]),
            ("line", &["line_delta", "line_phi"][..]),
            ("plusrecip", &["plusrecip_ar", "plusrecip_ai"][..]),
            (
                "prepost_circlize",
                &[
                    "prepost_circlize_n",
                    "prepost_circlize_rotation",
                    "prepost_circlize_reverse",
                ][..],
            ),
            ("modulus", &["modulus_x", "modulus_y"][..]),
            (
                "prepost_mobius",
                &[
                    "prepost_mobius_re_a",
                    "prepost_mobius_im_a",
                    "prepost_mobius_re_b",
                    "prepost_mobius_im_b",
                    "prepost_mobius_re_c",
                    "prepost_mobius_im_c",
                    "prepost_mobius_re_d",
                    "prepost_mobius_im_d",
                ][..],
            ),
            (
                "inversion",
                &[
                    "inversion_scale",
                    "inversion_rotation",
                    "inversion_shape",
                    "inversion_imode",
                    "inversion_hide_uninverted",
                    "inversion_a",
                    "inversion_b",
                    "inversion_c",
                    "inversion_d",
                    "inversion_e",
                    "inversion_f",
                    "inversion_ring_mode",
                    "inversion_ring_scale",
                    "inversion_pnorm_point",
                    "inversion_pnorm_shape",
                    "inversion_pnorm_pmod",
                    "inversion_pnorm_smod",
                    "inversion_draw_shape",
                    "inversion_shape_thickness",
                    "inversion_passthrough",
                    "inversion_guides_enabled",
                    "inversion_color_measure",
                    "inversion_color_gradient",
                    "inversion_color_low_threshold",
                    "inversion_color_high_threshold",
                ][..],
            ),
            (
                "post_smartcrop",
                &[
                    "post_smartcrop_power",
                    "post_smartcrop_radius",
                    "post_smartcrop_roundstr",
                    "post_smartcrop_roundwidth",
                    "post_smartcrop_distortion",
                    "post_smartcrop_edge",
                    "post_smartcrop_scatter",
                    "post_smartcrop_offset",
                    "post_smartcrop_cropmode",
                    "post_smartcrop_static",
                ][..],
            ),
            (
                "post_point_crop",
                &[
                    "post_point_crop_x_offset",
                    "post_point_crop_y_offset",
                    "post_point_crop_z_offset",
                    "post_point_crop_point_hide_enable",
                    "post_point_crop_point_crop_enable",
                    "post_point_crop_x_width",
                    "post_point_crop_y_width",
                    "post_point_crop_z_width",
                ][..],
            ),
            (
                "post_circlecrop",
                &[
                    "post_circlecrop_radius",
                    "post_circlecrop_x",
                    "post_circlecrop_y",
                    "post_circlecrop_scatter_area",
                    "post_circlecrop_zero",
                ][..],
            ),
            (
                "post_mirror_wf",
                &[
                    "post_mirror_wf_xaxis",
                    "post_mirror_wf_yaxis",
                    "post_mirror_wf_zaxis",
                    "post_mirror_wf_xshift",
                    "post_mirror_wf_yshift",
                    "post_mirror_wf_zshift",
                    "post_mirror_wf_xscale",
                    "post_mirror_wf_yscale",
                    "post_mirror_wf_xcolorshift",
                    "post_mirror_wf_ycolorshift",
                    "post_mirror_wf_zcolorshift",
                ][..],
            ),
            (
                "waveblur_wf",
                &[
                    "waveblur_wf_count",
                    "waveblur_wf_phase",
                    "waveblur_wf_amplitude_z",
                    "waveblur_wf_damping_z",
                    "waveblur_wf_direct_color",
                    "waveblur_wf_color_scale",
                    "waveblur_wf_color_offset",
                ][..],
            ),
            (
                "lazysusan",
                &[
                    "lazysusan_space",
                    "lazysusan_twist",
                    "lazysusan_spin",
                    "lazysusan_x",
                    "lazysusan_y",
                ][..],
            ),
            ("dc_carpet", &["dc_carpet_origin"][..]),
            (
                "dc_cylinder2",
                &[
                    "dc_cylinder2_offset",
                    "dc_cylinder2_angle",
                    "dc_cylinder2_scale",
                    "dc_cylinder2_x",
                    "dc_cylinder2_y",
                    "dc_cylinder2_blur",
                ][..],
            ),
            (
                "waves2_radial",
                &[
                    "waves2_radial_w2r_scalex",
                    "waves2_radial_w2r_scaley",
                    "waves2_radial_w2r_freqx",
                    "waves2_radial_w2r_freqy",
                    "waves2_radial_w2r_null",
                    "waves2_radial_w2r_distance",
                ][..],
            ),
            ("eJulia", &["eJulia_power"][..]),
            ("bipolar", &["bipolar_shift"][..]),
            (
                "bwraps7",
                &[
                    "bwraps7_cellsize",
                    "bwraps7_space",
                    "bwraps7_gain",
                    "bwraps7_inner_twist",
                    "bwraps7_outer_twist",
                ][..],
            ),
            (
                "waves22",
                &[
                    "waves22_scalex",
                    "waves22_scaley",
                    "waves22_freqx",
                    "waves22_freqy",
                    "waves22_modex",
                    "waves22_modey",
                    "waves22_powerx",
                    "waves22_powery",
                ][..],
            ),
            (
                "waves3",
                &[
                    "waves3_scalex",
                    "waves3_scaley",
                    "waves3_freqx",
                    "waves3_freqy",
                    "waves3_sx_freq",
                    "waves3_sy_freq",
                ][..],
            ),
            (
                "waves2",
                &[
                    "waves2_scalex",
                    "waves2_scaley",
                    "waves2_freqx",
                    "waves2_freqy",
                ][..],
            ),
            (
                "mobius",
                &[
                    "mobius_re_a",
                    "mobius_im_a",
                    "mobius_re_b",
                    "mobius_im_b",
                    "mobius_re_c",
                    "mobius_im_c",
                    "mobius_re_d",
                    "mobius_im_d",
                ][..],
            ),
            (
                "nBlur",
                &[
                    "nBlur_numEdges",
                    "nBlur_numStripes",
                    "nBlur_ratioStripes",
                    "nBlur_ratioHole",
                    "nBlur_circumCircle",
                    "nBlur_adjustToLinear",
                    "nBlur_equalBlur",
                    "nBlur_exactCalc",
                    "nBlur_highlightEdges",
                ][..],
            ),
            ("radial_blur", &["radial_blur_angle"][..]),
            ("curl", &["curl_c1", "curl_c2"][..]),
        ] {
            if c.attribute(kind).is_none() && params.iter().any(|key| c.attribute(*key).is_some()) {
                return Err(format!("{kind} parameters require a {kind} variation"));
            }
        }
        for name in ["pre_crop", "post_crop"] {
            for key in ["left", "right", "top", "bottom", "scatter_area", "zero"] {
                if c.attribute(name).is_none()
                    && c.attribute(format!("{name}_{key}").as_str()).is_some()
                {
                    return Err(format!("{name} parameters require a {name} variation"));
                }
            }
        }
        let has_any_post_smartcrop = c
            .attributes()
            .any(|a| strip_index(a.name()).0 == "post_smartcrop");
        if !has_any_post_smartcrop
            && [
                "post_scrop_power",
                "post_scrop_radius",
                "post_scrop_roundstr",
                "post_scrop_roundwidth",
                "post_scrop_distortion",
                "post_scrop_edge",
                "post_scrop_scatter",
                "post_scrop_offset",
                "post_scrop_cropmode",
                "post_scrop_static",
            ]
            .iter()
            .any(|key| c.attribute(*key).is_some())
        {
            return Err("post_smartcrop parameters require a post_smartcrop variation".into());
        }
        let has_any_nblur = c.attributes().any(|a| strip_index(a.name()).0 == "nBlur");
        if !has_any_nblur
            && [
                "nb_numEdges",
                "nb_numStripes",
                "nb_ratioStripes",
                "nb_ratioHole",
                "nb_circumCircle",
                "nb_adjustToLinear",
                "nb_equalBlur",
                "nb_exactCalc",
                "nb_highlightEdges",
            ]
            .iter()
            .any(|key| c.attribute(*key).is_some())
        {
            return Err("nBlur parameters require a nBlur variation".into());
        }
        // AbstractFlameReader inserts variations as it walks XML attributes;
        // XForm initializes in that order and preserves it within each stage.
        let mut priorities: Vec<_> = c
            .attributes()
            .filter_map(|attr| {
                attr.name()
                    .strip_suffix("_fx_priority")
                    .map(|name| (name, attr.value()))
            })
            .collect();
        let mut variations = Vec::new();
        let mut plot_formulas = Vec::new();
        let mut subflames = Vec::new();
        let elem = c;
        let mut matched_indexed = std::collections::HashSet::new();
        for attr in elem.attributes() {
            let raw_name = attr.name();
            let (canon_name, inst) = strip_index(raw_name);
            if let Some((inst_prefix, _)) = inst {
                if raw_name != inst_prefix {
                    continue;
                }
            }
            let c = VarScope { elem, inst };
            let mut kind = match canon_name.as_ref() {
                "sattractor3D" => VariationKind::StrangeAttractor,
                "dc_perlin" => {
                    if finite(attr.value(), "dc_perlin")? != 0.0 {
                        return Err("nonzero dc_perlin amount is unsupported".into());
                    }
                    for &(key, expected) in ZERO_PERLIN_SETTINGS {
                        if number(c, key, expected)? != expected {
                            return Err(format!("unsupported {key}"));
                        }
                    }
                    VariationKind::ZeroDcPerlin
                }
                "linear3D" => VariationKind::Linear3D,
                "affine3D" => VariationKind::Affine3D(read_affine3d(c)?),
                "spherical3D" => VariationKind::Spherical3D,
                "spherical" => VariationKind::Spherical,
                "cylinder" => VariationKind::Cylinder,
                "nBlur" => {
                    let nb_num = |param: &str, default: f64| -> Result<f64, String> {
                        let primary = format!("nBlur_{param}");
                        if let Some(raw) = c.attribute(&primary) {
                            return finite(raw, &primary);
                        }
                        let alt = format!("nb_{param}");
                        if let Some(raw) = elem.attribute(alt.as_str()) {
                            return finite(raw, &alt);
                        }
                        Ok(default)
                    };
                    let nb_int = |param: &str, default: f64| -> Result<i32, String> {
                        nb_num(param, default).map(|v| (v.abs() + 0.5).copysign(v) as i32)
                    };
                    let nb_flag = |param: &str, default: f64| -> Result<bool, String> {
                        nb_int(param, default).map(|v| v.clamp(0, 1) != 0)
                    };
                    let edges = nb_int("numEdges", 3.0)?.max(3);
                    if edges > 16_384 {
                        return Err("nBlur supports at most 16384 edges".into());
                    }
                    let stripes = nb_int("numStripes", 0.0)?;
                    if stripes.unsigned_abs() > 1024 {
                        return Err("nBlur supports at most 1024 stripes".into());
                    }
                    let circle = nb_flag("circumCircle", 0.0)?;
                    let raw_exact = nb_flag("exactCalc", 0.0)?;
                    let raw_highlight = nb_num("highlightEdges", 1.0)?;
                    let exact_calc = if circle { false } else { raw_exact };
                    let mut hole = nb_num("ratioHole", 0.0)?.clamp(0.0, 1.0);
                    if hole > 0.95 && exact_calc && !circle {
                        hole = 0.95;
                    }
                    let highlight = if circle { 0.1 } else { raw_highlight.max(0.1) };
                    VariationKind::NBlur {
                        edges,
                        stripes,
                        ratio_stripes: nb_num("ratioStripes", 1.0)?.clamp(0.0, 2.0),
                        hole,
                        circle,
                        linear: nb_flag("adjustToLinear", 1.0)?,
                        equal: nb_flag("equalBlur", 1.0)?,
                        exact_calc,
                        highlight,
                    }
                }
                "radial_blur" => VariationKind::RadialBlur {
                    angle: number(c, "radial_blur_angle", 0.5)?,
                },
                "curl" => VariationKind::Curl {
                    c1: number(c, "curl_c1", 0.1)?,
                    c2: number(c, "curl_c2", 0.0)?,
                },
                "gaussian_blur" => VariationKind::GaussianBlur,
                "splits" => VariationKind::Splits {
                    x: number(c, "splits_x", 0.4)?,
                    y: number(c, "splits_y", 0.6)?,
                    lshear: number(c, "splits_lshear", 0.0)?,
                    rshear: number(c, "splits_rshear", 0.0)?,
                    ushear: number(c, "splits_ushear", 0.0)?,
                    dshear: number(c, "splits_dshear", 0.0)?,
                },
                "waves" => VariationKind::Waves,
                "bwraps7" => VariationKind::BWraps7 {
                    cell: number(c, "bwraps7_cellsize", 1.0)?,
                    space: number(c, "bwraps7_space", 0.0)?,
                    gain: number(c, "bwraps7_gain", 2.0)?,
                    twist: [
                        number(c, "bwraps7_inner_twist", 0.0)?,
                        number(c, "bwraps7_outer_twist", 0.0)?,
                    ],
                },
                "lazysusan" => VariationKind::LazySusan {
                    space: number(c, "lazysusan_space", 0.4)?,
                    twist: number(c, "lazysusan_twist", 0.2)?,
                    spin: number(c, "lazysusan_spin", 0.1)?,
                    center: [
                        number(c, "lazysusan_x", 0.1)?,
                        number(c, "lazysusan_y", 0.2)?,
                    ],
                },
                "bubble" => VariationKind::Bubble,
                "spiral" => VariationKind::Spiral,
                "pdj" => VariationKind::Pdj {
                    a: number(c, "pdj_a", 1.0)?,
                    b: number(c, "pdj_b", 2.0)?,
                    c: number(c, "pdj_c", 3.0)?,
                    d: number(c, "pdj_d", 4.0)?,
                },
                "disc" => VariationKind::Disc,
                "hemisphere" => VariationKind::Hemisphere,
                "swirl" => VariationKind::Swirl,
                "heart" => VariationKind::Heart,
                "horseshoe" => VariationKind::Horseshoe,
                "cross" => VariationKind::Cross,
                "eJulia" => {
                    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                        return Err("eJulia requires the Linux x86-64 Java math backend".into());
                    }
                    let raw = number(c, "eJulia_power", 2.0)?;
                    let power = (raw.abs() + 0.5).copysign(raw) as i32;
                    if power == 0 {
                        return Err("unsupported zero eJulia power".into());
                    }
                    VariationKind::EJulia { power }
                }
                "bipolar" => {
                    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                        return Err("bipolar requires the Linux x86-64 Java math backend".into());
                    }
                    VariationKind::Bipolar {
                        shift: number(c, "bipolar_shift", 0.0)?,
                    }
                }
                key @ ("acosh" | "acoth" | "sqrt_atanh") => {
                    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                        return Err(format!("{key} requires the Linux x86-64 Java math backend"));
                    }
                    match key {
                        "acosh" => VariationKind::Acosh,
                        "acoth" => VariationKind::Acoth,
                        _ => VariationKind::SqrtAtanh,
                    }
                }
                "mobius_dragon_3D" => {
                    let param =
                        |name, default| number(c, &format!("mobius_dragon_3D_{name}"), default);
                    let bounded = |name, default, max: i32| -> Result<i32, String> {
                        let v = param(name, default)?;
                        let rounded = (v.abs() + 0.5).copysign(v) as i32;
                        Ok(rounded.clamp(0, max))
                    };
                    // The line branch changes color temporarily; the final assignment overwrites it.
                    param("line_color_shift", 0.1)?;
                    VariationKind::MobiusDragon {
                        divisor: [param("re", 1.0)?, param("im", 0.0)?],
                        spread: [
                            param("x_spread", 1.0)?,
                            param("y_spread", 0.0)?,
                            param("z_spread", 0.0)?,
                        ],
                        offset: [param("x_add", 0.0)?, param("y_add", 0.0)?],
                        log_spread: param("log_spread", 271_828.0 / 100_000.0)?,
                        line_enable: bounded("line_enable", 1.0, 1)? == 1,
                        line_weight: param("line_weight", 0.125)?,
                        mag_color: bounded("mag_color", 1.0, 1)? == 1,
                        mag_color_scale: param("mag_color_scale", 0.5)?,
                        iterations: bounded("iterations", 1.0, 24)? as u8,
                    }
                }
                "xerf" => VariationKind::Xerf,
                "glynnia" => VariationKind::Glynnia,
                "square" => VariationKind::Square,
                "flatten" => VariationKind::Flatten,
                "pre_spherical" => VariationKind::PreSpherical,
                "pre_zscale" => VariationKind::PreZScale,
                "pre_ztranslate" => VariationKind::PreZTranslate,
                "zcone" => VariationKind::ZCone,
                "zscale" => VariationKind::ZScale,
                "bTransform" => VariationKind::BTransform {
                    rotate: number(c, "bTransform_rotate", 0.0)?,
                    power: ftoi(number(c, "bTransform_power", 1.0)?).clamp(1, i32::MAX),
                    r#move: number(c, "bTransform_move", 0.0)?,
                    split: number(c, "bTransform_split", 0.0)?,
                },
                "loonie" => VariationKind::Loonie,
                "eyefish" => VariationKind::Eyefish,
                "rays" => VariationKind::Rays,
                "bSwirl" => VariationKind::BSwirl {
                    r#in: number(c, "bSwirl_in", 0.0)?,
                    out: number(c, "bSwirl_out", 0.0)?,
                },
                "sphericalN" => {
                    let sp_num = |primary: &str, alt: &str, default: f64| -> Result<f64, String> {
                        if let Some(raw) = c.attribute(primary) {
                            return finite(raw, primary);
                        }
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                        Ok(default)
                    };
                    VariationKind::SphericalN {
                        power: sp_num("sphericalN_power", "SphericalN_Power", 3.0)?,
                        dist: sp_num("sphericalN_dist", "SphericalN_Dist", 1.0)?,
                    }
                }
                "whorl" => VariationKind::Whorl {
                    inside: number(c, "whorl_inside", 0.10)?,
                    outside: number(c, "whorl_outside", 0.20)?,
                },
                "shredlin" => VariationKind::Shredlin {
                    xdistance: number(c, "shredlin_xdistance", 1.0)?,
                    xwidth: number(c, "shredlin_xwidth", 0.5)?.clamp(-1.0, 1.0),
                    ydistance: number(c, "shredlin_ydistance", 1.0)?,
                    ywidth: number(c, "shredlin_ywidth", 0.5)?.clamp(-1.0, 1.0),
                },
                "eMotion" => VariationKind::EMotion {
                    r#move: number(c, "eMotion_move", 0.0)?,
                    rotate: number(c, "eMotion_rotate", 0.0)?,
                },
                "butterfly" => VariationKind::Butterfly,
                "julia3Dz" => {
                    let raw = finite(&required(c, "julia3Dz_power")?, "julia3Dz_power")?;
                    let power = ftoi(raw);
                    if power == 0 {
                        return Err("julia3Dz_power must round to a nonzero integer".into());
                    }
                    VariationKind::Julia3DZ { power }
                }
                "post_rblur" => VariationKind::PostRBlur {
                    s2: 2.0 * number(c, "post_rblur_strength", 1.0)?,
                    offset: number(c, "post_rblur_offset", 1.0)?,
                    center_x: number(c, "post_rblur_center_x", 0.0)?,
                    center_y: number(c, "post_rblur_center_y", 1.0)?,
                },
                "post_curl" => VariationKind::PostCurl {
                    c1: number(c, "post_curl_c1", 0.0)?,
                    c2: number(c, "post_curl_c2", 0.0)?,
                },
                "pre_circlecrop" => VariationKind::PreCircleCrop {
                    radius: number(c, "pre_circlecrop_radius", 1.0)?,
                    x: number(c, "pre_circlecrop_x", 0.0)?,
                    y: number(c, "pre_circlecrop_y", 0.0)?,
                    c_a: number(c, "pre_circlecrop_scatter_area", 0.0)?.clamp(-1.0, 1.0),
                    zero: ftoi(number(c, "pre_circlecrop_zero", 1.0)?),
                },
                "julian2" => {
                    let raw = finite(&required(c, "julian2_power")?, "julian2_power")?;
                    let power = ftoi(raw);
                    let dist = number(c, "julian2_dist", 1.0)?;
                    let (abs_n, c_n) = if power == 0 {
                        (0, 0.0)
                    } else {
                        (power.wrapping_abs(), dist / f64::from(power) * 0.5)
                    };
                    VariationKind::JuliaN2 {
                        power,
                        abs_n,
                        c_n,
                        a: number(c, "julian2_a", 1.0)?,
                        b: number(c, "julian2_b", 0.0)?,
                        c: number(c, "julian2_c", 0.0)?,
                        d: number(c, "julian2_d", 1.0)?,
                        e: number(c, "julian2_e", 0.0)?,
                        f: number(c, "julian2_f", 0.0)?,
                    }
                }
                "post_log_tile2" => VariationKind::PostLogTile2 {
                    spreadx: number(c, "post_log_tile2_spreadx", 2.0)?,
                    spready: number(c, "post_log_tile2_spready", 2.0)?,
                    spreadz: number(c, "post_log_tile2_spreadz", 0.0)?,
                },
                "cpow" => VariationKind::CPow {
                    r: number(c, "cpow_r", 1.0)?,
                    i: number(c, "cpow_i", 0.1)?,
                    power: number(c, "cpow_power", 1.5)?,
                },
                "log" => VariationKind::Log,
                "polar2" => VariationKind::Polar2,
                "flux" => VariationKind::Flux {
                    spread: number(c, "flux_spread", 0.30)?,
                },
                "w" => {
                    if c.attribute("w_angle").is_none() || c.attribute("w_hypergon").is_none() {
                        return Err(
                            "w requires explicit w_angle and w_hypergon (random Java defaults)"
                                .into(),
                        );
                    }
                    let n = |key, default| number(c, key, default);
                    let sides = |key, default| {
                        n(key, default).map(|v| ((v.abs() + 0.5).copysign(v) as i32).max(3) as f64)
                    };
                    VariationKind::W {
                        angle: n("w_angle", 0.0)?,
                        hypergon: [
                            n("w_hypergon", 0.0)?,
                            sides("w_hypergon_n", 4.0)?,
                            n("w_hypergon_r", 1.0)?,
                        ],
                        star: [
                            n("w_star", 0.0)?,
                            sides("w_star_n", 5.0)?,
                            n("w_star_slope", 2.0)?,
                        ],
                        lituus: [n("w_lituus", 0.0)?, n("w_lituus_a", 1.0)?],
                        supershape: [
                            n("w_super", 0.0)?,
                            n("w_super_m", 1.0)?,
                            n("w_super_n1", 1.0)?,
                            n("w_super_n2", 1.0)?,
                            n("w_super_n3", 0.0)?,
                        ],
                    }
                }
                "hole2" => {
                    let int = |key, upper| {
                        number(c, key, 0.0)
                            .map(|v| ((v.abs() + 0.5).copysign(v) as i32).clamp(0, upper))
                    };
                    VariationKind::Hole2 {
                        a: number(c, "hole2_a", 1.0)?,
                        b: number(c, "hole2_b", 2.0)?,
                        c: number(c, "hole2_c", 1.0)?,
                        d: number(c, "hole2_d", 1.0)?,
                        inside: int("hole2_inside", 1)? == 1,
                        shape: int("hole2_shape", 9)? as u8,
                    }
                }
                "plusrecip" => VariationKind::PlusRecip {
                    re: number(c, "plusrecip_ar", 4.0)?,
                    im: number(c, "plusrecip_ai", 0.0)?,
                },
                "prepost_circlize" => {
                    let integer = |key, default| -> Result<i32, String> {
                        let raw = number(c, key, default)?;
                        Ok((raw.abs() + 0.5).copysign(raw) as i32)
                    };
                    VariationKind::PrePostCirclize {
                        sides: f64::from(integer("prepost_circlize_n", 4.0)?.clamp(3, 50)),
                        rotation: match c.attribute("prepost_circlize_rotation") {
                            Some(v) => {
                                finite(v, "prepost_circlize_rotation")? * std::f64::consts::PI
                                    / 180.0
                            }
                            None => std::f64::consts::FRAC_PI_4,
                        },
                        reverse: integer("prepost_circlize_reverse", 0.0)? > 0,
                    }
                }
                "modulus" => VariationKind::Modulus {
                    limits: [number(c, "modulus_x", 0.2)?, number(c, "modulus_y", 0.5)?],
                },
                "prepost_mobius" => VariationKind::PrePostMobius {
                    coeffs: [
                        number(c, "prepost_mobius_re_a", 1.0)?,
                        number(c, "prepost_mobius_im_a", 0.0)?,
                        number(c, "prepost_mobius_re_b", 0.0)?,
                        number(c, "prepost_mobius_im_b", 0.0)?,
                        number(c, "prepost_mobius_re_c", 0.0)?,
                        number(c, "prepost_mobius_im_c", 0.0)?,
                        number(c, "prepost_mobius_re_d", 1.0)?,
                        number(c, "prepost_mobius_im_d", 0.0)?,
                    ],
                },
                "post_spherical" => VariationKind::PostSpherical,
                "inflateZ_1" => VariationKind::PostInflateZ,
                "post_point_symmetry_wf" => {
                    let raw_order = number(c, "post_point_symmetry_wf_order", 3.0)?;
                    let ftoi = if raw_order > 0.0 {
                        (raw_order + 0.5) as i64
                    } else if raw_order < 0.0 {
                        -((raw_order.abs() + 0.5) as i64)
                    } else {
                        0
                    };
                    if ftoi > 1024 {
                        return Err("unsupported post_point_symmetry_wf order".into());
                    }
                    VariationKind::PostPointSymmetry {
                        centre: [
                            number(c, "post_point_symmetry_wf_centre_x", 0.25)?,
                            number(c, "post_point_symmetry_wf_centre_y", 0.5)?,
                        ],
                        order: ftoi.max(1) as usize,
                        colorshift: number(c, "post_point_symmetry_wf_colorshift", 0.0)?,
                    }
                }
                "blob3D" => VariationKind::Blob3D {
                    low: number(c, "blob3D_low", 0.3)?,
                    high: number(c, "blob3D_high", 1.2)?,
                    waves: number(c, "blob3D_waves", 6.0)?,
                },
                "extrude" => VariationKind::Extrude {
                    root_face: number(c, "extrude_root_face", 0.5)?,
                },
                "flower_db" => VariationKind::FlowerDb {
                    petals: number(c, "flower_db_petals", 6.0)?,
                    petal_split: number(c, "flower_db_petal_split", 0.0)?,
                    petal_spread: number(c, "flower_db_petal_spread", 1.0)?,
                    stem_thickness: number(c, "flower_db_stem_thickness", 1.0)?,
                    stem_length: number(c, "flower_db_stem_length", 0.0)?,
                    petal_fold_strength: number(c, "flower_db_petal_fold_strength", 0.0)?,
                    petal_fold_radius: number(c, "flower_db_petal_fold_radius", 1.0)?,
                },
                "glynnSim2" => {
                    let radius = number(c, "glynnSim2_radius", 1.0)?;
                    let thickness = number(c, "glynnSim2_thickness", 0.1)?.clamp(0.0, 1.0);
                    let contrast = number(c, "glynnSim2_contrast", 0.5)?.clamp(0.0, 1.0);
                    let pow = number(c, "glynnSim2_pow", 1.5)?;
                    let phi1 = number(c, "glynnSim2_phi1", 110.0)?;
                    let phi2 = number(c, "glynnSim2_phi2", 150.0)?;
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
                }
                "lazyjess" => {
                    let ftoi = |val: f64| -> i32 {
                        if val > 0.0 {
                            (val + 0.5) as i32
                        } else if val < 0.0 {
                            (0.0 - (val.abs() + 0.5)) as i32
                        } else {
                            0
                        }
                    };
                    let n = ftoi(number(c, "lazyjess_n", 4.0)?).max(2);
                    let spin = number(c, "lazyjess_spin", std::f64::consts::PI)?;
                    let space = number(c, "lazyjess_space", 0.0)?;
                    let corner = ftoi(number(c, "lazyjess_corner", 1.0)?);
                    let vertex = std::f64::consts::PI * f64::from(n.wrapping_sub(2))
                        / f64::from(2i32.wrapping_mul(n));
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
                }
                name @ ("fract_julia_wf" | "fract_dragon_wf" | "fract_pearls_wf") => {
                    let ftoi = |val: f64| -> i32 {
                        if val > 0.0 {
                            (val + 0.5) as i32
                        } else if val < 0.0 {
                            (0.0 - (val.abs() + 0.5)) as i32
                        } else {
                            0
                        }
                    };
                    let param = |suffix, default| number(c, &format!("{name}_{suffix}"), default);
                    let buddhabrot_mode = ftoi(param("buddhabrot_mode", 0.0)?);
                    if buddhabrot_mode > 0 {
                        return Err(format!("unsupported {name} buddhabrot_mode"));
                    }
                    let _buddhabrot_min_iter = ftoi(param("buddhabrot_min_iter", 7.0)?);
                    let (kind, work_factor, defs) = match name {
                        "fract_julia_wf" => {
                            let power = ftoi(param("power", 2.0)?).max(2);
                            if power > 16 {
                                return Err("unsupported fract_julia_wf power".into());
                            }
                            (
                                EscapeFractKind::Julia {
                                    power,
                                    xseed: param("xseed", 0.35)?,
                                    yseed: param("yseed", 0.09)?,
                                },
                                power,
                                (-1.0, 1.0, -1.2, 1.2, 4.0, 3.8, 0.0),
                            )
                        }
                        "fract_dragon_wf" => (
                            EscapeFractKind::Dragon {
                                xseed: param("xseed", 1.4)?,
                                yseed: param("yseed", 0.85)?,
                            },
                            1,
                            (-0.25, 1.2, -0.75, 0.75, 4.0, 5.0, -0.5),
                        ),
                        _ => (
                            EscapeFractKind::Pearls {
                                xseed: param("xseed", 0.0)?,
                                yseed: param("yseed", -0.31)?,
                            },
                            1,
                            (-2.0, 2.0, -2.0, 2.0, 1.0, 2.45, 0.0),
                        ),
                    };
                    let max_iter = ftoi(param("max_iter", 100.0)?);
                    if !(1..=1_000).contains(&max_iter) {
                        return Err(format!("unsupported {name} max_iter"));
                    }
                    let max_clip_iter = ftoi(param("max_clip_iter", 3.0)?);
                    if !(0..=64).contains(&max_clip_iter) {
                        return Err(format!("unsupported {name} max_clip_iter"));
                    }
                    if i64::from(work_factor)
                        * i64::from(max_iter)
                        * i64::from(max_clip_iter.max(1))
                        > 100_000
                    {
                        return Err(format!("unsupported {name} iteration budget"));
                    }
                    VariationKind::EscapeFract(EscapeFract {
                        kind,
                        max_iter,
                        xmin: param("xmin", defs.0)?,
                        xmax: param("xmax", defs.1)?,
                        ymin: param("ymin", defs.2)?,
                        ymax: param("ymax", defs.3)?,
                        direct_color: ftoi(param("direct_color", 1.0)?),
                        scalez: param("scalez", 1.0)?,
                        clip_iter_min: ftoi(param("clip_iter_min", defs.4)?),
                        clip_iter_max: ftoi(param("clip_iter_max", -5.0)?),
                        max_clip_iter,
                        scale: param("scale", defs.5)?,
                        offsetx: param("offsetx", defs.6)?,
                        offsety: param("offsety", 0.0)?,
                        offsetz: param("offsetz", 0.0)?,
                        z_fill: param("z_fill", 0.0)?.clamp(0.0, 1.0),
                        z_logscale: ftoi(param("z_logscale", 0.0)?).clamp(0, 1),
                        color_only: ftoi(param("color_only", 0.0)?).clamp(0, 1),
                    })
                }
                "hypertile3D2" => {
                    let ftoi = |val: f64| -> i32 {
                        if val > 0.0 {
                            (val + 0.5) as i32
                        } else if val < 0.0 {
                            (0.0 - (val.abs() + 0.5)) as i32
                        } else {
                            0
                        }
                    };
                    let p = ftoi(number(c, "hypertile3D2_p", 3.0)?).max(3);
                    let q = ftoi(number(c, "hypertile3D2_q", 7.0)?).max(3);
                    let pa = 2.0 * std::f64::consts::PI / f64::from(p);
                    let qa = 2.0 * std::f64::consts::PI / f64::from(q);
                    let cos_pa = crate::fast_sin::cos(pa);
                    let cos_qa = crate::fast_sin::cos(qa);
                    let r = -(cos_pa - 1.0) / (cos_pa + cos_qa);
                    let cx = if r > 0.0 {
                        1.0 / crate::fast_sqrt::sqrt(1.0 + r)
                    } else {
                        1.0
                    };
                    let c2 = cx * cx;
                    VariationKind::Hypertile3D2 {
                        pa,
                        cx,
                        c2,
                        c2x: 2.0 * cx,
                        s2x: 1.0 + c2,
                        s2y: 1.0 - c2,
                        s2z: 1.0 - c2,
                    }
                }
                "poincare3D" => {
                    let r = number(c, "poincare3D_r", 0.0)?;
                    let a = number(c, "poincare3D_a", 0.0)?;
                    let b = number(c, "poincare3D_b", 0.0)?;
                    let a_half = a * std::f64::consts::FRAC_PI_2;
                    let b_half = b * std::f64::consts::FRAC_PI_2;
                    let cx = -r * crate::fast_sin::cos(a_half) * crate::fast_sin::cos(b_half);
                    let cy = r * crate::fast_sin::sin(a_half) * crate::fast_sin::cos(b_half);
                    let cz = -r * crate::fast_sin::sin(b_half);
                    let cx2 = cx * cx;
                    let cy2 = cy * cy;
                    let cz2 = cz * cz;
                    VariationKind::Poincare3D {
                        cx,
                        cy,
                        cz,
                        c2: cx2 + cy2 + cz2,
                        c2x: 2.0 * cx,
                        c2y: 2.0 * cy,
                        c2z: 2.0 * cz,
                        s2x: cx2 - cy2 - cz2 + 1.0,
                        s2y: cy2 - cx2 - cz2 + 1.0,
                        s2z: cz2 - cy2 - cx2 + 1.0,
                    }
                }
                "ovoid3d" => VariationKind::Ovoid3D {
                    x: number(c, "ovoid3d_x", 0.92)?,
                    y: number(c, "ovoid3d_y", 0.92)?,
                    z: number(c, "ovoid3d_z", 0.92)?,
                },
                "taurus" => VariationKind::Taurus {
                    r: number(c, "taurus_r", 3.0)?,
                    n: number(c, "taurus_n", 5.0)?,
                    inv: number(c, "taurus_inv", 1.5)?,
                    sor: number(c, "taurus_sor", 1.0)?,
                },
                "bubbleT3D" => {
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let mut number_of_stripes =
                        ftoi(number(c, "bubbleT3D_number_of_stripes", 0.0)?);
                    if number_of_stripes < 0 {
                        number_of_stripes = 0;
                    }
                    if number_of_stripes > 256 {
                        return Err("unsupported bubbleT3D_number_of_stripes".into());
                    }
                    let mut ratio_of_stripes =
                        number(c, "bubbleT3D_ratio_of_stripes", 1.0)?.clamp(0.0, 2.0);
                    let mut angle_of_hole = number(c, "bubbleT3D_angle_of_hole", 0.0)?;
                    let exponent_z = number(c, "bubbleT3D_exponent_z", 1.0)?;
                    let symmetry_z = ftoi(number(c, "bubbleT3D_symmetry_z", 0.0)?);
                    let modus_blur = ftoi(number(c, "bubbleT3D_modus_blur", 0.0)?);
                    let (ang_strip1, ang_strip2, s, c_val) = if number_of_stripes != 0 {
                        let ang_strip = std::f64::consts::PI / f64::from(number_of_stripes);
                        let ang_strip2 = 2.0 * ang_strip;
                        let s = crate::fast_sin::sin(ang_strip);
                        let c_val = crate::fast_sin::cos(ang_strip);
                        ratio_of_stripes = ratio_of_stripes.clamp(0.01, 1.99);
                        (ratio_of_stripes * ang_strip, ang_strip2, s, c_val)
                    } else {
                        (0.0, 0.0, 0.0, 0.0)
                    };
                    if symmetry_z == 1 {
                        if angle_of_hole < 0.0 {
                            angle_of_hole = angle_of_hole.abs();
                        }
                        if angle_of_hole > 179.9 {
                            angle_of_hole = 179.9;
                        }
                    }
                    let (inv_hole, angle_of_hole) = if angle_of_hole < 0.0 {
                        let a = angle_of_hole.abs();
                        (true, (a / 360.0 * std::f64::consts::TAU) / 2.0)
                    } else {
                        (
                            false,
                            std::f64::consts::PI
                                - (angle_of_hole / 360.0 * std::f64::consts::TAU) / 2.0,
                        )
                    };
                    let ang_hole_comp = std::f64::consts::PI - angle_of_hole;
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
                        c: c_val,
                    }
                }
                "brownian_js" => {
                    if c.attribute("brownian_js_seed").is_none() {
                        return Err(
                            "brownian_js requires an explicit nonzero brownian_js_seed".into()
                        );
                    }
                    let seed = number(c, "brownian_js_seed", 0.0)? as i32;
                    if seed == 0 {
                        return Err(
                            "brownian_js requires an explicit nonzero brownian_js_seed".into()
                        );
                    }
                    let raw_level = number(c, "brownian_js_level", 10.0)?;
                    let level = ((raw_level.abs() + 0.5).copysign(raw_level) as i32).clamp(1, 15);
                    let variation = number(c, "brownian_js_variation", 3.0)?;
                    let line_thickness = number(c, "brownian_js_line_thickness", 0.5)? / 100.0;
                    let show_lines = number(c, "brownian_js_show_lines", 1.0)?;
                    let show_points = number(c, "brownian_js_show_points", 0.0)?;
                    let point_thickness = number(c, "brownian_js_point_thickness", 3.0)? / 100.0;
                    let show_sum = show_lines + show_points;
                    let line_fraction = show_lines / show_sum;
                    let point_fraction = show_points / show_sum;
                    VariationKind::BrownianJs {
                        level,
                        variation,
                        seed,
                        line_thickness,
                        point_thickness,
                        line_threshold: line_fraction,
                        point_threshold: line_fraction + point_fraction,
                    }
                }
                "obj_mesh_wf" => {
                    if let Some(raw) = c.attribute("obj_mesh_wf_obj_filename") {
                        if !raw.is_empty() {
                            return Err("unsupported non-empty obj_mesh_wf_obj_filename".into());
                        }
                    }
                    if let Some(raw) = c.attribute("obj_mesh_wf_colormap_filename") {
                        if !raw.is_empty() {
                            return Err(
                                "unsupported non-empty obj_mesh_wf_colormap_filename".into()
                            );
                        }
                    }
                    if let Some(raw) = c.attribute("obj_mesh_wf_displ_map_filename") {
                        if !raw.is_empty() {
                            return Err(
                                "unsupported non-empty obj_mesh_wf_displ_map_filename".into()
                            );
                        }
                    }
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let receive_only =
                        ftoi(number(c, "obj_mesh_wf_receive_only_shadows", 0.0)?).clamp(0, 1);
                    if receive_only != 0 {
                        return Err("unsupported obj_mesh_wf_receive_only_shadows".into());
                    }
                    let _ = ftoi(number(c, "obj_mesh_wf_subdiv_level", 0.0)?).clamp(0, 6);
                    let _ = ftoi(number(c, "obj_mesh_wf_subdiv_smooth_passes", 12.0)?).clamp(0, 24);
                    let _ = number(c, "obj_mesh_wf_subdiv_smooth_lambda", 0.42)?;
                    let _ = number(c, "obj_mesh_wf_subdiv_smooth_mu", -0.45)?;
                    let _ = ftoi(number(c, "obj_mesh_wf_blend_colormap", 0.0)?).clamp(0, 1);
                    let _ = number(c, "obj_mesh_wf_displ_amount", 0.0)?;
                    let _ = ftoi(number(c, "obj_mesh_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                    VariationKind::ObjMeshWf {
                        scale: [
                            number(c, "obj_mesh_wf_scale_x", 1.0)?,
                            number(c, "obj_mesh_wf_scale_y", 1.0)?,
                            number(c, "obj_mesh_wf_scale_z", 1.0)?,
                        ],
                        offset: [
                            number(c, "obj_mesh_wf_offset_x", 0.0)?,
                            number(c, "obj_mesh_wf_offset_y", 0.0)?,
                            number(c, "obj_mesh_wf_offset_z", 0.0)?,
                        ],
                    }
                }
                "obj_mesh_primitive_wf" => {
                    if let Some(raw) = c.attribute("obj_mesh_primitive_wf_colormap_filename") {
                        if !raw.is_empty() {
                            return Err(
                                "unsupported non-empty obj_mesh_primitive_wf_colormap_filename"
                                    .into(),
                            );
                        }
                    }
                    if let Some(raw) = c.attribute("obj_mesh_primitive_wf_displ_map_filename") {
                        if !raw.is_empty() {
                            return Err(
                                "unsupported non-empty obj_mesh_primitive_wf_displ_map_filename"
                                    .into(),
                            );
                        }
                    }
                    if let Some(raw) = c.attribute("obj_mesh_primitive_wf_primitive_reference") {
                        if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(
                                "invalid obj_mesh_primitive_wf_primitive_reference hex".into()
                            );
                        }
                    }
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let receive_only = ftoi(number(
                        c,
                        "obj_mesh_primitive_wf_receive_only_shadows",
                        0.0,
                    )?)
                    .clamp(0, 1);
                    if receive_only != 0 {
                        return Err("unsupported obj_mesh_primitive_wf_receive_only_shadows".into());
                    }
                    let primitive = ftoi(number(c, "obj_mesh_primitive_wf_primitive", 0.0)?);
                    let subdiv_level =
                        ftoi(number(c, "obj_mesh_primitive_wf_subdiv_level", 0.0)?).clamp(0, 6);
                    let subdiv_smooth_passes = ftoi(number(
                        c,
                        "obj_mesh_primitive_wf_subdiv_smooth_passes",
                        12.0,
                    )?)
                    .clamp(0, 24);
                    let subdiv_smooth_lambda =
                        number(c, "obj_mesh_primitive_wf_subdiv_smooth_lambda", 0.42)?;
                    let subdiv_smooth_mu =
                        number(c, "obj_mesh_primitive_wf_subdiv_smooth_mu", -0.45)?;
                    let _ =
                        ftoi(number(c, "obj_mesh_primitive_wf_blend_colormap", 0.0)?).clamp(0, 1);
                    let _ = number(c, "obj_mesh_primitive_wf_displ_amount", 0.0)?;
                    let _ =
                        ftoi(number(c, "obj_mesh_primitive_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                    if let Some(raw_faces) = crate::obj_mesh::primitive_raw_face_count(primitive)? {
                        if subdiv_level > 0 {
                            let factor = 1_usize << (2 * subdiv_level as u32);
                            if raw_faces
                                .checked_mul(factor)
                                .is_none_or(|n| n > crate::obj_mesh::MAX_SUBDIV_FACES)
                            {
                                return Err(
                                    "unsupported obj_mesh_primitive_wf subdivided face budget"
                                        .into(),
                                );
                            }
                        }
                    }
                    VariationKind::ObjMeshPrimitiveWf {
                        primitive,
                        scale: [
                            number(c, "obj_mesh_primitive_wf_scale_x", 1.0)?,
                            number(c, "obj_mesh_primitive_wf_scale_y", 1.0)?,
                            number(c, "obj_mesh_primitive_wf_scale_z", 1.0)?,
                        ],
                        offset: [
                            number(c, "obj_mesh_primitive_wf_offset_x", 0.0)?,
                            number(c, "obj_mesh_primitive_wf_offset_y", 0.0)?,
                            number(c, "obj_mesh_primitive_wf_offset_z", 0.0)?,
                        ],
                        subdiv_level,
                        subdiv_smooth_passes,
                        subdiv_smooth_lambda,
                        subdiv_smooth_mu,
                    }
                }
                "parplot2d_wf" => {
                    let validate_hex = |attr_name: &str| -> Result<Option<&str>, String> {
                        let Some(raw) = c.attribute(attr_name) else {
                            return Ok(None);
                        };
                        if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(format!("invalid {attr_name} hex"));
                        }
                        Ok(Some(raw))
                    };
                    let decode_hex_formula =
                        |raw: &str, attr_name: &str| -> Result<String, String> {
                            if raw.len() / 2 > crate::formula::MAX_FORMULA_BYTES {
                                return Err("plot formula exceeds maximum length".into());
                            }
                            let mut out = Vec::with_capacity(raw.len() / 2);
                            for chunk in raw.as_bytes().as_chunks::<2>().0 {
                                let hex_val = |b: u8| match b {
                                    b'0'..=b'9' => b - b'0',
                                    b'a'..=b'f' => b - b'a' + 10,
                                    b'A'..=b'F' => b - b'A' + 10,
                                    _ => unreachable!(),
                                };
                                out.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
                            }
                            String::from_utf8(out).map_err(|_| format!("non-UTF-8 {attr_name}"))
                        };
                    // AbstractFlameReader hex-decodes all resources before applying parameters,
                    // without requiring UTF-8 for discarded or read-only resources.
                    let xml_x_hex = validate_hex("parplot2d_wf_xformula")?;
                    let xml_y_hex = validate_hex("parplot2d_wf_yformula")?;
                    let xml_z_hex = validate_hex("parplot2d_wf_zformula")?;
                    if let Some(cmap) = validate_hex("parplot2d_wf_colormap_filename")? {
                        if !cmap.is_empty() {
                            return Err(
                                "unsupported non-empty parplot2d_wf_colormap_filename".into()
                            );
                        }
                    }
                    if let Some(dmap) = validate_hex("parplot2d_wf_displ_map_filename")? {
                        if !dmap.is_empty() {
                            return Err(
                                "unsupported non-empty parplot2d_wf_displ_map_filename".into()
                            );
                        }
                    }
                    let _ = validate_hex("parplot2d_wf_preset_id_reference")?;
                    if let Some(raw) = c.attribute("parplot2d_wf_use_preset") {
                        let _ = finite(raw, "parplot2d_wf_use_preset")?;
                    }
                    let opt_number = |name: &str| -> Result<Option<f64>, String> {
                        c.attribute(name).map(|raw| finite(raw, name)).transpose()
                    };
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let preset_id = opt_number("parplot2d_wf_preset_id")?.map(ftoi);
                    let xml_umin = opt_number("parplot2d_wf_umin")?;
                    let xml_umax = opt_number("parplot2d_wf_umax")?;
                    let xml_vmin = opt_number("parplot2d_wf_vmin")?;
                    let xml_vmax = opt_number("parplot2d_wf_vmax")?;
                    let xml_params = [
                        opt_number("parplot2d_wf_param_a")?,
                        opt_number("parplot2d_wf_param_b")?,
                        opt_number("parplot2d_wf_param_c")?,
                        opt_number("parplot2d_wf_param_d")?,
                        opt_number("parplot2d_wf_param_e")?,
                        opt_number("parplot2d_wf_param_f")?,
                    ];
                    let compile_or_zero = |src: &str| {
                        crate::formula::CompiledFormula::compile(
                            if src.is_empty() { "0.0" } else { src },
                            "u",
                            "v",
                        )
                    };
                    let (fx, fy, fz, mut umin, mut umax, mut vmin, mut vmax, params) = if let Some(
                        pid,
                    ) =
                        preset_id.filter(|&id| id >= 0)
                    {
                        // setParameter("preset_id") runs after resources and resets formulas,
                        // bounds, and params to the preset before later XML params override.
                        let preset = crate::formula::parplot2d_preset(pid);
                        let fx = compile_or_zero(preset.xformula)?;
                        let fy = compile_or_zero(preset.yformula)?;
                        let fz = compile_or_zero(preset.zformula)?;
                        let mut params = preset.params;
                        for (dst, src) in params.iter_mut().zip(xml_params) {
                            if let Some(v) = src {
                                *dst = v;
                            }
                        }
                        (
                            fx,
                            fy,
                            fz,
                            xml_umin.unwrap_or(preset.umin),
                            xml_umax.unwrap_or(preset.umax),
                            xml_vmin.unwrap_or(preset.vmin),
                            xml_vmax.unwrap_or(preset.vmax),
                            params,
                        )
                    } else {
                        // Without preset_id >= 0, JWildfire's constructor seeds a random preset;
                        // require explicit formulas, bounds, and any referenced param_a..f.
                        let (Some(hx), Some(hy), Some(hz)) = (xml_x_hex, xml_y_hex, xml_z_hex)
                        else {
                            return Err(
                                "parplot2d_wf without preset_id requires explicit formulas".into(),
                            );
                        };
                        let (Some(umin), Some(umax), Some(vmin), Some(vmax)) =
                            (xml_umin, xml_umax, xml_vmin, xml_vmax)
                        else {
                            return Err(
                                "parplot2d_wf without preset_id requires explicit u/v bounds"
                                    .into(),
                            );
                        };
                        let sx = decode_hex_formula(hx, "parplot2d_wf_xformula")?;
                        let sy = decode_hex_formula(hy, "parplot2d_wf_yformula")?;
                        let sz = decode_hex_formula(hz, "parplot2d_wf_zformula")?;
                        let fx = compile_or_zero(&sx)?;
                        let fy = compile_or_zero(&sy)?;
                        let fz = compile_or_zero(&sz)?;
                        let used = fx.used_params | fy.used_params | fz.used_params;
                        let mut params = [0.0; 6];
                        for (i, dst) in params.iter_mut().enumerate() {
                            if let Some(v) = xml_params[i] {
                                *dst = v;
                            } else if (used & (1 << i)) != 0 {
                                return Err(
                                        "parplot2d_wf without preset_id requires explicit referenced params"
                                            .into(),
                                    );
                            }
                        }
                        (fx, fy, fz, umin, umax, vmin, vmax, params)
                    };
                    if umin > umax {
                        std::mem::swap(&mut umin, &mut umax);
                    }
                    if vmin > vmax {
                        std::mem::swap(&mut vmin, &mut vmax);
                    }
                    let direct_color = ftoi(number(c, "parplot2d_wf_direct_color", 1.0)?);
                    let color_mode = ftoi(number(c, "parplot2d_wf_color_mode", 3.0)?);
                    let solid = ftoi(number(c, "parplot2d_wf_solid", 1.0)?);
                    let _ = ftoi(number(c, "parplot2d_wf_blend_colormap", 0.0)?).clamp(0, 1);
                    let _ = number(c, "parplot2d_wf_displ_amount", 0.0)?;
                    let _ = ftoi(number(c, "parplot2d_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                    let x_formula = plot_formulas.len();
                    plot_formulas.push(fx);
                    let y_formula = plot_formulas.len();
                    plot_formulas.push(fy);
                    let z_formula = plot_formulas.len();
                    plot_formulas.push(fz);
                    VariationKind::ParPlot2dWf {
                        x_formula,
                        y_formula,
                        z_formula,
                        umin,
                        du: umax - umin,
                        vmin,
                        dv: vmax - vmin,
                        params,
                        direct_color,
                        color_mode,
                        solid,
                    }
                }
                "polarplot3d_wf" => {
                    let validate_hex = |attr_name: &str| -> Result<Option<&str>, String> {
                        let Some(raw) = c.attribute(attr_name) else {
                            return Ok(None);
                        };
                        if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(format!("invalid {attr_name} hex"));
                        }
                        Ok(Some(raw))
                    };
                    let decode_hex_formula =
                        |raw: &str, attr_name: &str| -> Result<String, String> {
                            if raw.len() / 2 > crate::formula::MAX_FORMULA_BYTES {
                                return Err("plot formula exceeds maximum length".into());
                            }
                            let mut out = Vec::with_capacity(raw.len() / 2);
                            for chunk in raw.as_bytes().as_chunks::<2>().0 {
                                let hex_val = |b: u8| match b {
                                    b'0'..=b'9' => b - b'0',
                                    b'a'..=b'f' => b - b'a' + 10,
                                    b'A'..=b'F' => b - b'A' + 10,
                                    _ => unreachable!(),
                                };
                                out.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
                            }
                            String::from_utf8(out).map_err(|_| format!("non-UTF-8 {attr_name}"))
                        };
                    let xml_formula_hex = validate_hex("polarplot3d_wf_formula")?;
                    if let Some(cmap) = validate_hex("polarplot3d_wf_colormap_filename")? {
                        if !cmap.is_empty() {
                            return Err(
                                "unsupported non-empty polarplot3d_wf_colormap_filename".into()
                            );
                        }
                    }
                    if let Some(dmap) = validate_hex("polarplot3d_wf_displ_map_filename")? {
                        if !dmap.is_empty() {
                            return Err(
                                "unsupported non-empty polarplot3d_wf_displ_map_filename".into()
                            );
                        }
                    }
                    let opt_number = |name: &str| -> Result<Option<f64>, String> {
                        c.attribute(name).map(|raw| finite(raw, name)).transpose()
                    };
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let preset_id = opt_number("polarplot3d_wf_preset_id")?.map(ftoi);
                    let xml_tmin = opt_number("polarplot3d_wf_tmin")?;
                    let xml_tmax = opt_number("polarplot3d_wf_tmax")?;
                    let xml_umin = opt_number("polarplot3d_wf_umin")?;
                    let xml_umax = opt_number("polarplot3d_wf_umax")?;
                    let xml_cyl = opt_number("polarplot3d_wf_cylindrical")?.map(ftoi);
                    let xml_params = [
                        opt_number("polarplot3d_wf_param_a")?,
                        opt_number("polarplot3d_wf_param_b")?,
                        opt_number("polarplot3d_wf_param_c")?,
                        opt_number("polarplot3d_wf_param_d")?,
                        opt_number("polarplot3d_wf_param_e")?,
                        opt_number("polarplot3d_wf_param_f")?,
                    ];
                    let (compiled, mut tmin, mut tmax, mut umin, mut umax, cylindrical, params) =
                        if let Some(pid) = preset_id.filter(|&id| id >= 0) {
                            let preset = crate::formula::polarplot3d_preset(pid);
                            let compiled = if preset.formula.is_empty() {
                                None
                            } else {
                                Some(crate::formula::CompiledFormula::compile(
                                    preset.formula,
                                    "t",
                                    "u",
                                )?)
                            };
                            let mut params = preset.params;
                            for (dst, src) in params.iter_mut().zip(xml_params) {
                                if let Some(v) = src {
                                    *dst = v;
                                }
                            }
                            (
                                compiled,
                                xml_tmin.unwrap_or(preset.tmin),
                                xml_tmax.unwrap_or(preset.tmax),
                                xml_umin.unwrap_or(preset.umin),
                                xml_umax.unwrap_or(preset.umax),
                                xml_cyl.unwrap_or(preset.cylindrical),
                                params,
                            )
                        } else {
                            let Some(hf) = xml_formula_hex else {
                                return Err(
                                    "polarplot3d_wf without preset_id requires explicit formula"
                                        .into(),
                                );
                            };
                            let (Some(tmin), Some(tmax), Some(umin), Some(umax), Some(cyl)) =
                                (xml_tmin, xml_tmax, xml_umin, xml_umax, xml_cyl)
                            else {
                                return Err(
                                    "polarplot3d_wf without preset_id requires explicit bounds and cylindrical"
                                        .into(),
                                );
                            };
                            let src = decode_hex_formula(hf, "polarplot3d_wf_formula")?;
                            let compiled = if src.is_empty() {
                                None
                            } else {
                                Some(crate::formula::CompiledFormula::compile(&src, "t", "u")?)
                            };
                            let used = compiled.as_ref().map_or(0, |f| f.used_params);
                            let mut params = [0.0; 6];
                            for (i, dst) in params.iter_mut().enumerate() {
                                if let Some(v) = xml_params[i] {
                                    *dst = v;
                                } else if (used & (1 << i)) != 0 {
                                    return Err(
                                        "polarplot3d_wf without preset_id requires explicit referenced params"
                                            .into(),
                                    );
                                }
                            }
                            (compiled, tmin, tmax, umin, umax, cyl, params)
                        };
                    let mut rmin = number(c, "polarplot3d_wf_rmin", -2.0)?;
                    let mut rmax = number(c, "polarplot3d_wf_rmax", 2.0)?;
                    if tmin > tmax {
                        std::mem::swap(&mut tmin, &mut tmax);
                    }
                    if umin > umax {
                        std::mem::swap(&mut umin, &mut umax);
                    }
                    if rmin > rmax {
                        std::mem::swap(&mut rmin, &mut rmax);
                    }
                    let direct_color = ftoi(number(c, "polarplot3d_wf_direct_color", 1.0)?);
                    let color_mode = ftoi(number(c, "polarplot3d_wf_color_mode", 2.0)?);
                    let _ = ftoi(number(c, "polarplot3d_wf_blend_colormap", 0.0)?).clamp(0, 1);
                    let _ = number(c, "polarplot3d_wf_displ_amount", 0.0)?;
                    let _ = ftoi(number(c, "polarplot3d_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                    let formula = compiled.map(|f| {
                        let idx = plot_formulas.len();
                        plot_formulas.push(f);
                        idx
                    });
                    VariationKind::PolarPlot3dWf {
                        formula,
                        tmin,
                        dt: tmax - tmin,
                        umin,
                        du: umax - umin,
                        rmin,
                        dr: rmax - rmin,
                        cylindrical,
                        params,
                        direct_color,
                        color_mode,
                    }
                }
                "yplot3d_wf" => {
                    let validate_hex = |attr_name: &str| -> Result<Option<&str>, String> {
                        let Some(raw) = c.attribute(attr_name) else {
                            return Ok(None);
                        };
                        if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(format!("invalid {attr_name} hex"));
                        }
                        Ok(Some(raw))
                    };
                    let decode_hex_formula =
                        |raw: &str, attr_name: &str| -> Result<String, String> {
                            if raw.len() / 2 > crate::formula::MAX_FORMULA_BYTES {
                                return Err("plot formula exceeds maximum length".into());
                            }
                            let mut out = Vec::with_capacity(raw.len() / 2);
                            for chunk in raw.as_bytes().as_chunks::<2>().0 {
                                let hex_val = |b: u8| match b {
                                    b'0'..=b'9' => b - b'0',
                                    b'a'..=b'f' => b - b'a' + 10,
                                    b'A'..=b'F' => b - b'A' + 10,
                                    _ => unreachable!(),
                                };
                                out.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
                            }
                            String::from_utf8(out).map_err(|_| format!("non-UTF-8 {attr_name}"))
                        };
                    let xml_formula_hex = validate_hex("yplot3d_wf_formula")?;
                    if let Some(cmap) = validate_hex("yplot3d_wf_colormap_filename")? {
                        if !cmap.is_empty() {
                            return Err("unsupported non-empty yplot3d_wf_colormap_filename".into());
                        }
                    }
                    if let Some(dmap) = validate_hex("yplot3d_wf_displ_map_filename")? {
                        if !dmap.is_empty() {
                            return Err(
                                "unsupported non-empty yplot3d_wf_displ_map_filename".into()
                            );
                        }
                    }
                    let _ = validate_hex("yplot3d_wf_preset_id_reference")?;
                    let opt_number = |name: &str| -> Result<Option<f64>, String> {
                        c.attribute(name).map(|raw| finite(raw, name)).transpose()
                    };
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let preset_id = opt_number("yplot3d_wf_preset_id")?.map(ftoi);
                    let xml_xmin = opt_number("yplot3d_wf_xmin")?;
                    let xml_xmax = opt_number("yplot3d_wf_xmax")?;
                    let xml_ymin = opt_number("yplot3d_wf_ymin")?;
                    let xml_ymax = opt_number("yplot3d_wf_ymax")?;
                    let xml_params = [
                        opt_number("yplot3d_wf_param_a")?,
                        opt_number("yplot3d_wf_param_b")?,
                        opt_number("yplot3d_wf_param_c")?,
                        opt_number("yplot3d_wf_param_d")?,
                        opt_number("yplot3d_wf_param_e")?,
                        opt_number("yplot3d_wf_param_f")?,
                    ];
                    let (compiled, mut xmin, mut xmax, mut ymin, mut ymax, params) = if let Some(
                        pid,
                    ) =
                        preset_id.filter(|&id| id >= 0)
                    {
                        let preset = crate::formula::yplot3d_preset(pid);
                        let compiled = if preset.formula.is_empty() {
                            None
                        } else {
                            Some(crate::formula::CompiledFormula::compile(
                                preset.formula,
                                "x",
                                "z",
                            )?)
                        };
                        let mut params = preset.params;
                        for (dst, src) in params.iter_mut().zip(xml_params) {
                            if let Some(v) = src {
                                *dst = v;
                            }
                        }
                        (
                            compiled,
                            xml_xmin.unwrap_or(preset.xmin),
                            xml_xmax.unwrap_or(preset.xmax),
                            xml_ymin.unwrap_or(preset.ymin),
                            xml_ymax.unwrap_or(preset.ymax),
                            params,
                        )
                    } else {
                        let Some(hf) = xml_formula_hex else {
                            return Err(
                                "yplot3d_wf without preset_id requires explicit formula".into()
                            );
                        };
                        let (Some(xmin), Some(xmax), Some(ymin), Some(ymax)) =
                            (xml_xmin, xml_xmax, xml_ymin, xml_ymax)
                        else {
                            return Err(
                                "yplot3d_wf without preset_id requires explicit x/y bounds".into(),
                            );
                        };
                        let src = decode_hex_formula(hf, "yplot3d_wf_formula")?;
                        let compiled = if src.is_empty() {
                            None
                        } else {
                            Some(crate::formula::CompiledFormula::compile(&src, "x", "z")?)
                        };
                        let used = compiled.as_ref().map_or(0, |f| f.used_params);
                        let mut params = [0.0; 6];
                        for (i, dst) in params.iter_mut().enumerate() {
                            if let Some(v) = xml_params[i] {
                                *dst = v;
                            } else if (used & (1 << i)) != 0 {
                                return Err(
                                        "yplot3d_wf without preset_id requires explicit referenced params"
                                            .into(),
                                    );
                            }
                        }
                        (compiled, xmin, xmax, ymin, ymax, params)
                    };
                    let mut zmin = number(c, "yplot3d_wf_zmin", -2.0)?;
                    let mut zmax = number(c, "yplot3d_wf_zmax", 2.0)?;
                    if xmin > xmax {
                        std::mem::swap(&mut xmin, &mut xmax);
                    }
                    if ymin > ymax {
                        std::mem::swap(&mut ymin, &mut ymax);
                    }
                    if zmin > zmax {
                        std::mem::swap(&mut zmin, &mut zmax);
                    }
                    let direct_color = ftoi(number(c, "yplot3d_wf_direct_color", 1.0)?);
                    let color_mode = ftoi(number(c, "yplot3d_wf_color_mode", 3.0)?);
                    let _ = ftoi(number(c, "yplot3d_wf_blend_colormap", 0.0)?).clamp(0, 1);
                    let _ = number(c, "yplot3d_wf_displ_amount", 0.0)?;
                    let _ = ftoi(number(c, "yplot3d_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                    let formula = compiled.map(|f| {
                        let idx = plot_formulas.len();
                        plot_formulas.push(f);
                        idx
                    });
                    VariationKind::YPlot3dWf {
                        formula,
                        xmin,
                        dx: xmax - xmin,
                        ymin,
                        dy: ymax - ymin,
                        zmin,
                        dz: zmax - zmin,
                        params,
                        direct_color,
                        color_mode,
                    }
                }
                "inversion" => {
                    let param = |name, default| number(c, &format!("inversion_{name}"), default);
                    let shape_id = match param("shape", 0.0)? {
                        4.0 => 4,
                        5.0 => 5,
                        6.0 => 6,
                        _ => return Err("unsupported inversion shape (expected 4, 5 or 6)".into()),
                    };
                    for (key, supported) in [
                        ("imode", 0.0),
                        ("hide_uninverted", 0.0),
                        ("ring_mode", 0.0),
                        ("pnorm_point", 2.0),
                        ("pnorm_pmod", 1.0),
                        ("pnorm_smod", 1.0),
                        ("draw_shape", 0.0),
                        ("passthrough", 0.0),
                        ("color_measure", 0.0),
                    ] {
                        if param(key, supported)? != supported {
                            return Err(format!("unsupported inversion_{key}"));
                        }
                    }
                    for (key, default) in [
                        ("ring_scale", 1.0),
                        ("shape_thickness", 0.0),
                        ("guides_enabled", 1.0),
                        ("color_gradient", 1.0),
                        ("color_low_threshold", 0.0),
                        ("color_high_threshold", 1.0),
                    ] {
                        param(key, default)?;
                    }
                    let a = param("a", 1.0)?;
                    let b = param("b", 1.0)?;
                    let offset = param("c", 0.0)?;
                    let pnorm_shape = param("pnorm_shape", 2.0)?;
                    if shape_id == 4 {
                        let k = a / b;
                        let single_ray = if k.fract() == 0.0 {
                            k % 2.0 == 0.0 || offset != 0.0
                        } else {
                            a.fract() != 0.0 || b.fract() != 0.0
                        };
                        if !k.is_finite() || !single_ray || pnorm_shape != 2.0 {
                            return Err("unsupported Rhodonea period or p-norm".into());
                        }
                    }
                    VariationKind::Inversion {
                        shape_id,
                        scale: param("scale", 1.0)?,
                        rotation: param("rotation", 0.0)? * std::f64::consts::PI,
                        shape: [
                            a,
                            b,
                            offset,
                            param("d", 0.0)?,
                            param("e", 0.0)?,
                            param("f", 0.0)?,
                        ],
                        pnorm_shape,
                    }
                }
                "post_smartcrop" => {
                    if !is_canonical_tag() {
                        return Err(
                            "post_smartcrop requires canonical double-quoted attributes".into()
                        );
                    }
                    let sc_num = |param: &str, default: f64| -> Result<f64, String> {
                        let primary = format!("post_smartcrop_{param}");
                        if let Some(raw) = c.attribute(&primary) {
                            return finite(raw, &primary);
                        }
                        let alt = format!("post_scrop_{param}");
                        if let Some(raw) = elem.attribute(alt.as_str()) {
                            return finite(raw, &alt);
                        }
                        Ok(default)
                    };
                    let power = sc_num("power", 4.0)?;
                    let radius = sc_num("radius", 1.0)?;
                    let roundstr = sc_num("roundstr", 0.0)?;
                    let roundwidth = sc_num("roundwidth", 1.0)?;
                    let distortion = sc_num("distortion", 1.0)?;
                    let edge = sc_num("edge", 0.0)?;
                    let scatter = sc_num("scatter", 0.0)?;
                    let offset = sc_num("offset", 0.0)?;
                    let cropmode = ftoi(sc_num("cropmode", 1.0)?).clamp(0, 2);
                    let static_mode = ftoi(sc_num("static", 2.0)?).clamp(-1, 2);
                    let mode = (power > 0.0) == (radius > 0.0);
                    let workradius = radius.abs();
                    let mut workpower = power.abs();
                    let (radial, alpha, roundcoeff) = if workpower < 2.0 {
                        workpower *= std::f64::consts::PI;
                        (true, 0.0, 0.0)
                    } else {
                        let alpha = std::f64::consts::TAU / workpower;
                        let roundcoeff =
                            roundstr / crate::fast_sin::sin(alpha / 2.0) / workpower * 2.0;
                        (false, alpha, roundcoeff)
                    };
                    if !workradius.is_finite()
                        || !workpower.is_finite()
                        || !alpha.is_finite()
                        || !roundcoeff.is_finite()
                    {
                        return Err("post_smartcrop derived parameters must be finite".into());
                    }
                    VariationKind::PostSmartCrop(PostSmartCrop {
                        mode,
                        radial,
                        workradius,
                        workpower,
                        alpha,
                        roundcoeff,
                        roundstr,
                        roundwidth,
                        distortion,
                        edge,
                        scatter,
                        offset,
                        cropmode,
                        static_mode,
                    })
                }
                "post_point_crop" => VariationKind::PostPointCrop {
                    offset: [
                        number(c, "post_point_crop_x_offset", 0.0)?,
                        number(c, "post_point_crop_y_offset", 0.0)?,
                        number(c, "post_point_crop_z_offset", 0.0)?,
                    ],
                    width: [
                        number(c, "post_point_crop_x_width", 0.0)?,
                        number(c, "post_point_crop_y_width", 0.0)?,
                        number(c, "post_point_crop_z_width", 0.0)?,
                    ],
                    hide: number(c, "post_point_crop_point_hide_enable", 1.0)? >= 1.0,
                    restore: number(c, "post_point_crop_point_crop_enable", 1.0)? >= 1.0,
                },
                "post_circlecrop" => {
                    let zero = number(c, "post_circlecrop_zero", 1.0)?;
                    VariationKind::PostCircleCrop {
                        center: [
                            number(c, "post_circlecrop_x", 0.0)?,
                            number(c, "post_circlecrop_y", 0.0)?,
                        ],
                        radius: number(c, "post_circlecrop_radius", 1.0)?,
                        scatter: number(c, "post_circlecrop_scatter_area", 0.0)?.clamp(-1.0, 1.0),
                        hide: (zero.abs() + 0.5).copysign(zero) as i32 == 1,
                    }
                }
                "post_mirror_wf" => {
                    let axis = |key| {
                        number(
                            c,
                            key,
                            if key == "post_mirror_wf_xaxis" {
                                1.0
                            } else {
                                0.0
                            },
                        )
                        .map(|v| v >= 0.5)
                    };
                    VariationKind::PostMirror {
                        axis: [
                            axis("post_mirror_wf_xaxis")?,
                            axis("post_mirror_wf_yaxis")?,
                            axis("post_mirror_wf_zaxis")?,
                        ],
                        shift: [
                            number(c, "post_mirror_wf_xshift", 0.0)?,
                            number(c, "post_mirror_wf_yshift", 0.0)?,
                            number(c, "post_mirror_wf_zshift", 0.0)?,
                        ],
                        scale: [
                            number(c, "post_mirror_wf_xscale", 1.0)?,
                            number(c, "post_mirror_wf_yscale", 1.0)?,
                        ],
                        color_shift: [
                            number(c, "post_mirror_wf_xcolorshift", 0.0)?,
                            number(c, "post_mirror_wf_ycolorshift", 0.0)?,
                            number(c, "post_mirror_wf_zcolorshift", 0.0)?,
                        ],
                    }
                }
                "waveblur_wf" => {
                    let integer = |key, default| -> Result<i32, String> {
                        let raw = number(c, key, default)?;
                        Ok((raw.abs() + 0.5).copysign(raw) as i32)
                    };
                    VariationKind::WaveBlur {
                        count: integer("waveblur_wf_count", 5.0)?.max(1),
                        phase: number(c, "waveblur_wf_phase", 0.0)?,
                        amplitude_z: number(c, "waveblur_wf_amplitude_z", 0.5)?,
                        damping_z: number(c, "waveblur_wf_damping_z", 0.0)?.max(0.0),
                        direct_color: integer("waveblur_wf_direct_color", 0.0)? > 0,
                        color_scale: number(c, "waveblur_wf_color_scale", 0.5)?,
                        color_offset: number(c, "waveblur_wf_color_offset", 0.0)?,
                    }
                }
                "dc_carpet" => VariationKind::DcCarpet {
                    origin: number(c, "dc_carpet_origin", 1.0)?,
                },
                "dc_cylinder2" => VariationKind::DcCylinder2 {
                    offset: number(c, "dc_cylinder2_offset", 0.0)?,
                    angle: number(c, "dc_cylinder2_angle", 0.0)?,
                    scale: number(c, "dc_cylinder2_scale", 0.5)?,
                    x: number(c, "dc_cylinder2_x", 0.125)?,
                    y: number(c, "dc_cylinder2_y", 0.125)?,
                    blur: number(c, "dc_cylinder2_blur", 1.0)?,
                },
                "waves2_radial" => VariationKind::Waves2Radial {
                    scales: [
                        number(c, "waves2_radial_w2r_scalex", 0.1)?,
                        number(c, "waves2_radial_w2r_scaley", 0.1)?,
                    ],
                    frequencies: [
                        number(c, "waves2_radial_w2r_freqx", 7.0)?,
                        number(c, "waves2_radial_w2r_freqy", 13.0)?,
                    ],
                    inner: number(c, "waves2_radial_w2r_null", 2.0)?,
                    outer: number(c, "waves2_radial_w2r_distance", 10.0)?,
                },
                "waves22" => VariationKind::Waves22(read_waves22(c)?),
                "ztranslate" => VariationKind::ZTranslate,
                "pre_blur3D" => VariationKind::PreBlur3D,
                "waves2_3D" => VariationKind::Waves23D {
                    freq: number(c, "waves2_3D_freq", 2.0)?,
                    scale: number(c, "waves2_3D_scale", 1.0)?,
                },
                "spherical3D_wf" => {
                    let raw_invert = number(c, "spherical3D_wf_invert", 0.0)?;
                    let invert = ((raw_invert.abs() + 0.5).copysign(raw_invert) as i32) != 0;
                    let exponent = number(c, "spherical3D_wf_exponent", 2.0)?;
                    VariationKind::Spherical3DWf {
                        invert,
                        exponent,
                        regular_form: (exponent - 2.0).abs() < 1.0e-8,
                    }
                }
                "waves3_wf" => {
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let dampx = number(c, "waves3_wf_dampx", 0.0)?;
                    let dampy = number(c, "waves3_wf_dampy", 0.0)?;
                    VariationKind::Waves3Wf(Waves3Wf {
                        scalex: number(c, "waves3_wf_scalex", 0.25)?,
                        scaley: number(c, "waves3_wf_scaley", 0.5)?,
                        freqx: number(c, "waves3_wf_freqx", std::f64::consts::FRAC_PI_2)?,
                        freqy: number(c, "waves3_wf_freqy", std::f64::consts::FRAC_PI_4)?,
                        use_cos_x: ftoi(number(c, "waves3_wf_use_cos_x", 1.0)?) == 1,
                        use_cos_y: ftoi(number(c, "waves3_wf_use_cos_y", 0.0)?) == 1,
                        damping_x: if dampx.abs() < 1.0e-8 {
                            1.0
                        } else {
                            crate::fast_ejulia::exp(dampx)
                        },
                        damping_y: if dampy.abs() < 1.0e-8 {
                            1.0
                        } else {
                            crate::fast_ejulia::exp(dampy)
                        },
                    })
                }
                "post_curl3D" => VariationKind::NativePostCurl3D {
                    cx: number(c, "post_curl3D_cx", 0.0)?,
                    cy: number(c, "post_curl3D_cy", 0.0)?,
                    cz: number(c, "post_curl3D_cz", 0.0)?,
                },
                "subflame_wf" => {
                    if let Some(raw_fn) = c.attribute("subflame_wf_flame_filename") {
                        if !raw_fn.len().is_multiple_of(2)
                            || !raw_fn.bytes().all(|b| b.is_ascii_hexdigit())
                        {
                            return Err("invalid subflame_wf_flame_filename hex".into());
                        }
                        if !raw_fn.is_empty() {
                            return Err("unsupported non-empty subflame_wf_flame_filename".into());
                        }
                    }
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let seq = ftoi(number(c, "subflame_wf_flame_is_sequence", 0.0)?).clamp(0, 2);
                    if seq != 0 {
                        return Err("unsupported subflame_wf_flame_is_sequence mode".into());
                    }
                    let _ = ftoi(number(c, "subflame_wf_flame_sequence_start", 1.0)?);
                    let _ = ftoi(number(c, "subflame_wf_flame_sequence_end", 0.0)?);
                    let _ = ftoi(number(c, "subflame_wf_flame_sequence_repeat", 1.0)?);
                    let _ = ftoi(number(c, "subflame_wf_flame_sequence_digits", 4.0)?);
                    let color_mode = ftoi(number(c, "subflame_wf_color_mode", -1.0)?).clamp(-2, 4);
                    let direct_color = match color_mode {
                        -1 => false,
                        0 => true,
                        _ => {
                            return Err(format!("unsupported subflame_wf_color_mode: {color_mode}"))
                        }
                    };
                    let raw_flame = c
                        .attribute("subflame_wf_flame")
                        .ok_or("subflame_wf requires non-empty inline subflame_wf_flame XML")?;
                    let sub_plan = parse_subflame_xml(raw_flame, budget)?;
                    let plan = subflames.len();
                    subflames.push(sub_plan);
                    let angle = number(c, "subflame_wf_angle", 0.0)?;
                    let rad = angle * std::f64::consts::PI / 180.0;
                    VariationKind::SubFlameWf {
                        plan,
                        scale: number(c, "subflame_wf_scale", 1.0)?,
                        cosa: crate::fast_sin::cos(rad),
                        sina: crate::fast_sin::sin(rad),
                        offset: [
                            number(c, "subflame_wf_offset_x", 0.0)?,
                            number(c, "subflame_wf_offset_y", 0.0)?,
                            number(c, "subflame_wf_offset_z", 0.0)?,
                        ],
                        colorscale_z: number(c, "subflame_wf_colorscale_z", 0.0)?,
                        direct_color,
                    }
                }
                "linear" => VariationKind::Linear,
                "crackle" => VariationKind::Crackle {
                    cellsize: number(c, "crackle_cellsize", 1.0)?,
                    power: number(c, "crackle_power", 0.2)?,
                    distort: number(c, "crackle_distort", 0.0)?,
                    scale: number(c, "crackle_scale", 1.0)?,
                    z: number(c, "crackle_z", 0.0)?,
                },
                "bwrands" => {
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let cellsize = number(c, "bwrands_cellsize", 1.0)?;
                    let space = number(c, "bwrands_space", 0.0)?;
                    let gain = number(c, "bwrands_gain", 1.25)?;
                    let inner_twist = number(c, "bwrands_inner_twist", 0.0)?;
                    let outer_twist = number(c, "bwrands_outer_twist", 0.0)?;
                    let seed = ftoi(number(c, "bwrands_seed", 3210.0)?);
                    let rrot = number(c, "bwrands_rrot", 1.0)?.clamp(0.0, 1.0);
                    let rmin = number(c, "bwrands_rmin", 0.25)?.clamp(0.0, 1.0);
                    let loonie_chance = number(c, "bwrands_loonie_chance", 0.5)?.clamp(0.0, 1.0);
                    let petals_chance = number(c, "bwrands_petals_chance", 0.5)?.clamp(0.0, 1.0);
                    let minpetals = ftoi(number(c, "bwrands_minpetals", 3.0)?).clamp(1, 1000);
                    let maxpetals = ftoi(number(c, "bwrands_maxpetals", 20.0)?).clamp(1, 1000);
                    let radius = 0.5 * (cellsize / (1.0 + space * space));
                    let g2 = gain * gain / radius + 1.0e-6;
                    let mut max_bubble = g2 * radius;
                    if max_bubble > 2.0 {
                        max_bubble = 1.0;
                    } else {
                        max_bubble *= 1.0 / ((max_bubble * max_bubble) / 4.0 + 1.0);
                    }
                    let r2 = radius * radius;
                    let rfactor = radius / max_bubble;
                    let petx = minpetals.min(maxpetals);
                    let pety = (maxpetals - minpetals).abs();
                    VariationKind::BWRands(BWRands {
                        cellsize,
                        inner_twist,
                        outer_twist,
                        seed,
                        rrot,
                        rmin,
                        loonie_chance,
                        petals_chance,
                        g2,
                        r2,
                        rfactor,
                        petx,
                        pety,
                    })
                }
                "juliascope" => {
                    let raw = finite(&required(c, "juliascope_power")?, "juliascope_power")?;
                    if raw.abs() >= 2_147_483_647.5 {
                        return Err("juliascope_power out of i32 range".into());
                    }
                    let power = (raw + 0.5).floor() as i32;
                    if power == 0 || power == i32::MIN {
                        return Err(
                            "juliascope_power must round to a nonzero power with representable absolute value"
                                .into(),
                        );
                    }
                    let dist = number(c, "juliascope_dist", 1.0)?;
                    VariationKind::JuliaScope {
                        power,
                        abs_power: power.abs(),
                        c_power: dist / f64::from(power) * 0.5,
                    }
                }
                "voron" => {
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    VariationKind::Voron {
                        k: number(c, "voron_k", 0.99)?,
                        step: number(c, "voron_step", 0.25)?,
                        num: ftoi(number(c, "voron_num", 1.0)?).clamp(1, 25),
                        xseed: ftoi(number(c, "voron_xseed", 3.0)?).max(1),
                        yseed: ftoi(number(c, "voron_yseed", 7.0)?).max(1),
                    }
                }
                "dc_cube" => VariationKind::DcCube {
                    colors: [
                        number(c, "dc_cube_c1", 0.1)?.clamp(0.0, 1.0),
                        number(c, "dc_cube_c2", 0.2)?.clamp(0.0, 1.0),
                        number(c, "dc_cube_c3", 0.3)?.clamp(0.0, 1.0),
                        number(c, "dc_cube_c4", 0.4)?.clamp(0.0, 1.0),
                        number(c, "dc_cube_c5", 0.5)?.clamp(0.0, 1.0),
                        number(c, "dc_cube_c6", 0.6)?.clamp(0.0, 1.0),
                    ],
                    scale: [
                        number(c, "dc_cube_x", 1.0)?,
                        number(c, "dc_cube_y", 1.0)?,
                        number(c, "dc_cube_z", 1.0)?,
                    ],
                },
                "split" => VariationKind::Split {
                    xsize: number(c, "split_xsize", 0.40)?,
                    ysize: number(c, "split_ysize", 0.60)?,
                },
                "hypertile3D1" => {
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    let p = ftoi(number(c, "hypertile3D1_p", 3.0)?).clamp(3, i32::MAX);
                    let q = ftoi(number(c, "hypertile3D1_q", 7.0)?).clamp(3, i32::MAX);
                    let pa = 2.0 * std::f64::consts::PI / f64::from(p);
                    let qa = 2.0 * std::f64::consts::PI / f64::from(q);
                    let r0 = -(crate::fast_sin::cos(pa) - 1.0)
                        / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
                    let r = if r0 > 0.0 {
                        1.0 / crate::fast_sqrt::sqrt(1.0 + r0)
                    } else {
                        1.0
                    };
                    let c2 = r * r;
                    VariationKind::Hypertile3D1 {
                        pa,
                        r,
                        c2,
                        s2z: 1.0 - c2,
                    }
                }
                "bubble2" => VariationKind::Bubble2 {
                    x: number(c, "bubble2_x", 1.0)?,
                    y: number(c, "bubble2_y", 1.0)?,
                    z: number(c, "bubble2_z", 0.0)?,
                },
                "pre_wave3D_wf" => {
                    let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                    VariationKind::PreWave3DWf {
                        axis: ftoi(number(c, "pre_wave3D_wf_axis", 2.0)?).clamp(0, 3) as u8,
                        wavelen: number(c, "pre_wave3D_wf_wavelen", 0.5)?,
                        phase: number(c, "pre_wave3D_wf_phase", 0.0)?,
                        damping: number(c, "pre_wave3D_wf_damping", 0.01)?,
                        centre: [
                            number(c, "pre_wave3D_wf_centre_x", 0.0)?,
                            number(c, "pre_wave3D_wf_centre_y", 0.0)?,
                            number(c, "pre_wave3D_wf_centre_z", 0.0)?,
                        ],
                    }
                }
                "curl_sp" => {
                    let pow_raw = number(c, "curl_sp_pow", 1.0)?;
                    let c1 = number(c, "curl_sp_c1", -0.01)?;
                    let c2 = number(c, "curl_sp_c2", 0.03)?;
                    let sx = number(c, "curl_sp_sx", 0.0)?;
                    let sy = number(c, "curl_sp_sy", 0.0)?;
                    let dc = number(c, "curl_sp_dc", 0.0)?;
                    let power = if pow_raw == 0.0 { 1.0e-300 } else { pow_raw };
                    VariationKind::CurlSp {
                        power,
                        power_inv: 1.0 / power,
                        c1,
                        c2,
                        c2_x2: 2.0 * c2,
                        sx,
                        sy,
                        dc_adjust: 0.1 * dc,
                    }
                }
                "post_zscale_wf" => VariationKind::ZScaleWf {
                    ztranslate: number(c, "post_zscale_wf_ztranslate", 0.0)?,
                },
                "dc_carpet3D" => VariationKind::DcCarpet3D(DcCarpet3D {
                    h: 0.1 * number(c, "dc_carpet3D_origin", 0.5)?,
                    color_a: number(c, "dc_carpet3D_color_a", 0.5)?,
                    color_b: number(c, "dc_carpet3D_color_b", 1.0)?,
                    color_c: number(c, "dc_carpet3D_color_c", 1.0)?,
                    color_d: number(c, "dc_carpet3D_color_d", 1.0)?,
                    color_e: number(c, "dc_carpet3D_color_e", 0.5)?,
                    color_f: number(c, "dc_carpet3D_color_f", 1.0)?,
                    stretch_x: number(c, "dc_carpet3D_stretch_x", 1.0)?,
                    stretch_y: number(c, "dc_carpet3D_stretch_y", 1.0)?,
                    scale_x: number(c, "dc_carpet3D_scale_x", 1.0)?,
                    scale_y: number(c, "dc_carpet3D_scale_y", 1.0)?,
                    scale_z: number(c, "dc_carpet3D_scale_z", 1.0)?,
                    offset_z: number(c, "dc_carpet3D_offset_z", 0.0)?,
                    reset_z: number(c, "dc_carpet3D_reset_z", 0.0)?,
                    sides: number(c, "dc_carpet3D_sides", 0.0)?,
                }),
                "mobiq" => VariationKind::Mobiq(Mobiq {
                    a: [
                        number(c, "mobiq_qat", 1.0)?,
                        number(c, "mobiq_qax", 0.0)?,
                        number(c, "mobiq_qay", 0.0)?,
                        number(c, "mobiq_qaz", 0.0)?,
                    ],
                    b: [
                        number(c, "mobiq_qbt", 0.0)?,
                        number(c, "mobiq_qbx", 0.0)?,
                        number(c, "mobiq_qby", 0.0)?,
                        number(c, "mobiq_qbz", 0.0)?,
                    ],
                    c: [
                        number(c, "mobiq_qct", 0.0)?,
                        number(c, "mobiq_qcx", 0.0)?,
                        number(c, "mobiq_qcy", 0.0)?,
                        number(c, "mobiq_qcz", 0.0)?,
                    ],
                    d: [
                        number(c, "mobiq_qdt", 1.0)?,
                        number(c, "mobiq_qdx", 0.0)?,
                        number(c, "mobiq_qdy", 0.0)?,
                        number(c, "mobiq_qdz", 0.0)?,
                    ],
                }),
                "mobius3D_with_inverse" => {
                    let pre = [
                        [
                            number(c, "mobius3D_with_inverse_a_re", 2.0)?,
                            number(c, "mobius3D_with_inverse_a_im", 0.0)?,
                            number(c, "mobius3D_with_inverse_aj", 0.0)?,
                            number(c, "mobius3D_with_inverse_ak", 0.0)?,
                        ],
                        [
                            number(c, "mobius3D_with_inverse_b_re", 0.0)?,
                            number(c, "mobius3D_with_inverse_b_im", -1.0)?,
                            number(c, "mobius3D_with_inverse_bj", 0.0)?,
                            number(c, "mobius3D_with_inverse_bk", 0.0)?,
                        ],
                        [
                            number(c, "mobius3D_with_inverse_c_re", 0.0)?,
                            number(c, "mobius3D_with_inverse_c_im", -1.0)?,
                            number(c, "mobius3D_with_inverse_cj", 0.0)?,
                            number(c, "mobius3D_with_inverse_ck", 0.0)?,
                        ],
                        [
                            number(c, "mobius3D_with_inverse_d_re", 0.0)?,
                            number(c, "mobius3D_with_inverse_d_im", 0.0)?,
                            number(c, "mobius3D_with_inverse_dj", 0.0)?,
                            number(c, "mobius3D_with_inverse_dk", 0.0)?,
                        ],
                    ];
                    let normalize = number(c, "mobius3D_with_inverse_normalize", 1.0)? == 1.0;
                    let mobius = if normalize {
                        let det = quat_sub(quat_mul(pre[0], pre[3]), quat_mul(pre[1], pre[2]));
                        let denom = quat_mul(det, det);
                        [
                            quat_div1(pre[0], denom),
                            quat_div1(pre[1], denom),
                            quat_div1(pre[2], denom),
                            quat_div1(pre[3], denom),
                        ]
                    } else {
                        pre
                    };
                    VariationKind::Mobius3DWithInverse(Mobius3DWithInverse { mobius })
                }
                "mobiusN" => {
                    let mut power = number(c, "mobiusN_power", 1.8)?;
                    if power.abs() < 1.0 {
                        power = 1.0;
                    }
                    VariationKind::MobiusN(MobiusN {
                        re: [
                            number(c, "mobiusN_re_a", 1.1)?,
                            number(c, "mobiusN_re_b", 0.0)?,
                            number(c, "mobiusN_re_c", 0.20)?,
                            number(c, "mobiusN_re_d", 0.9)?,
                        ],
                        im: [
                            number(c, "mobiusN_im_a", 0.10)?,
                            number(c, "mobiusN_im_b", -0.22)?,
                            number(c, "mobiusN_im_c", -0.05)?,
                            number(c, "mobiusN_im_d", 0.10)?,
                        ],
                        power,
                        dist: number(c, "mobiusN_dist", 1.0)?,
                    })
                }
                "square3D" => VariationKind::Square3D,
                "truchet_ae" => {
                    let ftoi = |v: f64| -> i32 {
                        if v > 0.0 {
                            (v + 0.5) as i32
                        } else if v < 0.0 {
                            (0.0 - (v.abs() + 0.5)) as i32
                        } else {
                            0
                        }
                    };
                    // Both FlameRenderer.createRenderPackets() and SubFlameWFFunc.init() copy the
                    // flame before sampling, which calls setParameter("angle", 0.0) when omitted.
                    let angle = number(c, "truchet_ae_angle", 0.0)?;
                    let sinang = crate::fast_sin::sin(angle * std::f64::consts::PI);
                    let cosang = crate::fast_sin::cos(angle * std::f64::consts::PI);
                    VariationKind::TruchetAE(TruchetAE {
                        seed: ftoi(number(c, "truchet_ae_seed", 0.0)?),
                        layout: ftoi(number(c, "truchet_ae_layout", 0.0)?).clamp(0, 4),
                        style: ftoi(number(c, "truchet_ae_style", 0.0)?).clamp(0, 5),
                        step: number(c, "truchet_ae_step", 0.5)?,
                        width: number(c, "truchet_ae_width", 0.25)?,
                        sinang,
                        cosang,
                        k: [
                            [
                                [
                                    number(c, "truchet_ae_K01A", 0.5)?,
                                    number(c, "truchet_ae_K02A", 0.5)?,
                                ],
                                [
                                    number(c, "truchet_ae_K01B", 0.5)?,
                                    number(c, "truchet_ae_K02B", 0.5)?,
                                ],
                            ],
                            [
                                [
                                    number(c, "truchet_ae_K11A", 0.5)?,
                                    number(c, "truchet_ae_K12A", 0.5)?,
                                ],
                                [
                                    number(c, "truchet_ae_K11B", 0.5)?,
                                    number(c, "truchet_ae_K12B", 0.5)?,
                                ],
                            ],
                            [
                                [
                                    number(c, "truchet_ae_K21A", 0.5)?,
                                    number(c, "truchet_ae_K22A", 0.5)?,
                                ],
                                [
                                    number(c, "truchet_ae_K21B", 0.5)?,
                                    number(c, "truchet_ae_K22B", 0.5)?,
                                ],
                            ],
                            [
                                [
                                    number(c, "truchet_ae_K31A", 0.5)?,
                                    number(c, "truchet_ae_K32A", 0.5)?,
                                ],
                                [
                                    number(c, "truchet_ae_K31B", 0.5)?,
                                    number(c, "truchet_ae_K32B", 0.5)?,
                                ],
                            ],
                        ],
                    })
                }
                "eCollide" => VariationKind::ECollide {
                    num: ftoi(number(c, "eCollide_num", 1.0)?).max(1),
                    a: number(c, "eCollide_a", 0.0)?.clamp(0.0, 1.0),
                },
                "wedge" => VariationKind::Wedge {
                    angle: number(c, "wedge_angle", std::f64::consts::PI * 0.5)?,
                    hole: number(c, "wedge_hole", 0.0)?,
                    count: ftoi(number(c, "wedge_count", 1.0)?),
                    swirl: number(c, "wedge_swirl", 0.1)?,
                },
                "epispiral" => VariationKind::Epispiral {
                    n: number(c, "epispiral_n", 6.0)?,
                    thickness: number(c, "epispiral_thickness", 0.0)?,
                    holes: number(c, "epispiral_holes", 1.0)?,
                },
                "waves2b" => {
                    if c.attribute("waves2b_description").is_some_and(|raw| {
                        raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit())
                    }) {
                        return Err("invalid waves2b_description hex".into());
                    }
                    let pwx = number(c, "waves2b_pwx", 1.0)?.clamp(-10.0, 10.0);
                    let pwy = number(c, "waves2b_pwy", 1.5)?.clamp(-10.0, 10.0);
                    if pwx.abs() < 1.0e-4 || pwy.abs() < 1.0e-4 {
                        return Err(
                            "waves2b jacobi/bessel branches (|pw| < 1e-4) are unsupported".into(),
                        );
                    }
                    let _ = number(c, "waves2b_jacok", 0.25)?.clamp(-1.0, 1.0);
                    let scalex = number(c, "waves2b_scalex", 2.0)?;
                    let scaleinfx = number(c, "waves2b_scaleinfx", 1.0)?;
                    let scaley = number(c, "waves2b_scaley", 0.75)?;
                    let scaleinfy = number(c, "waves2b_scaleinfy", 1.5)?;
                    VariationKind::Waves2B(Waves2B {
                        freqx: number(c, "waves2b_freqx", 1.5)?,
                        freqy: number(c, "waves2b_freqy", 2.5)?,
                        pwx,
                        pwy,
                        six: scalex - scaleinfx,
                        scaleinfx,
                        siy: scaley - scaleinfy,
                        scaleinfy,
                        unity: number(c, "waves2b_unity", 1.0)?,
                    })
                }
                "waves3" => VariationKind::Waves3([
                    number(c, "waves3_scalex", 0.05)?,
                    number(c, "waves3_scaley", 0.05)?,
                    number(c, "waves3_freqx", 7.0)?,
                    number(c, "waves3_freqy", 13.0)?,
                    number(c, "waves3_sx_freq", 0.0)?,
                    number(c, "waves3_sy_freq", 2.0)?,
                ]),
                "waves2" => VariationKind::Waves2 {
                    sx: number(c, "waves2_scalex", 0.25)?,
                    sy: number(c, "waves2_scaley", 0.5)?,
                    fx: number(c, "waves2_freqx", std::f64::consts::FRAC_PI_2)?,
                    fy: number(c, "waves2_freqy", std::f64::consts::FRAC_PI_4)?,
                },
                "mobius" => VariationKind::Mobius {
                    coeffs: [
                        number(c, "mobius_re_a", 0.1)?,
                        number(c, "mobius_im_a", 0.2)?,
                        number(c, "mobius_re_b", 0.2)?,
                        number(c, "mobius_im_b", -0.12)?,
                        number(c, "mobius_re_c", -0.15)?,
                        number(c, "mobius_im_c", -0.15)?,
                        number(c, "mobius_re_d", 0.21)?,
                        number(c, "mobius_im_d", 0.1)?,
                    ],
                },
                "separation" => VariationKind::Separation {
                    x: number(c, "separation_x", 0.5)?,
                    xinside: number(c, "separation_xinside", 0.05)?,
                    y: number(c, "separation_y", 0.25)?,
                    yinside: number(c, "separation_yinside", 0.025)?,
                },
                "fan2" => VariationKind::Fan2 {
                    x: number(c, "fan2_x", 0.5)?,
                    y: number(c, "fan2_y", 1.2)?,
                },
                "diamond" => VariationKind::Diamond,
                "popcorn" => VariationKind::Popcorn,
                "blur" => VariationKind::Blur,
                "blur3D" => VariationKind::Blur3D,
                "pre_blur" => VariationKind::PreBlur,
                "pre_curl" => VariationKind::PreCurl {
                    c1: number(c, "pre_curl_c1", 0.0)?,
                    c2: number(c, "pre_curl_c2", 0.0)?,
                },
                "auger" => VariationKind::PreAuger {
                    freq: number(c, "auger_freq", 1.0)?,
                    weight: number(c, "auger_weight", 0.5)?,
                    sym: number(c, "auger_sym", 0.1)?,
                    scale: number(c, "auger_scale", 0.9)?,
                },
                "scry" => VariationKind::Scry,
                "scry2" => {
                    let sides = number(c, "scry2_sides", 4.0)?;
                    VariationKind::Scry2 {
                        sides: (((sides.abs() + 0.5).copysign(sides)) as i32).clamp(1, 50),
                        star: number(c, "scry2_star", 0.0)?.clamp(-1.0, 1.0),
                        circle: number(c, "scry2_circle", 0.0)?.clamp(-1.0, 1.0),
                    }
                }
                "line" => VariationKind::Line {
                    delta: number(c, "line_delta", 0.0)?,
                    phi: number(c, "line_phi", 0.0)?,
                },
                name @ ("pre_crop" | "post_crop") => {
                    let post = name == "post_crop";
                    let param = |key, default| number(c, &format!("{name}_{key}"), default);
                    let zero = param("zero", 0.0)?;
                    VariationKind::Crop {
                        post,
                        bounds: [
                            param("left", -1.0)?,
                            param("right", 1.0)?,
                            param("top", -1.0)?,
                            param("bottom", 1.0)?,
                        ],
                        scatter: param("scatter_area", 0.0)?.clamp(-1.0, 1.0),
                        zero: ((zero.abs() + 0.5).copysign(zero) as i32) > 0,
                    }
                }
                "foci" => VariationKind::Foci,
                "csin" => {
                    if !is_final {
                        return Err("csin is supported only in final transforms".into());
                    }
                    VariationKind::CSin {
                        stretch: number(c, "csin_stretch", 1.5)?,
                    }
                }
                "eclipse" => VariationKind::Eclipse {
                    shift: number(c, "eclipse_shift", 0.1)?.clamp(-2.0, 2.0),
                },
                "elliptic" => {
                    let raw = number(c, "elliptic_mode", 1.0)?;
                    let mode = (raw.abs() + 0.5).copysign(raw) as i32;
                    if mode >= 2 {
                        return Err("unsupported elliptic precision mode".into());
                    }
                    VariationKind::Elliptic { mirror: mode == 1 }
                }
                "julian" => {
                    let raw = finite(&required(c, "julian_power")?, "julian_power")?;
                    let power = (raw.abs() + 0.5).copysign(raw) as i32;
                    if power == 0 || power == i32::MIN {
                        return Err("julian_power must round to a nonzero power with representable absolute value".into());
                    }
                    VariationKind::JuliaN {
                        power,
                        dist: number(c, "julian_dist", 1.0)?,
                    }
                }
                "julia3D" => {
                    let power = finite(&required(c, "julia3D_power")?, "julia3D_power")?;
                    let power = ((power.abs() + 0.5).copysign(power)) as i32;
                    if power == 0 {
                        return Err("julia3D_power rounds to zero".into());
                    }
                    VariationKind::Julia3D { power }
                }
                "curl3D" => VariationKind::Curl3D {
                    cx: number(c, "curl3D_cx", 0.0)?,
                    cy: number(c, "curl3D_cy", 0.05)?,
                    cz: number(c, "curl3D_cz", 0.05)?,
                },
                "rectangles" => VariationKind::Rectangles {
                    x: number(c, "rectangles_x", 0.3)?,
                    y: number(c, "rectangles_y", 0.2)?,
                },
                _ => continue,
            };
            if let Some((inst_prefix, _)) = inst {
                matched_indexed.insert(inst_prefix);
            }
            if let Some(index) = priorities.iter().position(|(name, _)| *name == attr.name()) {
                let (raw_prio_name, priority) = priorities.remove(index);
                let name = display_attr_name(raw_prio_name);
                let native = match kind {
                    VariationKind::PrePostCirclize { .. } | VariationKind::PrePostMobius { .. } => {
                        2
                    }
                    VariationKind::PreBlur
                    | VariationKind::PreBlur3D
                    | VariationKind::PreWave3DWf { .. }
                    | VariationKind::PreCurl { .. }
                    | VariationKind::PreSpherical
                    | VariationKind::PreZScale
                    | VariationKind::PreZTranslate
                    | VariationKind::PreCircleCrop { .. }
                    | VariationKind::PreAuger { .. }
                    | VariationKind::Crop { post: false, .. } => -1,
                    VariationKind::Crop { post: true, .. }
                    | VariationKind::Flatten
                    | VariationKind::PostSmartCrop(_)
                    | VariationKind::PostRBlur { .. }
                    | VariationKind::PostCurl { .. }
                    | VariationKind::PostLogTile2 { .. }
                    | VariationKind::PostPointCrop { .. }
                    | VariationKind::PostCircleCrop { .. }
                    | VariationKind::PostMirror { .. }
                    | VariationKind::PostInflateZ
                    | VariationKind::NativePostCurl3D { .. }
                    | VariationKind::PostSpherical
                    | VariationKind::PostPointSymmetry { .. } => 1,
                    _ => 0,
                };
                match (kind, priority.parse::<i32>().ok()) {
                    (VariationKind::Waves22(waves), Some(-1)) => {
                        kind = VariationKind::PreWaves22(waves);
                    }
                    (VariationKind::Waves2B(waves), Some(1)) => {
                        kind = VariationKind::PostWaves2B(waves);
                    }
                    (VariationKind::Waves23D { freq, scale }, Some(1)) => {
                        kind = VariationKind::PostWaves23D { freq, scale };
                    }
                    (VariationKind::BWRands(bw), Some(1)) => {
                        kind = VariationKind::PostBWRands(bw);
                    }
                    (
                        VariationKind::Voron {
                            k,
                            step,
                            num,
                            xseed,
                            yseed,
                        },
                        Some(1),
                    ) => {
                        kind = VariationKind::PostVoron {
                            k,
                            step,
                            num,
                            xseed,
                            yseed,
                        };
                    }
                    (VariationKind::PreWave3DWf { .. }, Some(1)) => {
                        kind = VariationKind::PostNoopPreWave3DWf;
                    }
                    (VariationKind::ZScaleWf { ztranslate }, Some(1)) => {
                        kind = VariationKind::PostZScaleWf { ztranslate };
                    }
                    (VariationKind::MobiusN(m), Some(1)) => {
                        kind = VariationKind::PostMobiusN(m);
                    }
                    (
                        VariationKind::Curl3D { .. }
                        | VariationKind::Waves2 { .. }
                        | VariationKind::Mobius { .. }
                        | VariationKind::Linear3D
                        | VariationKind::Blob3D { .. }
                        | VariationKind::Hypertile3D2 { .. }
                        | VariationKind::Splits { .. },
                        Some(1),
                    ) => {
                        if !shadow_free_solid {
                            return Err(format!(
                                "unsupported {name} priority override: post {name} requires a supported solid xform"
                            ));
                        }
                        if !is_canonical_solid() {
                            return Err(format!(
                                "post {name} requires canonical double-quoted attributes"
                            ));
                        }
                        if c.attribute("wfield_type").is_some() {
                            return Err(format!("post {name} does not support weighting fields"));
                        }
                        kind = match kind {
                            VariationKind::Curl3D { cx, cy, cz } => {
                                VariationKind::PostCurl3D { cx, cy, cz }
                            }
                            VariationKind::Waves2 { sx, sy, fx, fy } => {
                                VariationKind::PostWaves2 { sx, sy, fx, fy }
                            }
                            VariationKind::Mobius { coeffs } => {
                                VariationKind::PostMobius { coeffs }
                            }
                            VariationKind::Linear3D => VariationKind::PostLinear3D,
                            VariationKind::Blob3D { low, high, waves } => {
                                VariationKind::PostBlob3D { low, high, waves }
                            }
                            VariationKind::Hypertile3D2 {
                                pa,
                                cx,
                                c2,
                                c2x,
                                s2x,
                                s2y,
                                s2z,
                            } => VariationKind::PostHypertile3D2 {
                                pa,
                                cx,
                                c2,
                                c2x,
                                s2x,
                                s2y,
                                s2z,
                            },
                            VariationKind::Splits {
                                x,
                                y,
                                lshear,
                                rshear,
                                ushear,
                                dshear,
                            } => VariationKind::PostSplits {
                                x,
                                y,
                                lshear,
                                rshear,
                                ushear,
                                dshear,
                            },
                            _ => unreachable!("matched post-override variation kind"),
                        };
                    }
                    (_, Some(priority)) if priority == native => {}
                    _ => return Err(format!("unsupported {name} priority override")),
                }
            }
            if variations.len() >= 128 {
                return Err("transform exceeds maximum supported variation count".into());
            }
            variations.push(Variation {
                kind,
                amount: finite(attr.value(), attr.name())?,
            });
        }
        if let Some((name, _)) = priorities.first() {
            let name = display_attr_name(name);
            return Err(format!(
                "{name}_fx_priority requires a supported {name} variation"
            ));
        }
        for attr in elem.attributes() {
            if let Some((inst_prefix, _)) = strip_index(attr.name()).1 {
                if !matched_indexed.contains(inst_prefix) {
                    return Err(format!(
                        "unsupported indexed variation attribute: {}",
                        display_attr_name(attr.name())
                    ));
                }
            }
        }
        if variations
            .iter()
            .any(|v| matches!(v.kind, VariationKind::MobiusDragon { .. }))
            && variations.iter().filter(|v| v.kind.is_ordinary()).count() != 1
        {
            return Err(
                "mobius_dragon_3D must be the sole ordinary variation on its transform".into(),
            );
        }
        if variations
            .iter()
            .any(|v| matches!(v.kind, VariationKind::PrePostCirclize { .. }))
            && (is_final || variations.iter().filter(|v| !v.kind.is_ordinary()).count() != 1)
        {
            return Err(
                "prepost_circlize requires an ordinary xform and no other staged variations".into(),
            );
        }
        let canonical_zero_weight = || {
            let canonical_chaos = c.attribute("chaos").is_none_or(|raw| {
                !raw.is_empty()
                    && !raw.starts_with(' ')
                    && !raw.ends_with(' ')
                    && !raw.contains("  ")
                    && raw.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            });
            is_canonical_solid() && canonical_chaos
        };
        let zero_weight_blur3d = !is_final
            && shadow_free_solid
            && c.attribute("wfield_type").is_none()
            && weight == 0.0
            && variations.len() == 1
            && matches!(variations[0].kind, VariationKind::Blur3D)
            && canonical_zero_weight();
        if weight < 0.
            || !(0.0..=1.0).contains(&color)
            || !(-1.0..=1.0).contains(&symmetry)
            || (!zero_weight_blur3d
                && variations
                    .iter()
                    .all(|v| v.amount == 0.0 || !v.kind.is_ordinary()))
        {
            return Err("invalid xform weight, color or variation amounts".into());
        }
        let target = if is_final {
            &mut final_transforms
        } else {
            &mut transforms
        };
        let opacity = number(c, "opacity", 1.0)?;
        let draw_mode = if opacity.abs() <= 1e-8 {
            DrawMode::Hidden
        } else if (opacity - 1.0).abs() > 1e-8 {
            DrawMode::Stochastic(opacity)
        } else {
            DrawMode::Normal
        };
        let affine_weight = match c.attribute("wfield_type") {
            Some("VALUE_NOISE" | "PERLIN_NOISE") => {
                if is_final
                    || !diffuse_color
                    || c.attribute("wfield_input").unwrap_or("AFFINE") != "AFFINE"
                    || !variations.iter().all(|v| v.kind.is_ordinary())
                {
                    return Err("Value/Perlin weighting requires AFFINE input on a diffuse ordinary xform without pre/post variations".into());
                }
                let frequency = number(c, "wfield_noise_frequency", 1.0)?;
                if !(frequency as f32).is_finite() {
                    return Err("weighting noise frequency must fit Java float".into());
                }
                if number(c, "wfield_var_param2_intensity", 0.0)? != 0.0
                    || number(c, "wfield_var_param3_intensity", 0.0)? != 0.0
                {
                    return Err(
                        "Value/Perlin weighting supports only parameter slot 1 (eclipse.shift)"
                            .into(),
                    );
                }
                let eclipse_shift = number(c, "wfield_var_param1_intensity", 0.0)?;
                if eclipse_shift != 0.0
                    && (c.attribute("wfield_var_param1_var_name") != Some("eclipse")
                        || c.attribute("wfield_var_param1_param_name") != Some("shift")
                        || !variations
                            .iter()
                            .any(|v| matches!(v.kind, VariationKind::Eclipse { .. })))
                {
                    return Err("active weighting parameter slot 1 requires an eclipse variation and parameter shift".into());
                }
                let amount = number(c, "wfield_var_amount_intensity", 0.0)?;
                // Only admit weighted amounts on kernels that use the runtime amount,
                // rather than caching a function of the original amount during init.
                if amount.abs() > 1e-8
                    && !variations.iter().all(|v| {
                        matches!(
                            v.kind,
                            VariationKind::Linear3D
                                | VariationKind::Eclipse { .. }
                                | VariationKind::DcCylinder2 { .. }
                                | VariationKind::Foci
                        )
                    })
                {
                    return Err(
                        "Value/Perlin amount weighting is not supported for this variation".into(),
                    );
                }
                Some(AffineWeight {
                    sample: if c.attribute("wfield_type") == Some("VALUE_NOISE") {
                        crate::value_noise::value
                    } else {
                        crate::perlin_noise::perlin
                    },
                    seed: c
                        .attribute("wfield_noise_seed")
                        .unwrap_or("1337")
                        .parse()
                        .map_err(|_| "invalid weighting noise seed")?,
                    frequency,
                    amount,
                    color: number(c, "wfield_color_intensity", 0.0)?,
                    jitter: number(c, "wfield_jitter_intensity", 0.0)?,
                    eclipse_shift,
                })
            }
            _ => None,
        };
        let simplex_amount = if c.attribute("wfield_type") == Some("SIMPLEX_FRACTAL_NOISE") {
            if !matches!(
                variations.as_slice(),
                [Variation {
                    kind: VariationKind::Inversion { shape_id: 4, .. },
                    ..
                }]
            ) {
                return Err("simplex amount weighting requires a sole Rhodonea variation".into());
            }
            let integer = |key, default| -> Result<i32, String> {
                c.attribute(key).map_or(Ok(default), |v| {
                    v.parse::<i32>().map_err(|_| format!("invalid {key}"))
                })
            };
            let octaves = integer("wfield_fract_noise_octaves", 3)?;
            let frequency = number(c, "wfield_noise_frequency", 1.0)?;
            let gain = number(c, "wfield_fract_noise_gain", 0.5)?;
            let lacunarity = number(c, "wfield_fract_noise_lacunarity", 2.0)?;
            if !(1..=16).contains(&octaves)
                || !(0.0..=1.0).contains(&gain)
                || !(0.0..=16.0).contains(&lacunarity)
                || !(0.0..=1024.0).contains(&frequency)
            {
                return Err(
                    "unsupported simplex octave, gain, lacunarity or frequency range".into(),
                );
            }
            Some(SimplexAmount {
                intensity: number(c, "wfield_var_amount_intensity", 0.0)?,
                seed: integer("wfield_noise_seed", 1337)?,
                frequency,
                gain,
                lacunarity,
                octaves,
            })
        } else {
            None
        };
        let cellular_color = if c.attribute("wfield_type") == Some("CELLULAR_NOISE") {
            let intensity = number(c, "wfield_color_intensity", 0.0)?;
            if intensity.abs() > 1e-8 {
                if is_final || !diffuse_color {
                    return Err("cellular color weighting requires a diffuse ordinary xform".into());
                }
                let frequency = number(c, "wfield_noise_frequency", 1.0)?;
                if !(frequency as f32).is_finite() {
                    return Err("cellular noise frequency must fit Java float".into());
                }
                Some(CellularColor {
                    scale: intensity * 0.1,
                    seed: c
                        .attribute("wfield_noise_seed")
                        .unwrap_or("1337")
                        .parse::<i32>()
                        .map_err(|_| "invalid cellular noise seed")?,
                    frequency,
                    manhattan: c.attribute("wfield_cell_noise_dist_function") == Some("MANHATTAN"),
                })
            } else {
                None
            }
        } else {
            None
        };
        let cubic_color = if c.attribute("wfield_type") == Some("CUBIC_FRACTAL_NOISE") {
            if is_final || !diffuse_color || c.attribute("wfield_input") != Some("POSITION") {
                return Err(
                    "cubic color weighting requires POSITION on a diffuse ordinary xform".into(),
                );
            }
            let integer = |key, default| -> Result<i32, String> {
                c.attribute(key).map_or(Ok(default), |v| {
                    v.parse::<i32>().map_err(|_| format!("invalid {key}"))
                })
            };
            let octaves = integer("wfield_fract_noise_octaves", 3)?;
            let frequency = number(c, "wfield_noise_frequency", 1.0)?;
            let gain = number(c, "wfield_fract_noise_gain", 0.5)?;
            let lacunarity = number(c, "wfield_fract_noise_lacunarity", 2.0)?;
            if !(1..=16).contains(&octaves)
                || !(0.0..=1.0).contains(&gain)
                || !(0.0..=16.0).contains(&lacunarity)
                || !(0.0..=1024.0).contains(&frequency)
            {
                return Err("unsupported cubic octave, gain, lacunarity or frequency range".into());
            }
            let seed = integer("wfield_noise_seed", 1337)?;
            let intensity = number(c, "wfield_color_intensity", 0.0)?;
            (intensity.abs() > 1e-8).then_some(CubicColor {
                scale: intensity * 0.1,
                seed,
                frequency,
                gain,
                lacunarity,
                octaves,
            })
        } else {
            None
        };
        target.push(Transform {
            draw_mode,
            diffuse_color,
            weight,
            chaos,
            color,
            symmetry,
            affine,
            affine_yz_zx,
            post,
            variations,
            affine_weight,
            simplex_amount,
            cellular_color,
            cubic_color,
            attractor: c
                .attribute("sattractor3D")
                .map(|_| read_attractor(c))
                .transpose()?,
            plot_formulas,
            color_mods,
            subflames,
        });
    }
    let total = transforms.iter().map(|t| t.weight).sum::<f64>();
    if total <= 0. || !total.is_finite() {
        return Err("invalid total xform weight".into());
    }
    // Include the 42-step warm-up triggered on nonfinite recovery (42 + 1 normal, or 42 + 1000
    // when any transform in the sub-flame is Hidden or Stochastic).
    fn subflame_step_multiplier(sf: &SubFlamePlan) -> usize {
        if sf
            .transforms
            .iter()
            .any(|t| !matches!(t.draw_mode, DrawMode::Normal))
        {
            1_042
        } else {
            43
        }
    }
    fn subflame_reinit_fanout(sf: &SubFlamePlan) -> usize {
        let child_reinit = sf
            .transforms
            .iter()
            .chain(sf.final_transforms.iter())
            .flat_map(|sub_t| sub_t.subflames.iter())
            .fold(0usize, |acc, child| {
                acc.saturating_add(subflame_reinit_fanout(child))
            });
        let warmup =
            42usize.saturating_mul(sf.transforms.iter().map(step_fanout).max().unwrap_or(1));
        child_reinit.saturating_add(warmup)
    }
    fn step_fanout(t: &Transform) -> usize {
        t.subflames.iter().fold(1usize, |acc, sf| {
            let child_reinit = sf
                .transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .flat_map(|sub_t| sub_t.subflames.iter())
                .fold(0usize, |a, child| {
                    a.saturating_add(subflame_reinit_fanout(child))
                });
            let inner_ord = sf.transforms.iter().map(step_fanout).max().unwrap_or(1);
            let inner_fin = sf
                .final_transforms
                .iter()
                .map(step_fanout)
                .fold(0usize, usize::saturating_add);
            let inner = child_reinit
                .saturating_add(subflame_step_multiplier(sf).saturating_mul(inner_ord))
                .saturating_add(inner_fin);
            acc.saturating_add(inner)
        })
    }
    let worst_ordinary_fanout = transforms.iter().map(step_fanout).max().unwrap_or(1);
    let total_final_fanout = final_transforms
        .iter()
        .map(step_fanout)
        .fold(0usize, usize::saturating_add);
    let max_subflame_fanout = worst_ordinary_fanout.saturating_add(total_final_fanout);
    if max_subflame_fanout > MAX_SUBFLAME_STEP_FANOUT {
        return Err("unsupported scene subflame_wf step fanout budget".into());
    }
    fn subflame_reinit_escape(sf: &SubFlamePlan) -> i64 {
        let child_reinit = sf
            .transforms
            .iter()
            .chain(sf.final_transforms.iter())
            .flat_map(|sub_t| sub_t.subflames.iter())
            .fold(0i64, |acc, child| {
                acc.saturating_add(subflame_reinit_escape(child))
            });
        let warmup = 42i64.saturating_mul(sf.transforms.iter().map(escape_work).max().unwrap_or(0));
        child_reinit.saturating_add(warmup)
    }
    fn escape_work(t: &Transform) -> i64 {
        let local = t
            .variations
            .iter()
            .map(|v| match v.kind {
                VariationKind::EscapeFract(ef) => {
                    let factor = match ef.kind {
                        EscapeFractKind::Julia { power, .. } => i64::from(power),
                        EscapeFractKind::Dragon { .. } | EscapeFractKind::Pearls { .. } => 1,
                    };
                    factor
                        .saturating_mul(i64::from(ef.max_iter))
                        .saturating_mul(i64::from(ef.max_clip_iter.max(1)))
                }
                _ => 0,
            })
            .fold(0i64, i64::saturating_add);
        let nested = t.subflames.iter().fold(0i64, |acc, sf| {
            let child_reinit = sf
                .transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .flat_map(|sub_t| sub_t.subflames.iter())
                .fold(0i64, |a, child| {
                    a.saturating_add(subflame_reinit_escape(child))
                });
            let mult = subflame_step_multiplier(sf) as i64;
            let ord = sf
                .transforms
                .iter()
                .map(escape_work)
                .max()
                .unwrap_or(0)
                .saturating_mul(mult);
            let fin = sf
                .final_transforms
                .iter()
                .map(escape_work)
                .fold(0i64, i64::saturating_add);
            acc.saturating_add(child_reinit.saturating_add(ord).saturating_add(fin))
        });
        local.saturating_add(nested)
    }
    let worst_ordinary_escape = transforms.iter().map(escape_work).max().unwrap_or(0);
    let total_final_escape = final_transforms
        .iter()
        .map(escape_work)
        .fold(0i64, i64::saturating_add);
    if worst_ordinary_escape.saturating_add(total_final_escape) > 100_000 {
        return Err("unsupported scene escape fractal iteration budget".into());
    }
    fn count_brownian_segments(t: &Transform) -> usize {
        let local = t.variations.iter().fold(0usize, |acc, v| match v.kind {
            VariationKind::BrownianJs { level, .. } => {
                acc.saturating_add(1usize << level.clamp(1, 15))
            }
            _ => acc,
        });
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            sf.transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .fold(acc, |a, sub_t| {
                    a.saturating_add(count_brownian_segments(sub_t))
                })
        });
        local.saturating_add(nested)
    }
    let brownian_segments = transforms
        .iter()
        .chain(final_transforms.iter())
        .fold(0usize, |acc, t| {
            acc.saturating_add(count_brownian_segments(t))
        });
    if brownian_segments > 65_536 {
        return Err("unsupported scene brownian_js segment budget".into());
    }
    fn count_subdiv_faces(t: &Transform) -> usize {
        let local = t.variations.iter().fold(0usize, |acc, v| match v.kind {
            VariationKind::ObjMeshPrimitiveWf {
                primitive,
                subdiv_level,
                ..
            } if subdiv_level > 0 => {
                let raw = crate::obj_mesh::primitive_raw_face_count(primitive)
                    .ok()
                    .flatten()
                    .unwrap_or(12);
                let factor = 1_usize << (2 * subdiv_level.clamp(0, 6) as u32);
                acc.saturating_add(raw.saturating_mul(factor))
            }
            _ => acc,
        });
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            sf.transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .fold(acc, |a, sub_t| a.saturating_add(count_subdiv_faces(sub_t)))
        });
        local.saturating_add(nested)
    }
    let subdivided_primitive_faces = transforms
        .iter()
        .chain(final_transforms.iter())
        .fold(0usize, |acc, t| acc.saturating_add(count_subdiv_faces(t)));
    if subdivided_primitive_faces > crate::obj_mesh::MAX_SCENE_SUBDIV_FACES {
        return Err("unsupported scene obj_mesh_primitive_wf subdivided face budget".into());
    }
    const MAX_VARIATIONS_PER_TRANSFORM: usize = 128;
    const MAX_VARIATIONS_PER_SCENE: usize = 2048;
    const MAX_CRACKLE_PER_SCENE: usize = 16;
    const MAX_POINT_SYMMETRY_PER_SCENE: usize = 32;
    fn check_variation_budgets(
        t: &Transform,
        total_vars: &mut usize,
        crackle_count: &mut usize,
        point_sym_count: &mut usize,
    ) -> Result<(), String> {
        if t.variations.len() > MAX_VARIATIONS_PER_TRANSFORM {
            return Err("transform exceeds maximum supported variation count".into());
        }
        *total_vars = total_vars.saturating_add(t.variations.len());
        if *total_vars > MAX_VARIATIONS_PER_SCENE {
            return Err("scene exceeds maximum supported variation count".into());
        }
        for v in &t.variations {
            match v.kind {
                VariationKind::Crackle { .. } => {
                    *crackle_count += 1;
                    if *crackle_count > MAX_CRACKLE_PER_SCENE {
                        return Err(
                            "scene exceeds maximum supported crackle variation count".into()
                        );
                    }
                }
                VariationKind::PostPointSymmetry { .. } => {
                    *point_sym_count += 1;
                    if *point_sym_count > MAX_POINT_SYMMETRY_PER_SCENE {
                        return Err(
                            "scene exceeds maximum supported post_point_symmetry_wf variation count"
                                .into(),
                        );
                    }
                }
                _ => {}
            }
        }
        for sf in &t.subflames {
            for sub_t in sf.transforms.iter().chain(sf.final_transforms.iter()) {
                check_variation_budgets(sub_t, total_vars, crackle_count, point_sym_count)?;
            }
        }
        Ok(())
    }
    let mut total_vars = 0usize;
    let mut crackle_count = 0usize;
    let mut point_sym_count = 0usize;
    for t in transforms.iter().chain(final_transforms.iter()) {
        check_variation_budgets(t, &mut total_vars, &mut crackle_count, &mut point_sym_count)?;
    }
    fn count_subflame_retained_faces(t: &Transform, inside_subflame: bool) -> usize {
        let local = if inside_subflame {
            t.variations.iter().fold(0usize, |acc, v| match v.kind {
                VariationKind::ObjMeshPrimitiveWf {
                    primitive,
                    subdiv_level,
                    ..
                } => {
                    let raw = crate::obj_mesh::primitive_raw_face_count(primitive)
                        .ok()
                        .flatten()
                        .unwrap_or(12);
                    let factor = 1_usize << (2 * subdiv_level.clamp(0, 6) as u32);
                    acc.saturating_add(raw.saturating_mul(factor))
                }
                VariationKind::ObjMeshWf { .. } => acc.saturating_add(12),
                VariationKind::StrangeAttractor => {
                    acc.saturating_add(SUBFLAME_ATTRACTOR_FACE_WEIGHT)
                }
                _ => acc,
            })
        } else {
            0
        };
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            sf.transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .fold(acc, |a, sub_t| {
                    a.saturating_add(count_subflame_retained_faces(sub_t, true))
                })
        });
        local.saturating_add(nested)
    }
    let subflame_retained_faces = transforms
        .iter()
        .chain(final_transforms.iter())
        .fold(0usize, |acc, t| {
            acc.saturating_add(count_subflame_retained_faces(t, in_subflame))
        });
    if subflame_retained_faces > crate::obj_mesh::MAX_SCENE_SUBDIV_FACES {
        return Err("unsupported scene subflame_wf retained mesh face budget".into());
    }
    fn count_smooth_work(t: &Transform) -> Result<usize, String> {
        let mut total =
            t.variations
                .iter()
                .try_fold(0usize, |acc, v| -> Result<usize, String> {
                    match v.kind {
                        VariationKind::ObjMeshPrimitiveWf {
                            primitive,
                            subdiv_level,
                            subdiv_smooth_passes,
                            ..
                        } => Ok(
                            acc.saturating_add(crate::obj_mesh::primitive_smooth_face_passes(
                                primitive,
                                subdiv_level,
                                subdiv_smooth_passes,
                            )?),
                        ),
                        _ => Ok(acc),
                    }
                })?;
        for sf in &t.subflames {
            for sub_t in sf.transforms.iter().chain(sf.final_transforms.iter()) {
                total = total.saturating_add(count_smooth_work(sub_t)?);
            }
        }
        Ok(total)
    }
    let primitive_smooth_work = transforms
        .iter()
        .chain(final_transforms.iter())
        .try_fold(0usize, |acc, t| {
            Ok::<_, String>(acc.saturating_add(count_smooth_work(t)?))
        })?;
    if primitive_smooth_work > crate::obj_mesh::MAX_SCENE_SMOOTH_FACE_PASSES {
        return Err("unsupported scene obj_mesh_primitive_wf smoothing budget".into());
    }
    fn subflame_reinit_plot_ops(sf: &SubFlamePlan) -> usize {
        let child_reinit = sf
            .transforms
            .iter()
            .chain(sf.final_transforms.iter())
            .flat_map(|sub_t| sub_t.subflames.iter())
            .fold(0usize, |acc, child| {
                acc.saturating_add(subflame_reinit_plot_ops(child))
            });
        let warmup = 42usize.saturating_mul(sf.transforms.iter().map(plot_ops).max().unwrap_or(0));
        child_reinit.saturating_add(warmup)
    }
    fn plot_ops(t: &Transform) -> usize {
        let local = t
            .plot_formulas
            .iter()
            .fold(0usize, |acc, f| acc.saturating_add(f.op_count()));
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            let child_reinit = sf
                .transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .flat_map(|sub_t| sub_t.subflames.iter())
                .fold(0usize, |a, child| {
                    a.saturating_add(subflame_reinit_plot_ops(child))
                });
            let mult = subflame_step_multiplier(sf);
            let ord = sf
                .transforms
                .iter()
                .map(plot_ops)
                .max()
                .unwrap_or(0)
                .saturating_mul(mult);
            let fin = sf
                .final_transforms
                .iter()
                .map(plot_ops)
                .fold(0usize, usize::saturating_add);
            acc.saturating_add(child_reinit.saturating_add(ord).saturating_add(fin))
        });
        local.saturating_add(nested)
    }
    let worst_ordinary_plot_ops = transforms.iter().map(plot_ops).max().unwrap_or(0);
    let total_final_plot_ops = final_transforms
        .iter()
        .map(plot_ops)
        .fold(0usize, usize::saturating_add);
    if worst_ordinary_plot_ops.saturating_add(total_final_plot_ops)
        > crate::formula::MAX_SCENE_PLOT_OPS
    {
        return Err("unsupported scene plot formula operation budget".into());
    }
    for (index, transform) in transforms.iter().enumerate() {
        if let Some(row) = &transform.chaos {
            let outgoing = transforms
                .iter()
                .zip(row)
                .map(|(target, multiplier)| target.weight * multiplier)
                .sum::<f64>();
            if !outgoing.is_finite() || (!in_subflame && allow_solid_focus && outgoing == 0.0) {
                return Err(format!(
                    "unsupported chaos row {index}: nonfinite weight or null solid transition"
                ));
            }
        }
    }
    let fallback_gradient_map = if let Some(path) = (!in_subflame)
        .then(|| n.attribute("gradient_map"))
        .flatten()
    {
        // On Linux a Windows absolute path without forward slashes is a single
        // relative filename. Do not silently substitute for a present resource.
        let bytes = path.as_bytes();
        let windows_path = matches!(bytes, [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
            && !path.contains('/');
        if !windows_path
            || !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(
                "unsupported gradient map resource (expected a missing Windows path)".into(),
            );
        }
        if !final_transforms.is_empty()
            || !background_transforms.is_empty()
            || transforms.iter().any(|t| !t.diffuse_color)
        {
            return Err("unsupported transform layout for fallback gradient map".into());
        }
        Some(FallbackGradientMap {
            offset: [
                number(n, "gradient_map_hoffset", 0.0)?,
                number(n, "gradient_map_voffset", 0.0)?,
            ],
            scale: [
                number(n, "gradient_map_hscale", 1.0)?,
                number(n, "gradient_map_vscale", 1.0)?,
            ],
            local_add: number(n, "gradient_map_lcolor_add", 0.8)?,
            local_scale: number(n, "gradient_map_lcolor_scale", 0.2)?,
        })
    } else {
        None
    };
    Ok(Layer {
        weight,
        density,
        smooth_gradient: if in_subflame {
            false
        } else {
            match n.attribute("smooth_gradient") {
                None | Some("0") => false,
                Some("1") => true,
                Some(_) => return Err("expected smooth_gradient 0 or 1".into()),
            }
        },
        fallback_gradient_map,
        transforms,
        final_transforms,
        background_transforms,
        max_subflame_fanout,
        palette: if in_subflame {
            palette.unwrap_or([[0; 3]; 256])
        } else {
            palette.ok_or("missing palette")?
        },
    })
}
fn read_background_transform(n: Element<'_, '_>) -> Result<BackgroundTransform, String> {
    allowed_with(
        n,
        &[
            "weight",
            "color_type",
            "color",
            "symmetry",
            "material",
            "material_speed",
            "mod_gamma",
            "mod_gamma_speed",
            "mod_contrast",
            "mod_contrast_speed",
            "mod_saturation",
            "mod_saturation_speed",
            "mod_hue",
            "mod_hue_speed",
            "coefs",
            "swirl3D_wf",
            "swirl3D_wf_n",
            "swirl3D_wf_fx_priority",
            "dc_spacefold",
            "dc_spacefold_fx_priority",
            "dc_spacefold_randomize",
            "dc_spacefold_time",
            "dc_spacefold_zoom",
            "dc_spacefold_ColorOnly",
            "dc_spacefold_Gradient",
            "dc_spacefold_scale_z",
            "dc_spacefold_offset_z",
            "dc_spacefold_reset_z",
            "waves22",
            "waves22_fx_priority",
        ],
        |key, value| {
            Ok(WAVES22_PARAMS.contains(&key)
                || (n.attribute("wfield_type") == Some("CELLULAR_NOISE")
                    && match key {
                        "wfield_type"
                        | "wfield_var_amount_intensity"
                        | "wfield_noise_seed"
                        | "wfield_noise_frequency" => true,
                        "wfield_input" => value == "AFFINE",
                        "wfield_cell_noise_return_type" => value == "DISTANCE2",
                        "wfield_cell_noise_dist_function" => value == "EUCLIDIAN",
                        "wfield_color_intensity"
                        | "wfield_jitter_intensity"
                        | "wfield_var_param1_intensity"
                        | "wfield_var_param2_intensity"
                        | "wfield_var_param3_intensity" => finite(value, key)? == 0.0,
                        _ => false,
                    }))
        },
    )
    .map_err(|error| format!("unsupported bgxform: {error}"))?;
    if n.children().any(|child| child.is_element())
        || !matches!(n.attribute("color_type"), Some("DIFFUSION" | "NONE"))
    {
        return Err("unsupported bgxform variation, color mode or priority".into());
    }
    for key in [
        "color",
        "symmetry",
        "material",
        "material_speed",
        "mod_gamma",
        "mod_gamma_speed",
        "mod_contrast",
        "mod_contrast_speed",
        "mod_saturation",
        "mod_saturation_speed",
        "mod_hue",
        "mod_hue_speed",
    ] {
        let value = number(n, key, 0.0)?;
        if !matches!(key, "color" | "symmetry") && value != 0.0 {
            return Err(format!("unsupported bgxform {key}"));
        }
    }
    let weight = finite(&required(n, "weight")?, "weight")?;
    if !(0.0..=4.0).contains(&weight) || weight == 0.0 {
        return Err("unsupported bgxform weight (expected 0 < weight <= 4)".into());
    }
    let pre_waves = if let Some(value) = n.attribute("waves22") {
        if n.attribute("waves22_fx_priority") != Some("-1") {
            return Err("unsupported bgxform waves22 priority (expected -1)".into());
        }
        Some((finite(value, "waves22")?, read_waves22(n)?))
    } else {
        if n.attribute("waves22_fx_priority").is_some()
            || WAVES22_PARAMS.iter().any(|key| n.attribute(*key).is_some())
        {
            return Err("bgxform waves22 parameters require waves22".into());
        }
        None
    };
    let cellular_amount = if n.attribute("wfield_type").is_some() {
        if pre_waves.is_none()
            || n.attribute("wfield_input") != Some("AFFINE")
            || n.attribute("wfield_cell_noise_return_type") != Some("DISTANCE2")
            || n.attribute("wfield_cell_noise_dist_function") != Some("EUCLIDIAN")
        {
            return Err(
                "background cellular amount requires affine Euclidean DISTANCE2 and pre Waves22"
                    .into(),
            );
        }
        let intensity = number(n, "wfield_var_amount_intensity", 0.0)?;
        let frequency = number(n, "wfield_noise_frequency", 1.0)?;
        if !(0.0..=1024.0).contains(&frequency) || intensity.abs() > 4.0 {
            return Err("unsupported background cellular frequency or intensity".into());
        }
        let seed = n
            .attribute("wfield_noise_seed")
            .unwrap_or("1337")
            .parse()
            .map_err(|_| "invalid background cellular seed")?;
        (intensity.abs() > 1e-8).then_some((intensity, seed, frequency))
    } else {
        None
    };
    let pigment = if let Some(amount) = n.attribute("dc_spacefold") {
        let time = finite(&required(n, "dc_spacefold_time")?, "dc_spacefold_time")?;
        let zoom = number(n, "dc_spacefold_zoom", 2.5)?;
        let _seed = number(n, "dc_spacefold_randomize", 1000.0)?;
        if ["swirl3D_wf", "swirl3D_wf_n", "swirl3D_wf_fx_priority"]
            .iter()
            .any(|key| n.attribute(*key).is_some())
            || pre_waves.is_none()
            || finite(amount, "dc_spacefold")? == 0.0
            || number(n, "dc_spacefold_fx_priority", 0.0)? != 0.0
            || !matches!(number(n, "dc_spacefold_ColorOnly", 0.0)?, 0.0 | 1.0)
            || number(n, "dc_spacefold_Gradient", 0.0)? != 1.0
            || number(n, "dc_spacefold_scale_z", 0.0)? != 0.0
            || number(n, "dc_spacefold_offset_z", 0.0)? != 0.0
            || number(n, "dc_spacefold_reset_z", 1.0)? != 1.0
            || time.abs() > 10000.0
            || !(0.0..=16.0).contains(&zoom)
        {
            return Err("unsupported bgxform dc_spacefold parameters".into());
        }
        BackgroundPigment::Spacefold {
            sin: crate::fast_sin::sin(time / 30.0),
            cos: crate::fast_sin::cos(time / 30.0),
            zoom,
        }
    } else {
        if n.attributes()
            .any(|a| a.name().starts_with("dc_spacefold_"))
            || number(n, "swirl3D_wf_fx_priority", 0.0)? != 0.0
            || finite(&required(n, "swirl3D_wf")?, "swirl3D_wf")? == 0.0
        {
            return Err("unsupported bgxform variation or priority".into());
        }
        BackgroundPigment::Swirl(number(n, "swirl3D_wf_n", 0.0)? as i32)
    };
    Ok(BackgroundTransform {
        weight,
        pre_waves,
        cellular_amount,
        affine: affine_plane(n, "coefs", true)?,
        pigment,
    })
}

fn read_palette(n: Element<'_, '_>) -> Result<[[u8; 3]; 256], String> {
    allowed(n, &["count", "format"])?;
    if n.attribute("count") != Some("256") || n.attribute("format") != Some("RGB") {
        return Err("expected a 256-entry RGB palette".into());
    }
    let mut hex = Vec::new();
    for child in n.children() {
        if child.is_text() {
            hex.extend(
                child
                    .text()
                    .unwrap_or_default()
                    .bytes()
                    .filter(|b| !b.is_ascii_whitespace()),
            );
        } else if !child.is_comment() {
            return Err("palette must contain only hexadecimal text".into());
        }
    }
    if hex.len() != 256 * 6 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err("palette must have 768 hexadecimal byte values".into());
    }
    let mut palette = [[0; 3]; 256];
    for (channel, pair) in palette.iter_mut().flatten().zip(hex.as_chunks::<2>().0) {
        *channel = u8::from_str_radix(
            std::str::from_utf8(pair).map_err(|_| "invalid palette")?,
            16,
        )
        .map_err(|_| "invalid palette")?;
    }
    Ok(palette)
}
