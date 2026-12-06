# Windows 11 x64 desktop acceptance

Use a Windows 11 x64 machine with a working OpenGL driver and a signed-in interactive desktop. A GitHub-hosted CI job is not an interactive Windows 11 test. The portable editor archive contains no user projects. Keep the project, copied flames, render outputs, and screenshots that show the project outside public Git, CI, or release assets.

1. Record the archive SHA-256, commit, Windows build, graphics driver, and display scaling. Extract into a local path with spaces. Launch the editor, then open a separately stored copy of the unchanged acceptance flame using **Open…**. Record 150% scaling (or another non-default value) and check text, hit-testing, and the canvas.
2. Select **CPU no-denoising · OPTIX**; require a ready preview. Drag the first ordinary transform and wait for the edited preview. Save a new edited copy. Undo once, wait for a ready preview and save an undo copy. Require the undo copy to be byte-identical to the original. Check the edited copy differs only in the two translation tokens; reopen both copies in pinned Java.
3. Start a fresh preview and cancel while it is queued or active. Confirm no canceled frame reaches Ready and export is disabled. Start a fresh render and export the ready preview to a new PNG. Check it decodes at preview size; confirm a second export to the same path does not overwrite it. Keep the footage local, or record a separate demo using only a repository fixture.

## Seeded CPU capture (separate from GUI preview)

Use the Rust capture example and the JWildfire 9.20 Java probe compiled from the same probe checkout and pinned upstream revision. Invoke them on the unchanged flame with a new output prefix for every run. On Windows run both Java references in distinct JVMs with fresh user-home directories, using the platform classpath separator (semicolon). The pinned upstream commit is `2a26806eb7487ea60eb3b1a554c8a73120d54343`; with a clean checkout there, compile the probes with JDK 8 and use the compiled output, upstream `src`, `resources`, and `lib/*` on the runtime classpath. Use quoted paths and do not silently substitute Linux references for Windows captures.

For example, Rust: `cargo run --release --locked -p rwildfire-cpu --example capture_whole_render -- <input> <prefix> 320 180 20 741103597 0.25 0.5 --cpu-no-denoising`. Java: `java -Djava.awt.headless=true -Duser.home=<fresh-home> -cp <pinned-classpath> WholeRenderProbe <input> <prefix> 320 180 20 741103597 0.25 0.5 --cpu-no-denoising`.

Compare bytes of the raster and decoded RGB independently: Java A against Java B, then Rust against each. In PowerShell, use `fc.exe /b` for each pair and require exit status 0. `Get-FileHash -Algorithm SHA256` can record evidence locally without publishing the files. Record the result and toolchain per OS. Do not compare archive bytes or PNG encoding as a proxy for decoded pixels. The GUI PNG uses preview settings and is not the seeded parity capture.
