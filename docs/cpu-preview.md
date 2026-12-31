# CPU preview

`balancing_red`, `balancing_green`, and `balancing_blue` scale their respective
channels during reconstruction and default to 1.0.

Disabled gradient editor curves are accepted as metadata. Stills use the
serialized palette; enabled and chained curves are unsupported.

Color stills accept finite `zbuffer_scale`, `zbuffer_bias`, and `zbuffer_shift`,
and the filename styles `PRE_ZBUF` and `POST_DEPTH`. These settings apply only
to depth export, which the CPU preview does not produce.

`resolution_profile` and `quality_profile` are UI profile names; they do not
select dimensions or quality for a still render. Post blur is supported only
with an omitted or nonpositive integer radius and finite fade/falloff values.

`preserve_z="1"` carries weighted input depth through supported planar
variations, including in final transforms. Native 3D variations retain their
own Z formulas.

`cam_roll` is camera bank in radians. It is independent of `rotate` (camera
roll in degrees), and a nonzero bank can activate 3D projection on its own.

Explicit `ai_post_denoiser="NONE"` permits the CPU-only flag and finite blend.
Ordinary preview loads reject active and legacy requests by default. The Linux
corpus audit alone matches the pinned Java fallback to `NONE`. The Windows
desktop ordinary preview uses `scene::parse_explicit_no_denoising_still`: it
accepts an omitted selector or explicit `NONE` with finite companions, rejects
active and legacy requests, fixes the effective density-estimation radius to
zero, accepts Java writer filter defaults, and leaves the raw XML untouched. It
does not apply the Linux gradient-map fallback.

A user can make an explicit per-job CPU no-denoising choice for an ordinary or
experimental solid preview. That job uses the `CPU_NO_DENOISING` contract,
which accepts the same inputs plus known `ai_post_denoiser="OPTIX"` metadata
with a valid CPU-only flag and finite blend. The ignored request never changes
the document bytes. `OIDN`, unknown selectors, malformed companions, companion
settings without a selector, external backdrops on Windows, unknown shadow types,
negative smooth shadow radii, and every other active unsupported feature still fail closed. Linux desktop
previews keep the corpus contract unless that per-job choice is selected.

Transform `opacity` controls whether an orbit step is plotted, not whether it
advances. As in JWildfire, final transforms do not use opacity to gate drawing.

Per-transform `mod_gamma`, `mod_contrast`, `mod_saturation`, `mod_hue` and their
`_speed` counterparts are accepted only at zero.

The channel mixer must be off (`mixer_mode="OFF"` or omitted). Active modes
and mixer curve declarations remain unsupported.

Static stills accept signed 32-bit `frame`, `frame_count`, and `fps` values.
Animation curves, motion blur, and frame-dependent variations are unsupported.

Post-symmetry parameters are accepted when `post_symmetry_type` is `NONE`
or omitted. Active symmetry modes are rejected.

The CLI and `render` honor document `antialias_amount` and `antialias_radius`
(defaults 0.25 and 0.5). Use `RenderRequest::from_scene` to start from those
settings or `RenderRequest::new` to start with jitter off. Explicit request
settings take precedence.

    cargo run --release --locked -p rwildfire-cpu -- /path/to/JWildfire/resources/flames/TINA0010.flame /tmp/tina0010.png

