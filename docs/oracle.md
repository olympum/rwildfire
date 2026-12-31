# Java reference oracle: primitives-v1

This document owns the Java half of the parity harness. The Rust comparator and
its trace/report contract live on the Rust side. The oracle executes the real,
unmodified upstream JWildfire classes; it does not translate formulas into a
second implementation, and no mock variation stands in for upstream code.

## Pinned reference

- Repository: <https://github.com/thargor6/JWildfire>
- Commit: `2a26806eb7487ea60eb3b1a554c8a73120d54343` (release 9.20)
- Suite: `primitives-v1`
- Seed: `123456789`

The checkout is external. Nothing from upstream is vendored into this
repository. `prepare` fetches the pinned commit into an ignored bare cache by
default, or accepts an explicit clean checkout with `--source`.

The solid-geometry replay feeds ordered projected samples into Java's native
solid raster and the Rust geometry component. It compares binary32 winning
depth and final normals, including present/absent flags, in every bin. The
trace includes sparse neighbors, degenerate geometry, farther samples, and
distinct binary64 depths that tie after narrowing to binary32. Final normals
use the winning world-space origins; the pinned Java finalizer overwrites
interim normals and does not apply the commented-out median filter.
This component is not connected to the public renderer yet.

On Linux x86-64, the solid AO replay compares every binary32 output bin in
both the direct and Gaussian-smoothed paths against two fresh single-worker
Java traces. The synthetic grid uses the dimensions and AO sampling settings
of the solid Waves22 corpus witnesses, with both sparse depth and missing
normals. This checks AO buffer generation, not the application of AO to
lighting or full solid rendering.

On Linux x86-64, the FAST shadow replay checks binary64 light projection and
receiver visibility against two fresh Java traces. It covers the 40,960-point
map warmup, the dropped initialization sample, subsequent depth updates, and
noncasting and partially shadowed lights. It does not enable Rust solid rendering.

On Linux x86-64 the solid camera oracle compares accepted scaled XY,
scaled depth and rejections against two fresh Java traces.
The oracle also checks exponent-two new DOF focus distances before float
raster narrowing. A separate half-power trace compares mixed-mode and
interpreted Java, including values that differ by one bit from square root.
The solid plot oracle starts from supplied world points and checks native
light and camera emission, including off-camera casters, receiver-only
points, jittered pixel positions, and RNG consumption. It does not cover
orbit generation or camera/light batch flush order. A separate direct check
runs the Rust orbit from the synthetic solid fixture and compares every
camera and light batch field and the flush order against repeated Java traces.
The same checker can compare original no-DOF FAST-shadow inputs and emit
Rust-generated batch files for replay. It derives the raster header from
the flame, without a Java trace. An explicit `OFF` or omitted shadow type
is the bounded no-shadow path: it allocates no light projection or shadow
map, writes `hasShadows` false with zero visibility slots, and shades at
full visibility, matching the pinned Java raster and decoded RGB. For opaque
no-DOF solids, `replay_solid_pixels --flame` likewise derives the shading
settings from XML. The experimental `rwildfire-cpu --solid-corpus INPUT.flame OUTPUT.png`
mode exposes the same fixed Linux x86-64 contract (160×120, quality 20,
seed 741103597), with either inactive DOF or new exponent-two focus using
SINEPOW15. It does not change ordinary preview behavior.

## Editable flame interoperability

The whole-render gate asks pinned Java to write an ordinary and a solid flame.
Rust changes the first transform’s XY translation without reserializing the XML,
saves it, and saves an undo that must match the Java export byte for byte.
The pinned Java reader then checks both saved files. A separate negative control
substitutes the unedited export and must fail the affine check. This proves file
interoperability for those edits, not rendering or desktop workflow parity.

## Production CPU stills: whole-render-v84

