# Flame editor prototype (Linux X11, Windows x64 build) (#223)

Build from source and open an ordinary flame on Linux X11:

```sh
cargo run --locked -p rwildfire-desktop -- fixtures/translation-only.flame
```

The shared egui/eframe editor modules also build for Windows x64. They use the
same document and editor code for opening, editing, undoing, and saving copies. Windows also renders a bounded ordinary CPU preview through the same
320-pixel, quality-12 desktop request. That preview uses an explicit
no-denoising parser contract: it never rewrites the raw XML, and by default a
document requesting OPTIX or OIDN is rejected instead of being resolved to
NONE. The toolbar's per-job **CPU no-denoising · OPTIX** choice
accepts and ignores known OPTIX metadata for that job; OIDN and unknown active
settings still fail closed. Solid previews remain unavailable on Windows. The
Windows GUI path has not been run
or observed here:

```powershell
cargo run --locked -p rwildfire-desktop --target x86_64-pc-windows-msvc -- fixtures\translation-only.flame
```

The solid demo is `fixtures/solid-waves22.flame`. Give no argument to start with an empty window; choose **Open…** (`Ctrl+O`) and enter a local path, or drop a file on the window. Select an ordinary transform in the sidebar, then drag its crosshair on the canvas. The guides show the transform's affine XY plane, not the camera projection. Dragging edits the two planar translation coefficients, and releasing commits a single undo step (`Ctrl+Z`).

**Save copy…** (`Ctrl+S`) writes a new file without overwriting any existing path, including the opened file. Linux previews use the original location to resolve relative backdrop paths. Windows previews refuse external backdrops without opening them. Copies do not bundle those assets. XML is never regenerated; everything except the changed translation tokens stays as opened. A document can be saved even if the CPU renderer rejects its preview. The UI shows the error instead of falling back silently.

**Export preview PNG…** writes the current ready CPU preview to a new RGB8 PNG. The export is bounded to the shown preview (at most 320 px on the longest edge for ordinary frames and 160 × 120 for the solid slice); it never re-renders, upscales, or produces a full-resolution production image, and it does not bundle backdrop assets. The button is enabled only while the ready frame still matches the current document revision, so a new drag, undo, open, refresh, cancellation, or failed render disables a stale export. Like **Save copy…**, the PNG is staged beside the destination and persisted with no-clobber semantics, so the opened flame, an existing output, or a symlink is never overwritten. The editor and the export module are shared with the Windows x64 build, where the same no-clobber export tests run for ordinary preview frames.

**Cancel preview** or `Esc` cancels the queued or running render. During a drag, `Esc` instead abandons the uncommitted gesture. **Refresh** starts a fresh job. Rendering runs on one OS thread and coalesces pending requests; only the newest noncancelled result can reach the canvas. While waiting, the previous completed preview may remain visible, dimmed and labelled. The ordinary Linux preview uses the existing corpus mode (density radius zero and denoising off). The ordinary Windows preview uses the same bounded request layout under the explicit no-denoising contract: density radius zero, raw XML preserved, known OPTIX metadata accepted and ignored only when the per-job **CPU no-denoising · OPTIX** choice is selected, unknown active denoiser settings rejected, and Java writer filter defaults accepted. Selecting or clearing the choice starts a new preview job; it never edits the document. The experimental solid path is the existing fixed 160 × 120 FAST-shadow corpus slice on Linux x86-64; Windows reports it unavailable without queuing a render. Cancellation is cooperative; a solid raster resolve or shading stage may finish before the worker stops.

## Platform and packaging

The Linux runtime is tested on Ubuntu 24.04 x86-64 with Xvfb and software
OpenGL (Mesa). Building requires Rust stable compatible with eframe 0.38,
Cargo, and the locked dependencies. Running on Linux requires an X11 display,
X11/XKB libraries (including `libxkbcommon-x11-0` on Ubuntu), and an OpenGL
implementation. The Linux eframe features are `glow`, `x11` and
`default_fonts` with defaults disabled; system fonts, Wayland and wgpu are not
enabled.