The preview reads legacy flame XML and a subset of JWildfire’s layered `jwf-flame`
format. It supports RGB palettes, camera roll, weighted XY transforms, and the
`linear3D`, `spherical3D`, `spherical`, `cylinder`, `dc_cylinder2`, `waves`, `bubble`, `spiral`, `pdj`, `disc`, `hemisphere`, `swirl`, `rectangles`, `curl3D`, `heart`, `horseshoe`, `cross`, `fan2`, `diamond`, `popcorn`, `blur`, `blur3D`, `julia3D`, `julian`, `elliptic`, `splits`, `gaussian_blur`, `pre_blur`, `nBlur`, `radial_blur`, `curl`, `pre_crop`,
`post_crop`, `post_circlecrop`, `post_point_crop`, `pre_curl`, `scry`, `scry2`, and `line` variations. Fan2 reads `fan2_x` and `fan2_y`, defaulting to `(0.5, 1.2)`. Curl3D reads `curl3D_cx`, `curl3D_cy`, and `curl3D_cz`, defaulting to `(0, 0.05, 0.05)`. Rectangles takes `rectangles_x` and `rectangles_y`, defaulting to `0.3` and `0.2`. The `pdj` preview reads `pdj_a` through `pdj_d`, defaulting to `(1, 2, 3, 4)`. The sampler carries Z between
transforms. The camera supports pitch, yaw, roll, bank, and perspective (`cam_persp` or `cam_perspective`; the latter wins when both are present), including near-plane clipping before pixel mapping. Legacy pitch and yaw are radians in XML; `rotate` is in degrees. The finite `cam_pos_x`, `cam_pos_y`, and `cam_pos_z` settings translate camera
coordinates after rotation; `cam_pos_z` also shifts the perspective divisor.
Active depth of field and solid rendering remain unsupported in the ordinary
CPU preview path (bounded experimental 160 × 120 solid rendering, including
SinePow15 active DOF on FAST shadows, is handled by the separate solid preview
path on Linux and Windows x86-64). With `cam_dof`
zero or omitted, the loader accepts finite focus and blur parameters (including
legacy focal depth `cam_zpos`) and the
`BUBBLE` blur shape with `new_dof` omitted, `0`, or `1`, without applying depth of field. The sine, cosine, and tangent ports use the pinned Java angle reduction. The parity gate compares those functions against Java across small and large arguments, including near tangent poles. Supported variations accumulate in the order JWildfire loads them from
legacy XML. An explicit zero amount is still evaluated: a zero `blur` consumes
random draws, and a zero `curl3D` at a singularity can produce NaN. The gate
checks the singularity before projection, not as an image. The preview rejects
`pdj_a` through `pdj_d` without a `pdj` variation on the same transform;
JWildfire ignores those orphan attributes. Priority overrides and indexed variation names remain unsupported.
The pinned 9.20 reader ignores legacy `color_oversample`, `shading_shading`,
`sample_jittering`, `estimator_kernel`, `post_noise_filter`,
`post_noise_filter_threshold`, and `meta_info_uuid`;
these fields are accepted without interpreting their values. The adaptive filter visualizer must be off (`filter_indicator="0"` or omitted). The legacy XML `rotate` value is read in degrees, as in JWildfire.
`splits` accepts XY offsets (defaults 0.4 and 0.6) and four directional
shears (default zero). `gaussian_blur` consumes five seeded draws, even at
zero amount. Both honor preserve-Z.

`pre_blur` offsets affine XY before the ordinary variations, including on
final transforms. A zero amount still consumes random draws.

`elliptic` supports mode 0 (sign from Y) and mode 1 (seeded random sign,
the default). The precision mode is unsupported.

`radial_blur` uses a seeded four-draw rolling state and `radial_blur_angle`
(default 0.5). Planar `curl` takes `curl_c1` and `curl_c2` (defaults 0.1 and
0). Both honor preserve-Z.

`pre_crop` and `post_crop` apply before ordinary variations and before the
post-affine matrix, respectively. Their `zero` mode hides an out-of-bounds
point without stopping the orbit; crop-less transforms carry the hide flag
through to projection, including the final chain. The rectangular crop setters
clamp `zero` to [0, 1] after integer conversion and `scatter_area` to [-1, 1].
Crop variations accept only their native priorities: -1 for `pre_crop`, and
+1 for `post_crop`, `post_circlecrop`, and `post_point_crop`.

`bgxform` supports planar `swirl3D_wf` palette coloring in single-layer
`jwf-flame` documents with a solid or black gradient backdrop and default
saturation. Background transform weights must be greater than zero and at
most 4. `waves22` can precede `swirl3D_wf` in this background pass with
explicit `waves22_fx_priority="-1"`; active weighting fields and other
background variations remain unsupported. Foreground transforms accept the
observed inactive cellular metadata, plus affine `DISTANCE2` cellular color
weighting (squared Euclidean or Manhattan) on ordinary diffuse transforms.
Ordinary diffuse transforms can use affine Value or Perlin weighting with
color and jitter, and amount modulation on the supported runtime-amount
kernels. Active parameter modulation is limited to Eclipse shift in slot 1;
other active slots, final transforms, position input, and pre/post variations
are rejected.