On Linux x86-64, `solid-waves22` first checks pinned Java repeatability. It
captures two fresh JVMs. A Waves22 mode control changes solid occupancy and
decoded RGB. Disabling AO or FAST shadows must change the corresponding
raster fields and decoded RGB without changing other raster fields. Two
explicit OFF captures and an omitted-mode capture agree. Rust matches their
padded raster and RGB, supports FAST and SMOOTH shadows, rejects unknown shadow types, and limits batch capture to FAST.
A shadow-free derivative applies `pre_zscale` to nonzero affine Z. It must
change both raster and decoded RGB, repeat across two Java captures, and
match Rust exactly. This slice admits native priority −1 on ordinary
shadow-free solid transforms without weighting fields; priority overrides
and FAST placement fail closed. A second shadow-free derivative checks
`inflateZ_1` with an explicit enforced post priority of 1, using the
accumulated XY rather than affine XY. It must change raster and RGB and
match two fresh Java captures. Ordinary non-post placement, FAST and
weighting are refused. A third shadow-free derivative checks native-priority
`blob3D` with both default and explicit `low`, `high`, and `waves`
parameters. Both variants must change raster and RGB, differ from each
other, and match two fresh Java captures. Non-zero priority, FAST, final
or non-solid placement, weighting, and orphan parameters are refused.
The explicit `--solid-no-denoising` witness runs on both Linux and Windows
x86-64 via `--cpu-only`, verifying FAST shadows with OPTIX metadata, SMOOTH shadows, plain
OFF shadows, shadow-free `blob3D`, and active SinePow15 DOF against two fresh
pinned Java captures while rejecting negative smooth radii, unsupported shadow types, and OIDN.

An isolated build adds read-only hooks to the native raster calls. Its two
batch traces must agree, and both instrumented captures must match the
uninstrumented native raster and decoded RGB. Rust uses the recorded camera
and light batches to independently build the entire native-format raster.
The shading probe invokes native per-bin lighting on the replayed raster
and on AO-off, shadows-off, and lighting edge controls (distinct materials
and channel balances, grazing specular angles, and NaN AO). Rust matches the weighted COSA RGB
contributions before filtering and tone mapping. Rust does not yet generate
these batches from a flame. The pixel replay applies solid filtering and
tone mapping, comparing decoded RGB from the replayed fixture raster and
a Gaussian/2× oversampled control. A separate twice-captured control adds
single-worker SinePow15 post-DOF, including filtered distances and bokeh.
Transparent output, other bokeh kernels, and background transforms are
outside the replay.

Use the existing WholeRenderProbe arguments with `--solid` in place of
`--corpus` for an enabled solid flame. This mode writes `.solid` instead of
`.raster` and writes PNG and decoded RGB/RGBA as usual. The solid file has
three big-endian u32 values (padded width, padded height, light count), then
row-major bins. Each bin contains five one-byte flags (solid color, normals,
SSAO, material, shadows), followed by ten big-endian f64 values (solid RGB,
normal XYZ, depth, AO, material, DOF distance), then one big-endian f64
visibility per light in document order. Absent shadow data is written as zero
per light. Count occupied bins using the solid color flag, not density hits.

On Linux x86-64, `complex-branches` checks `acoth` and `sqrt_atanh` in
exact coordinate traces and pitched production stills with and without AA.
The Java coordinate probe initializes preserve-Z from the flame. The
`fractional-preserve-z` coordinate fixture guards this setting with three
transforms weighted 1, 1, and 0.2. Omitting preserve-Z changes z during
warm-up and can change which transform is selected at the first trace point.

`lazysusan` exercises inner twist, outer expansion, and preserve-Z.
`fallback-gradient-map` checks the pinned Linux corpus behavior for a missing
Windows map filename. Omitting the map preserves hit totals but changes raster
colors and decoded pixels.

`cubic-color` combines cellular color weighting with cubic FBM evaluated
at the incoming orbit position. The Java controls distinguish it both from
disabled cubic coloring and from affine-coordinate sampling.

The `affine-value-*` and `affine-perlin-*` probes exercise amount, color,
post-affine jitter, and Eclipse shift independently. Each disables just its
target effect and requires both raster and decoded pixels to change.

`cellular-color` exercises squared Euclidean and Manhattan DISTANCE2 noise
on affine coordinates, with color updates after the variations.

