# Flame editor prototype (Linux X11, Windows x64 build) (#223)

Build from source and open an ordinary flame on Linux X11:

```sh
cargo run --locked -p rwildfire-desktop -- fixtures/translation-only.flame
```

The shared egui/eframe editor modules also compile for Windows x64. They use
the same document and editor code for opening, editing, undoing, and saving
copies, but previews are unavailable in this slice. The Windows GUI path has
not been run or observed here:

```powershell
cargo run --locked -p rwildfire-desktop --target x86_64-pc-windows-msvc -- fixtures\translation-only.flame
```

The solid demo is `fixtures/solid-waves22.flame`. Give no argument to start with an empty window; choose **Open…** (`Ctrl+O`) and enter a local path, or drop a file on the window. Select an ordinary transform in the sidebar, then drag its crosshair on the canvas. The guides show the transform's affine XY plane, not the camera projection. Dragging edits the two planar translation coefficients, and releasing commits a single undo step (`Ctrl+Z`).

**Save copy…** (`Ctrl+S`) writes a new file without overwriting any existing path, including the opened file. The editor keeps using the original location to resolve relative backdrop paths. Copies do not bundle those assets. XML is never regenerated; everything except the changed translation tokens stays as opened. A document can be saved even if the CPU renderer rejects its preview. The UI shows the error instead of falling back silently.

**Cancel preview** or `Esc` cancels the queued or running render. During a drag, `Esc` instead abandons the uncommitted gesture. **Refresh** starts a fresh job. Rendering runs on one OS thread and coalesces pending requests; only the newest noncancelled result can reach the canvas. While waiting, the previous completed preview may remain visible, dimmed and labelled. The ordinary preview uses the existing Linux corpus mode (density radius zero and denoising off). The experimental solid path is the existing fixed 160 × 120 FAST-shadow corpus slice on Linux x86-64. Cancellation is cooperative; a solid raster resolve or shading stage may finish before the worker stops.

## Platform and packaging

The Linux runtime is tested on Ubuntu 24.04 x86-64 with Xvfb and software
OpenGL (Mesa). Building requires Rust stable compatible with eframe 0.38,
Cargo, and the locked dependencies. Running on Linux requires an X11 display,
X11/XKB libraries (including `libxkbcommon-x11-0` on Ubuntu), and an OpenGL
implementation. The Linux eframe features are `glow`, `x11` and
`default_fonts` with defaults disabled; system fonts, Wayland and wgpu are not
enabled.

Windows x64 uses the same editor modules with eframe features `glow` and
`default_fonts` (no x11, Wayland, system fonts, or wgpu). The CPU renderer
keeps its pinned Linux corpus contract. On Windows, `preview.rs` returns an
explicit unavailable error and the UI reports it; it does not substitute a
different numeric or rendering path. This is a build slice, not renderer
parity: the hosted Windows job compiles and tests the portable editor and
document contracts, but no Windows GUI, GPU driver, or rendered pixels have
been observed. No Windows package, installer, signing, prebuilt binary, or
font/asset bundle is produced. Dependencies and their embedded fonts keep
their upstream licenses.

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
`windows-latest`; the Linux job remains the only parity gate. No job uses
secrets or private assets, and the Windows job does not open a window or
produce a packaged release.

The Xvfb check needs `xauth`, `xdotool`, `ffmpeg` and Python 3. It uses actual mouse and keyboard events to open, edit, save and undo both demo flames. It checks the rendered pixels and the saved copies, and leaves before/after/undo screenshots under the printed `artifacts/desktop-demo.*` directory. Pass Java-authored versions of the same two demo scenes to check that workflow as well: `./scripts/check` exports them via the pinned Java writer as `*-java.flame` in its printed `whole-render.*` directory. Pinned Java's `DocumentInteropProbe verify ORIGINAL EDITED UNDONE X Y` can reopen the smoke outputs using the coordinates in the output directory.

The prototype does not implement full transform editing, animation, GPU fractal rendering, comprehensive solid support, or UI parity. Windows runtime gaps remain: no preview renderer, no exercised GUI/OpenGL path, no Windows backdrop/path smoke test, and no packaging or signing.