Other active cellular channels, cellular position input, and final transforms
with active cellular color are rejected. Cubic fractal noise supports only FBM
color weighting at the incoming orbit position on ordinary diffuse transforms.
Nonzero intensities and unrecognized weighting settings still fail closed.

`waves2_radial` uses native priority and conditional preserve-Z. Foreground
`waves22` supports native priority and explicit `-1`, which adds to the live
affine coordinates before ordinary variations. `waves2_radial` fades its displacement between two radii. Foreground
`dc_carpet` reapplies the XY affine after its random offsets and overwrites
transform color; `NONE` retains the plotted palette color. Its `origin` defaults
to 1 and preserve-Z is conditional.

`dc_cylinder2` caches four seeded draws at initialization and consumes two
ordered draws per evaluation. It overwrites transform color from its updated
output coordinates. `offset`, `angle`, `scale`, `x`, `y`, and `blur` default to
0, 0, 0.5, 0.125, 0.125, and 1.

The foreground supports standard `inversion` with shape 5 or 6, or shape 4
(Rhodonea) when it selects a single ray and uses shape p-norm 2. A sole
Rhodonea variation on an ordinary transform can use affine simplex FBM
amount weighting; other active weighting settings are rejected. It also supports the
circular, static mode of `post_smartcrop` without edge, offset or scatter.

`separation` is supported with native priority and conditional preserve-Z.
`acosh`, `acoth`, `sqrt_atanh`, `bipolar`, and `eJulia` use Java-compatible
math on Linux x86-64 and are rejected on other platforms. `eJulia` defaults to
power 2 and rejects powers that round to zero.
`mobius_dragon_3D` supports ordinary and final transforms as their sole
ordinary variation, with supported pre/post variations allowed.

`scry` and `scry2` preserve Z only when their denominator is nonzero.
`pre_curl` modifies affine XY before ordinary variations, and `line` adds
a randomly sampled 3D segment point regardless of preserve-Z. Only native
priorities are accepted for these variations.

The CPU still importer accepts transform names and the legacy flame metadata
fields `meta_info_uuid`, `meta_info_author`, `meta_info_creation_time`,
`meta_info_comment`, and `meta_info_tags`. They do not affect rendering. Disabled layer `gradientEditor*Curve` metadata
requires the literal `_enabled="false"` flag, and is not accepted on the
`jwf-flame` root.

The pinned CPU reader ignores legacy `filter_comparison_line`, `orientation`,
`swarm_size`, `hue`, and `lightness` for stills. `de_curve` and
`de_comparison_line` are accepted only with no active density estimation.
Ordinary loads reject a nonzero `de_radius`. The opt-in corpus request fixes
effective `de_radius` to zero in both renderers without editing the input.
`SINEPOW10` is supported at explicit spatial radius zero in fixed filter modes.

`nBlur` supports interpolated unstriped polygons of 3–256 edges (values below
3 clamp to 3), including holes, circumcircle, equal blur and linear width
adjustment. Stripes and exact rejection sampling are unsupported.

`julian` uses an explicit `julian_power`, rounded as in Java; zero and
powers without a representable absolute value are rejected. Optional
`julian_dist` defaults to 1. An omitted power invokes Java’s unseeded
random default and is unsupported.

`julia3D` requires a nonzero explicit `julia3D_power`. The original TINA0014,
TINA0019, and TINA0024 omit it, so the gate makes temporary copies pinning
powers 2, −3, and 5 respectively. Java normally initializes omitted power
with `Math.random()`, outside the seeded sampler. The comparisons establish
parity at those explicit powers, not repeatability of unmodified Java loads.
The gate records the original and modified input hashes.