`circlize-modulus` exercises both directions of native paired Circlize,
including non-unit interpolation, and ordinary Modulus with preserve-Z.
`weighted-rhodonea` exercises a single-ray inversion with affine simplex FBM
amount weighting; the CPU scene gate separately compares 16,384 noise samples.

`waveblur` exercises its ordered draws, angle bands, direct color, and
exponential Z damping.

`bipolar-ejulia` exercises multiple-turn Bipolar wrapping, ordinary eJulia
with default power, and final eJulia with a negative power on Linux x86-64. The CPU scene gate
also compares eJulia’s pinned `acos`, `sinh`, and `cosh` bit patterns over
seeded and boundary inputs.

`pre-waves22` exercises foreground priority -1, conditional affine Z, and
Acosh’s seeded sign choice.

`bwraps7` exercises cell-local distortion, gain normalization, and twist.

`waves2-radial` exercises the radius-dependent fade, independent axes, and
conditional preserve-Z under camera pitch.

`dc-carpet` exercises direct palette color, the second affine application,
and conditional preserve-Z. `dc-cylinder2` exercises its four cached seeded
draws at initialization, two ordered draws per evaluation, and direct palette
color from the updated output coordinates. `foci` exercises the ordinary
orbit and `affine-perlin-cylinder` combines Foci with the direct-color
cylinder under amount weighting. `csin-final` checks final-transform
raster and pixels, not bitwise transcendental coordinates or orbit feedback.

`affine3d` exercises both Java shear paths, three-axis rotation and translation,
signed scaling, parameter defaults, and additive composition with Linear3D under
a pitched camera. The fixture is synthetic and independent of motion rendering.

The motion-packets fixture exercises two-key yaw and bank envelopes, packet
weights, a shared random stream, and density normalization. The CPU slice
accepts up to 32 shutter packets for ordinary single-layer flames; other
motion curves and layered or solid motion remain unsupported.

`waves22` exercises distinct frequencies, fractional CPU mode and power conversion,
conditional preserve-Z, and Xerf under camera pitch.

`background-swirl` exercises two palette background transforms, integer ARGB
packing, circular `post_smartcrop`, and inversion shapes 5 and 6 on the
foreground. Omitting the enforced-pre background Waves22 alone must change
RGBA without changing the foreground raster. Omitting both
background transforms must preserve the foreground raster but change RGBA.

`crop-hide-carry` checks hide propagation from a pre-crop through crop-less
orbit and final transforms. Out-of-range `zero` and `scatter_area` inputs
match their clamped Java controls; scatter differs from hide in both raster
and RGB.

`orbit-recovery` checks Java’s nonfinite-orbit warm-up against the shared
production RNG across two layers, with and without projection jitter.

`w-boundary` exercises all four boundary terms, the unchanged-exterior path,
and preserve-Z under pitched projection. `w` requires explicit angle and
hypergon values because JWildfire chooses their defaults randomly.

The ordered orbit trace covers ordinary YZ/ZX pre- and post-affines, including
sub-tolerance translations on flat and full paths. `preserve-z` covers
final-transform affine planes under 3D projection. `final-chain` checks
that omitting final chaos rows leaves the Java raster and RGB unchanged.
The ordered orbit and `preserve-z` final also exercise `separation`.
`smooth-palette` checks interpolated RGB and NONE-final color carry; `layer-rounds` mixes a smooth layer with discrete layers at fractional weights.
`post-stages` checks the post spherical map, the point crop’s saved
coordinates and color, axis reflection and palette shifts, and circle scattering.
The ordered orbit and pitched `preserve-z` still check Glynnia, Waves2,
Square, Möbius, and the post-variation Flatten operation.
The ordered orbit checks Möbius Dragon coordinates and scalar color. The
`mobius-dragon` still covers preserve-Z, zero and clamped iteration counts,
and scalar color carried from a NONE final into a DIFFUSION final.

The RGBA background fixture compares zero gamma, zero threshold, and both
at zero against Java. Each must change the decoded RGBA but not the raster.

After preparing the pinned source, run `python3 tools/check_whole_render.py`
(or append the path to a clean pinned checkout). The standard gate also runs it.
The probe calls unmodified Java's `FlameRenderer.renderFlame` in production mode
and retains its padded float/int raster. It encodes the output to PNG and
compares decoded RGB, not PNG container bytes.