Windows x64 uses the same editor modules with eframe features `glow` and
`default_fonts` (no x11, Wayland, system fonts, or wgpu). The Linux CPU
preview keeps its pinned corpus contract. The Windows ordinary preview uses the explicit no-denoising
contract described above; it does not use the Linux corpus denoiser or
gradient-map fallbacks. Windows solid rendering remains
unsupported and is reported without queuing a render. This is not renderer
parity: the hosted Windows job compiles and tests the portable editor and
document contracts and runs a public synthetic ordinary-preview test natively.
That test observes Windows CPU pixels and determinism for one repository
fixture, not Java or cross-platform pixel equality. No Windows GUI, GPU driver,
or interactive Windows run is observed here. CI builds a Windows tester ZIP,
checks the extracted x64 executable for the expected Visual C++ runtime DLL
import and runs it with `--version`. The ZIP includes dependency, font, and
Rust library notices. It requires the separately installed [Microsoft Visual C++
x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). CI builds it offline from a separate source archive containing the
committed project and locked Cargo dependencies. On a successful [main parity
run](https://github.com/olympum/rwildfire/actions/workflows/ci.yml), look for the
`rwildfire-windows-x64-tester` artifact. It is available for 30 days when
explicitly requested by a maintainer. Keep both archives and verify them against
`SHA256SUMS`. There is no installer, signature, or GitHub release.

## Developer checks and demo

```sh
cargo test --locked -p rwildfire-desktop
cargo tree --locked -p rwildfire-desktop --target x86_64-unknown-linux-gnu -e features -i eframe
cargo build --locked -p rwildfire-desktop
LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s '-screen 0 1080x720x24' \
  bash crates/desktop/smoke-x11.sh fixtures/translation-only.flame fixtures/solid-waves22.flame
```

Windows x64 cross-check from Linux (no link step) and the same commands on a
Windows host:

```sh
rustup target add x86_64-pc-windows-gnu x86_64-pc-windows-msvc
cargo check --locked --workspace --all-targets --target x86_64-pc-windows-gnu
cargo check --locked --workspace --all-targets --target x86_64-pc-windows-msvc
```

```powershell
cargo build --locked -p rwildfire-desktop --target x86_64-pc-windows-msvc
cargo test --locked -p rwildfire-desktop -p rwildfire-flame-document --target x86_64-pc-windows-msvc
```

The Windows build is checked by `.github/workflows/ci.yml` on
`windows-latest`; the Linux job remains the only parity gate. The Windows
tests include `windows_ordinary_preview_renders_a_bounded_no_denoising_frame`,
which renders the public `fixtures/translation-only.flame` fixture natively
and checks the bounded frame, determinism, raw-XML preservation, default
rejection of active denoising, and acceptance of the same known OPTIX request
under the explicit per-job choice. `per_job_cpu_no_denoising_choice_accepts_optix_without_rewriting`
also checks on Windows that the choice preserves the document bytes and that an
unknown selector still fails closed. That is Windows runtime evidence for this
bounded path, not corpus or cross-platform pixel parity. No job uses secrets or private
assets; the Windows job does not open a window, render solid frames, or produce
a packaged release.

The Xvfb check needs `xauth`, `xdotool`, `ffmpeg` and Python 3. It uses actual mouse and keyboard events to open, edit, save and undo both demo flames. It checks the rendered pixels and the saved copies, and leaves before/after/undo screenshots under the printed `artifacts/desktop-demo.*` directory. Pass Java-authored versions of the same two demo scenes to check that workflow as well: `./scripts/check` exports them via the pinned Java writer as `*-java.flame` in its printed `whole-render.*` directory. Pinned Java's `DocumentInteropProbe verify ORIGINAL EDITED UNDONE X Y` can reopen the smoke outputs using the coordinates in the output directory.

The prototype does not implement full transform editing, animation, GPU fractal rendering, comprehensive solid support, or UI parity. Windows runtime gaps remain: no solid preview, no exercised GUI/OpenGL path, no Windows backdrop/path smoke test, no interactive DPI or path validation, and no distributable package or signing. The ordinary CPU preview has native test evidence for one synthetic fixture only.