`color_type="DIFFUSION"` updates the palette index; `NONE` carries the
previous color (initially black). Missing or `UNSET` means diffusion on
ordinary transforms and none on final transforms. Finals may change the
plotted color without changing the orbit color. Other modes are rejected. A supported variation may explicitly specify its
native `*_fx_priority`. Apart from the documented Waves22 pre-stage override,
non-native priorities and priority fields without their corresponding variation
are rejected.
For ordinary and final transforms, `material` and `material_speed` may be
omitted or set to finite zero. Nonzero material settings and solid rendering
remain unsupported.

The `chaos` attribute takes one nonnegative multiplier per ordinary transform,
in XML order. The previous transform’s row multiplies the destination weights
before selection. Omitting a row leaves all multipliers at one. An explicit
row must have a finite positive effective total; partial and zero-total rows
are unsupported.

Ordinary and final transforms may specify six finite coefficients per
plane, in the same order as XY `coefs`. Post-affines act on accumulated
variation output; the XY-only path leaves Z unchanged. Both affine stages
are skipped if all their planes are within `1e-8` of identity. `yzCoefs` and `zxCoefs` add YZ and ZX pre-affine
planes; `yzPost` and `zxPost` add post-affine planes. The full path applies
active XY, YZ and ZX linear parts in that order, then adds all plane
translations, including those from planes within the identity tolerance.
Ordered `finalxform`
elements run on a plotting copy after each ordinary sample, never during
warmup or as orbit feedback. They start with the ordinary point’s RGB color
and use the same RNG stream. A final `chaos` row is validated for length
and finite nonnegative values but does not affect selection or plotting.
A zero-total row is allowed only on finals.

A `jwf-flame` may contain one to 16 visible layers in XML order, each with its
own palette and ordinary and final transforms. Layer weight scales RGB, while
density below one gates attempts with probability density squared. Both default
to one and must be in `0..=1`. The seeded worker shares its RNG across layers,
completes whole layer rounds, and flushes per-layer batches into a single raster
in Java production order. Hidden layers are not supported. The `Sampler` trace
API traces the first layer in isolation; use a render request for the full scene.

The output size is twice the source size. The CPU renderer uses
JWildfire’s default Mitchell Smooth filter for color and Gaussian filter for
intensity at legacy `filter="1.0"`. Radius 0 or a missing `filter` attribute
keeps the prior unfiltered preview behavior; the missing-attribute case does
not reproduce Java’s preference default. Spatial `oversample` accepts integers
1 through 3 (default 1). It changes the subpixel raster, not the output image
size. Explicit `GAUSSIAN` and `MITCHELL` accept radii from 0 through 1 and
use kernel-specific padding. For these two kernels the type may be omitted
or set to `GLOBAL_SMOOTHING` or `GLOBAL_SHARPENING`. Explicit `MITCHELL_SMOOTH`
at radius 0.75 accepts only `GLOBAL_SHARPENING` or omission. Fixed filter
thresholds must be finite and are unused. Radius 0 has no filter taps. With filtering disabled,
reconstruction sums the tone-scaled subpixels;
with filtering enabled, the kernels operate on the subpixel grid. Other
kernels and filter-indicator overlays are not supported. At radius 1,
`filter_kernel="MITCHELL_SINEPOW"` enables adaptive reconstruction from the same padded
raster. It accepts `filter_type="ADAPTIVE"` (or omitted), `filter_sharpness`
(default 4.0), and `filter_low_density` (default 0.025). It selects SinePow10
for sparse or smooth areas and Mitchell Smooth for detail; empty selector bins
use the primary filter. This does not change projection jitter.