TINA0010 (linear) and TINA0012 (includes blur3D) run at 160×120, quality 20,
with the source filter radius and oversampling (1). The probe sets the average
axis scale for the requested dimensions and disables legacy density estimation
(which the source flames enable). It uses one worker and seeds the shared
Marsaglia factory entry `MARSAGLIA#0` before constructing the renderer. Every
capture has a fresh JVM and empty preference home. Each scene's two captures
must have identical bins and RGB; a third capture at quality 21 must have more
hits and a different raster. The budget reported here is calculated from the
padded dimensions and requested quality, not a worker instrumentation counter.
For oversample O, round quality × padded raster area / O, then round up to
a complete layer round. The output stays 160×120. The oversample-2 fixture
uses radius 1 with a 326×246 raster; oversample-3 uses radius 0 with a
480×360 raster. The radius-1 oversample-3 fixture uses a 490×370 raster
and exercises rounding up from a fractional sample budget. The
`zero-radius-gaussian` fixture verifies exact unfiltered production output
even when the document explicitly selects Gaussian and smoothing thresholds.
`legacy-mitchell` (radius 0.75) and `legacy-gaussian` (radius 0.5) verify
kernel-specific padding and reconstruction at oversampling 3.
`legacy-mitchell-smooth` checks fixed radius 0.75 with four cells of padding
per edge and verifies that omitting the filter type matches explicit sharpening.
The `inactive-dof` fixture compares disabled camera blur in legacy and new
modes with omitted settings, including an explicit legacy focal depth. With
legacy blur active, changing focal depth must change the raster and RGB.
The `camera-translation` and `translation-only` fixtures cover camera position
with perspective and as the sole 3D activation, respectively. Removing each
position axis independently must change both raster and RGB. The `camera-bank`
fixture tests bank as the sole 3D activation, with `rotate` held fixed when
removing bank. The `perspective-alias` fixture pairs bank with roll, pitch, yaw,
and perspective. The `preserve-z` fixture combines depth-producing and planar
variations, including cylinder in the orbit and planar spherical in the
final transform. It also exercises Gaussian blur in the orbit and splits in
the final transform. The ordered trace checks polygon and circumcircle nBlur, and the preserve-Z
still checks a width-adjusted square nBlur final. It also covers planar curl, a stateful radial blur final, and a
negative-power, negative-distance planar JuliaN final.
The ordered orbit trace checks both power signs and default distance with
preservation off. Disabling preservation in the `preserve-z` fixture must change
the padded raster and RGB. Removing the same fixture’s depth-export settings
must preserve both in a color-only render.
The `neutral-fields` fixture compares explicitly neutral settings against
omitted defaults in Java, then against Rust. The elliptic fixture covers modes 0 and 1 with preserve-Z and a final
transform. An explicit mode 1 matches omission; changing mode 0 changes
the raster and RGB. The ordered-variation trace checks both modes at the
coordinate-bit level.

Complete and sparse disabled gradient editor curves must also match their
omission. It checks that profile names and
disabled post blur independently match omission, while positive blur radius
changes the raster and RGB. The white-level control compares
150 with Java’s default 220 and requires identical bins but different RGB.
Both `white-level` and `adaptive-mitchell` reset each RGB balance independently
and require a change only to that decoded channel, with identical raster bytes.
The white-level fixture also checks that zero transform color modifiers and speeds match omission,
and that active gamma, contrast, saturation and hue change raster colors and RGB. The 2×
`adaptive-mitchell` fixture also compares with a fixed Mitchell Smooth Java
control: the entire raster must stay identical while reconstructed RGB changes.
The `pre-blur` fixture verifies that explicit native priorities for `linear3D`
and `pre_blur` produce the same raster and RGB as omitting both priorities.
The `neutral-fields` fixture compares explicit `NONE` and its denoiser companion
fields against explicit `NONE` alone, without changing Java preferences. On
Linux the corpus-still path also checks `OPTIX`, `OIDN`, and the omitted default
against explicit `NONE` in Java, then compares each fallback with Rust.
The still and scene provenance records include host system and architecture.
Platform-specific checks report `passed` only after comparison and
`not_applicable` on other hosts. The Linux x86-64 jitter-log trace hash is
recorded only when the values were compared.
The adaptive fixture checks omitted versus disabled filter indicators and omitted
versus legacy color oversampling (`1` and `3`). Removing obsolete shading,
jittering, density kernel, post-noise and UUID attributes must preserve both
raster and RGB. Enabling the indicator changes RGB only. The same scene is rendered with its
document antialias settings (0.61/0.27) in both renderers and must differ
from the standard and disabled overrides. Disabled post-symmetry must match
omitted settings; switching to POINT must change the raster and RGB. Explicit
`mixer_mode="OFF"` must also match omission, while an active brightness curve
changes RGB without changing the raster. `tone-controls`
compares the opaque-black output with nondefault contrast, vibrancy, and
low-density brightness. Three Java controls reset one setting at a time;
each must preserve the raw raster and change the decoded image. The
`transform-opacity` fixture checks hidden, stochastic, and normal draw modes
with an RNG-consuming final transform. Removing ordinary opacity increases hits;
removing final opacity leaves raster and RGB unchanged. The
`transparent-alpha` fixture compares decoded RGBA, including clear and
semitransparent pixels. Resetting foreground opacity in Java must leave
the raster and RGB unchanged while changing alpha. The two
`solid-background` scenes compare RGB and RGBA with a colored backdrop.
Black controls must preserve the raster (and RGBA alpha) while changing RGB.
The `neutral-fields` RGB control sets saturation to 0.5: Java must change RGB
without changing the raster, and Rust must match both exactly. The
`solid-background-rgba` fixture compares saturation 1.23 with the omitted
default in Java: RGB must change even in at least one fully transparent
background pixel, while the raster and every alpha byte stay identical.
Rust must match the active RGBA capture exactly.
The gradient fixtures check four-corner RGB and center-point RGBA with the
same black-background control. Generated RGB8 PNG fixtures cover native-sized
and bilinearly resized image backgrounds. A resized RGBA8 PNG also exercises
transparent, partial, and opaque source pixels. Removing the image must change RGB
without changing the raster or alpha. The provenance records each PNG hash.

Artifacts, including PNGs, binary captures, per-process logs, and provenance with
input and output hashes, are kept under the reported ignored artifact directory.
Rust must match the Java padded bins and decoded RGB with legacy projection
jitter enabled (amount 0.25, radius 0.5) and disabled (amount 0). The legacy
preview API and CLI use the document’s jitter settings. This is controlled single-worker parity
for these fixtures, not reproducibility under Java's default worker and RNG settings.
The same comparisons also cover the repository-owned `chaos-transitions` fixture,
with nonuniform destination weights and an omitted (all-ones) row. The
`post-affine` fixture exercises an asymmetric XY matrix; `final-chain`
exercises ordered stochastic and nonlinear final transforms and both orders
of final color carry and diffusion. The all-NONE control confirms black
raster RGB before any palette lookup. `layer-rounds`
uses overlapping weighted layers with different palettes and densities to check
shared RNG, Java’s full-round budget and buffered raster addition order.

## Toolchain

A JDK 8 must be supplied by the caller. The oracle never downloads a JDK and
does not search package managers.

```sh
export JAVA_HOME=/path/to/jdk8
export PATH="$JAVA_HOME/bin:$PATH"
```

`JAVA_HOME` is preferred. If it is unset, `java` and `javac` are resolved from
`PATH`. Both must report version `1.8`; otherwise the command fails with exit
2. The observed runtime and compiler version strings are recorded in the
provenance sidecar.

## Commands

```sh
# Materialize and verify the pinned source in ignored .cache.
python3 tools/oracle.py prepare [--source /path/to/clean/JWildfire]

# Capture explicit evidence; never point verification at the committed fixture.
python3 tools/oracle.py capture --output artifacts/reference.json [--source /path/to/clean/JWildfire]
```