Tone controls include `contrast`
(positive, default 1), `low_density_brightness` (nonnegative, default 0.24),
and `vibrancy` (default 1, quantized and clamped by Java’s 256-step rule).
`gamma` and `gamma_threshold` accept finite nonnegative values. Zero gamma
uses exponent zero; a zero threshold disables the low-intensity blend.
`saturation` accepts finite values (default 1). It adjusts composited 8-bit
RGB in HSL after background blending, including the RGB bytes of transparent
background pixels. It leaves alpha and the raster unchanged.
The `white_level` setting (finite and positive, default 220) sets the
log-density normalization without altering palette accumulation.
The loader accepts explicit `estimator_enabled="0"`; active estimation is
unsupported. In contrast to tone controls, `smooth_gradient="1"` changes the
raw raster by interpolating adjacent palette colors. Set it on a legacy flame
or on individual layers, not on the root of a layered document. A layer can
carry disabled hue, saturation and luminosity gradient-editor curves; its
serialized RGB palette remains authoritative. Enabled editor curves and
unknown fields remain unsupported.

`background="r g b"` sets one solid color (black by default). Values are
scaled by 255, rounded, and clamped. `background_type="GRADIENT_2X2"`
interpolates `background_ul`, `background_ur`, `background_ll`, and
`background_lr` in output-pixel coordinates. `GRADIENT_2X2_C` also uses
`background_cc` and JWildfire’s quadrant split. Omitted colors are black.
`background_image` overrides the solid color or gradient with a local RGB8 or RGBA8
PNG (each axis 2–4096 pixels; no animation or tRNS). For RGBA8, Java’s
8-bit alpha conversion changes the sampled RGB, but backdrop alpha is
not used as output alpha. The CLI resolves relative
paths beside the flame file and reports missing or unsupported assets. Library
callers using XML-only parsing bind an image before resolving a render.
`bg_transparency="1"` makes the CLI write a
straight-alpha RGBA PNG. `fg_opacity` defaults to 1 and changes alpha
without premultiplying RGB. On a colored background, JWildfire adds the
backdrop contribution to RGB even in RGBA output; fully empty pixels keep
the backdrop RGB and have alpha zero. Library callers can explicitly select RGB8
with `ResolvedStill::render` or RGBA8 with `ResolvedStill::render_rgba`,
regardless of the document’s PNG preference.

The parity gate uses the originals TINA0010, TINA0004, TINA0006, TINA0008, TINA0011, TINA0021, TINA0009, TINA0018, TINA0013, TINA0016, TINA0003, TINA0001, TINA0007, TINA0005, TINA0015, TINA0023, TINA0025, TINA0032, TINA0002, TINA0012, TINA0017, TINA0020, TINA0022, and TINA0026
from the validated JWildfire 9.20 source export, not copies in this repository. To run the scene
check separately with JDK 8 and a clean checkout of the pinned revision:

    JAVA_HOME=/path/to/jdk8 scripts/check-cpu-scene /path/to/JWildfire

The probe uses Java model decoding, transform tables, point transforms, view
projection and raster accumulation. It compares decoded values, 256 points and
all occupied bins in that window per scene, without filtering or antialiasing.
The synthetic trace checks variation order, explicit parameters, and independent rolling random state for two `blur3D` transforms. Each `blur3D` initializes four draws from the seeded stream in xform order, before the initial point is drawn. Matching the seeded blur probes does not establish repeatability of the default Java renderer.
For every scene listed above, Java and Rust independently generate seeded
padded rasters at the original quality with radius-1 filtering. The gate compares every bin’s
count and float sums bit-for-bit, then compares every decoded RGB pixel.
For each scene it rejects a modified bin and checks that bypassing the filter
changes the image. The unfiltered TINA0010 path still uses a shared raster
and rejects a one-channel mutation. Successful runs retain the rasters,
images, differences, and provenance. The probes use one seeded stream with
sampling antialiasing disabled; they do not test thread or RNG scheduling.

## Quality-500 parity

    JAVA_HOME=/path/to/jdk8 scripts/check-cpu-scene --quality-500 /path/to/JWildfire

This opt-in mode replaces the standard image comparisons with TINA0027–0031 and
TINA0033. Each uses 311,688,000 samples at the original quality of 500, with a
936×666 padded raster and 932×662 output. The ordinary preview retains its
200,000,000-iteration cap; the high-budget path is fixed to this layout and quality.
The gate compares every padded bin and RGB pixel and checks that the ordinary cap
rejects the same request. Push and PR CI keep the standard gate.