Exit status is `0` only after a complete, validated capture. Invocation,
toolchain, source, compilation, JVM, malformed-output, and protocol failures
return `2`. An empty probe stdout is a failure, never a pass.

The full local gate is:

```sh
./scripts/check [--source PATH]
```

See the [validation contract](validation.md) for the gate's exact steps,
artifacts, and failure rules. The gate prepares the oracle, captures twice into
a unique ignored `artifacts/check.XXXXXXXX` directory, and uses the Rust
comparator for fresh-to-fresh and committed-golden-to-fresh checks. Default
comparison is exact finite f64 equality per [ADR 0001](adr/0001-parity-evidence.md):
signed zero compares equal, cases match by ID independent of array order, and
the case sets and vector dimensions must match exactly.

A separate manual repeatability check may byte-compare two explicit captures;
this is stronger than the comparator contract and has held for the current
suite, but it is not the gate's acceptance criterion:

```sh
python3 tools/oracle.py prepare --source PATH
python3 tools/oracle.py capture --output artifacts/manual-a.json --source PATH
python3 tools/oracle.py capture --output artifacts/manual-b.json --source PATH
cmp artifacts/manual-a.json artifacts/manual-b.json
```

The committed fixture is not rewritten by verification.

Python orchestration tests:

```sh
python3 -m unittest discover -s tools/tests -v
```

## Source identity

`prepare` and `capture --source PATH` reject a checkout unless all of the
following hold:

- `HEAD` is the full pinned commit;
- `git status --porcelain` is empty, including untracked files (Git-ignored
  files are not source and are not part of the export);
- `git ls-files -v` contains only normal `H` entries, so
  assume-unchanged and skip-worktree flags cannot hide local edits.

After those checks, the source is exported with `git archive` from the commit
object into `.cache/source/<commit>/<digest-prefix>`. Java is compiled from
that export, never from the mutable worktree. The export contents are hashed
into `source_digest_sha256`; the commit tree object is recorded as
`source_tree`. A cached export is reused only when its recomputed digest
matches.

The default cache is an ignored bare repository at
`.cache/upstream/JWildfire.git`. A bare object store has no worktree whose
cleanliness could drift, so its provenance uses `source_check:
git-bare-object-v1`. No implicit source substitution occurs: a fetch failure
stops the command and tells the caller to pass `--source`.

Trust limit: this proves content identity relative to the local Git object
store and rejects ordinary and hidden worktree drift. It is not a signature and
does not defend against a locally tampered Git object store or Git binary.

## Build and execution

`capture` always compiles into a new unique temporary directory under ignored
`.cache/build`, invokes the JVM, and deletes the directory afterwards. No class
files from a previous capture are reused, so class-file freshness does not
depend on a stamp or timestamp.

Compilation uses:

```text
javac -encoding ISO-8859-1 -source 1.8 -target 1.8 -proc:none -nowarn \
      -cp <all pinned lib/*.jar> -sourcepath <export>/src -d <fresh>/classes \
      oracle/PrimitivesV1Probe.java
```

`javac` resolves referenced upstream source classes from the pinned export.
Probe output is a single JSON document on stdout. JVM diagnostics stay on
stderr.

The probe uses the upstream `MathLib` default, `FAST_MATH`. That choice is
recorded in provenance; the harness does not switch to `JAVA_MATH` for
convenience. Values are therefore tied to the recorded JDK 8 runtime and the
upstream fast-math implementation.

## Suite contract

The checked descriptor is `fixtures/primitives-v1.suite.json`. It pins the
probe path and digest, the exact case IDs, each case dimension, and the case
count. Capture refuses to write output when the probe case set is missing,
extra, duplicated, or dimensionally different. A probe change therefore cannot
silently rebaseline the fixture: the descriptor must change deliberately.

The suite intentionally contains 11 cases:

| Case | Values | Purpose |
| --- | --- | --- |
| `rng/marsaglia/seed-123456789/first-16` | 16 | Seeded upstream Marsaglia sequence |
| `variation/linear/preserve-z-false` | 3 | Deterministic, Z not preserved |
| `variation/linear/preserve-z-true` | 3 | Deterministic, Z preserved |
| `variation/sinusoidal/preserve-z-false` | 3 | Deterministic, transcendental math |
| `variation/sinusoidal/preserve-z-true` | 3 | Same, Z preserved |
| `variation/spherical/preserve-z-false` | 3 | Deterministic radial math |
| `variation/spherical/preserve-z-true` | 3 | Same, Z preserved |
| `variation/swirl/preserve-z-false` | 3 | Deterministic trig math |
| `variation/swirl/preserve-z-true` | 3 | Same, Z preserved |
| `variation/blur/preserve-z-false` | 3 | Stochastic, two context RNG draws |
| `variation/blur/preserve-z-true` | 3 | Same, Z preserved |

Every variation case starts a fresh `MarsagliaRandomGenerator` seeded with
`123456789`, creates a real `FlameTransformationContext(null, rng, 0, 0)`,
`Layer`, and `XForm`, calls `initOnce` and then `init`, and transforms the
fixed point:

```text
x = 0.3, y = -0.7, z = 0.45, amount = 1.25
```

Each case records the resulting `x`, `y`, `z`. The stochastic case consumes
RNG values through the context; a fresh seeded generator makes it repeatable.
No variation picks up ambient `java.lang.Math.random`.

The direct class list is deliberate: linear, sinusoidal, spherical, swirl, and
blur. The probe does not initialize the full variation registry, renderer, XML
model, or UI.

## Captures and provenance

Committed evidence:

- `fixtures/primitives-v1.json` — the numerical reference capture.
- `fixtures/primitives-v1.suite.json` — the checked case/dimension contract.
- `fixtures/primitives-v1.provenance.json` — runtime and source identity for
  the committed capture.

For output `artifacts/reference.json`, the sidecar is
`artifacts/reference.provenance.json`. The sidecar contains:

- full upstream commit, source URL, suite, seed;
- source cleanliness, check method, Git tree object, source export digest;
- checked probe path and SHA-256, checked descriptor path and SHA-256;
- Java version and full `java -version` lines, `javac` version;
- `math_library: FAST_MATH`, oracle protocol, build mode;
- `reference_sha256`, binding the sidecar to the exact capture bytes.

Tracked provenance contains no host absolute paths. The provenance is not a
signature; it is a reviewable record of what the local toolchain observed.

## Repeatability and rebaselining

Independent captures of the same suite, source, probe, descriptor, and JDK
have produced identical JSON bytes in the observed JDK 8 runs. The gate's
contract is the exact finite-f64 comparison described by ADR 0001, not byte
identity. `fixtures/primitives-v1.provenance.json` records the byte hash of the
committed fixture and the runtime that produced it.

To change the oracle deliberately:

1. Change the probe and/or checked descriptor in a reviewed commit.
2. Run `capture` to a scratch path, never over the fixture.
3. Inspect the complete numerical diff and the new provenance.
4. Copy the reviewed capture and sidecar into `fixtures/` in a separate,
   explicit change.
5. Re-run independent captures and the full gate.

Never rebaseline merely because a candidate differs. A mismatch is evidence
until source, suite, probe, and runtime identity are all accounted for.

## Known limitations

- Isolated probes validate the instrument; they do not establish whole-render,
  image, workflow, or feature parity.
- Five directly instantiated variations from one fixed point and one seed do
  not cover the full registry, parameter ranges, or transform ordering.
- Stochastic coverage is one blur probe per preserve-Z state. It proves seeded
  context RNG consumption for those calls, not statistical behavior.
- No XML/model semantics, parent curves, animation, desktop workflow, GPU
  backend, serialization, or third-party extension behavior is exercised.
- The probe does not run the renderer's XForm affine pipeline or thread
  scheduling; it calls the variation lifecycle directly with real upstream
  objects.
- Numerical values can depend on JDK and upstream `FAST_MATH`; provenance
  records the observed toolchain rather than promising cross-JDK identity.
- The source check verifies a clean Git worktree and hidden index flags, then
  archives the commit. It does not prove the Git binary or local object store
  is uncompromised.
- Symlinks and hardlinks in the upstream archive are rejected rather than
  extracted; the pinned tree currently contains neither.
