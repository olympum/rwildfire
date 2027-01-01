# Windows x64 package notices (generation candidate)

The Windows CI package includes these notices and creates a separate project
source archive from the exact built commit and its locked Cargo dependencies.
Both remain runner-local unless a maintainer records paired-archive distribution
approval for the exact main commit in the repository variable
`WINDOWS_TESTER_REVIEWED_SHA` and explicitly dispatches `tester_download`.
Both platform checks must pass. The upload is one unsigned tester artifact,
not a GitHub release. Neither archive includes private projects or renders.

## Rebuild from source

Use the Windows x64 MSVC Rust host toolchain recorded in the binary ZIP's
`SOURCE.txt` and Visual Studio Build Tools with the C++ toolchain and
Windows SDK. Extract the source archive, open PowerShell in its `rwildfire`
directory, and run:

```powershell
rustup target add x86_64-pc-windows-msvc
cargo --config 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=-crt-static"]' build --offline --locked --release -p rwildfire-desktop --target x86_64-pc-windows-msvc
cargo --config 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=-crt-static"]' build --offline --locked --release -p rwildfire-cpu --bin rwildfire --target x86_64-pc-windows-msvc
```

Except for the source override below, the archive carries unmodified,
checksum-verified crate payloads fetched by
a clean Windows x64 release build. Its local registry also carries the locked
index rows needed for workspace resolution, without including every target's
crate payload. See `source-registry.json` for the exact shipped payloads.
CI builds the packaged executable offline from the extracted archive and an
empty Cargo home. This archive is not intended for other targets or workspace
test suites. Install Rust and Microsoft build tools before going offline.
Java is needed only for parity validation.

The native packager checks the fetched payload names against
`packaging/windows/source-notices/payloads.txt`. Each original archive must
also match the Cargo.lock checksum. This guards the source scope, not the
binary dependency graph. The source-only `egui-wgpu 0.38.0` package has no
license files in its crate archive; the source companion supplies the
[MIT and Apache-2.0 texts](https://github.com/emilk/egui/tree/21a8dcf42b84f2e8cbdcfd8b2b414488535d0d67)
from its pinned upstream revision under `packaging/windows/source-notices/`.
Update and review these source inputs when changing the packaged payload set.

The companion supplies `libloading 0.8.9` through a Cargo path override, with
its ISC license and all files from its checksum-pinned crate except the two
unused prebuilt test fixtures `tests/nagisa32.dll` and `tests/nagisa64.dll`.
The original crate archive is not included. The registry row and Cargo.lock
are unchanged; omission hashes are recorded in `source-registry.json`.
The Windows x64 MSVC import library from `windows_x86_64_msvc 0.52.6` remains
in its crate because the editor needs it to link.

## What is here

| Path | Purpose |
| --- | --- |
| `THIRD-PARTY-NOTICES.txt` | Generated candidate notice for the Windows x64 desktop executable. |
| `packaging/windows/about.toml` | cargo-about 0.9.3 config: accepted licenses and the `x86_64-pc-windows-msvc` target. |
| `packaging/windows/font-licenses/` | Explicit, verbatim font license texts and their SHA-256 manifest. |
| `packaging/windows/license-texts/` | Verbatim upstream license/copyright texts and provenance for cargo-about fallback entries. |
| `scripts/generate-windows-notices` | Deterministic generator and `--check` gate. |

The notice covers the locked dependency graph of `rwildfire-desktop` for
`x86_64-pc-windows-msvc`, plus the font software embedded by
`epaint_default_fonts` 0.38.0. It is rendered from cargo-about's JSON output,
not from a hand-maintained crate list.

## Generate and check

Install the pinned tool. The `cli` feature is required; without it the
`cargo-about` binary is not installed:

```sh
cargo install cargo-about --version 0.9.3 --locked --features cli
```

Then, from the repository root:

```sh
scripts/generate-windows-notices
scripts/generate-windows-notices --check
scripts/generate-windows-notices --offline --check
```

`--check` regenerates the notice in memory and exits non-zero if
`THIRD-PARTY-NOTICES.txt` is stale. It is intended for a developer or a
future CI job; this change does not add it to CI.

`--offline` passes `--offline` to cargo-about and `cargo tree`. The
18 fallback entries are resolved from the vendored files under
`packaging/windows/license-texts/`, so offline generation does not fetch any
upstream repository. The first run on a fresh host still needs the Cargo
registry cache because `cargo metadata` resolves every target of the
workspace, including crates that the Windows graph does not use. Run
`cargo fetch --locked` or allow one online generation.

The script accepts `--cargo-about PATH` and `--cargo PATH` for hosts where the
tools are not on `PATH`.

## What the generator enforces

Generation exits non-zero if any of these fail:

- cargo-about is missing or is not exactly `cargo-about 0.9.3`;
- cargo-about or `cargo tree --locked -p rwildfire-desktop --target x86_64-pc-windows-msvc` fails;
- the cargo-about crate set and the `cargo tree` crate set differ;
- a third-party crate has no license expression, has `Unknown`/`Ignore`, or
  appears in no license text section;
- a license section has an empty SPDX id or empty text;
- a vendored fallback text is missing, empty, unlisted, or does not match its
  SHA-256 in `packaging/windows/license-texts/manifest.json`;
- a fallback use names a crate/version outside the Windows graph, a license
  outside that crate's declared expression, or a git revision that is not a
  full 40-character lowercase SHA-1;
- a fallback text has no use, or a use is duplicated;
- a canonical MIT text with the literal `<year> <copyright holders>`
  placeholder remains for a third-party crate;
- a font license file is missing, empty, or does not match its SHA-256 in
  `packaging/windows/font-licenses/manifest.json`;
- the `epaint_default_fonts` version in the graph differs from the manifest;
- `--check` finds that the checked-in notice differs from a fresh generation.

cargo-about also fails closed through `--fail` if its `accepted` list cannot
satisfy a license expression. Adding a new license to the graph therefore
requires a deliberate update to `packaging/windows/about.toml`.

The canonical MIT guard is deliberate: it makes a new MIT fallback fail until
someone adds an exact upstream text and provenance. There is no equivalent
hard failure for Apache-2.0 because an upstream Apache file can legitimately
contain the stock `[yyyy] [name of copyright owner]` placeholder. The two
Apache fallbacks in this graph are handled explicitly below.

## Resolved fallback entries

The earlier candidate used canonical SPDX text for 18 crate entries: 2
Apache-2.0 and 16 MIT. Those entries are now rendered from exact upstream
files. `packaging/windows/license-texts/manifest.json` records the origin of
each text; section 2 carries any source copyright addenda and section 4
repeats the per-crate provenance.

| Entry | License | Vendored text and origin |
| --- | --- | --- |
| `gl_generator` 0.14.0 | Apache-2.0 | `gl-rs-LICENSE.txt`; git `brendanzab/gl-rs` at `ea503e8d5fb6d73c6030e6191ce738cd3bf3433e`, `LICENSE` |
| `khronos_api` 3.1.0 | Apache-2.0 | `gl-rs-LICENSE.txt`; git `brendanzab/gl-rs` at `f150967b1c44ae888e6676f93f639ebc82771bdc`, `LICENSE` |
| `accesskit` 0.25.2 | MIT | `accesskit-LICENSE-MIT.txt`; git `AccessKit/accesskit` at `f3026222559c7f5f46d8f25cb7404de68eb149f0`, `LICENSE-MIT` |
| `dpi` 0.1.2 | MIT | `dpi-LICENSE-LIBM-MIT.txt`; crates.io package `dpi 0.1.2`, `LICENSE-LIBM-MIT` |
| `ecolor`, `eframe`, `egui`, `egui-winit`, `egui_glow`, `emath`, `epaint` 0.38.0 | MIT | `egui-LICENSE-MIT.txt`; git `emilk/egui` at `21a8dcf42b84f2e8cbdcfd8b2b414488535d0d67`, `LICENSE-MIT` |
| `libm` 0.2.16 | MIT | `libm-LICENSE.txt`; crates.io package `libm 0.2.16`, `LICENSE.txt` |
| `profiling` 1.0.18 | MIT | `profiling-LICENSE-MIT.txt`; git `aclysma/profiling` at `8271551172eb6fa4cba47369aedd93790c623df9`, `LICENSE-MIT` |
| `windows-link` 0.2.1, `windows-sys` 0.52.0, `windows-sys` 0.61.2, `windows-targets` 0.52.6, `windows_x86_64_msvc` 0.52.6 | MIT | `windows-license-mit.txt`; each crate's packaged `license-mit` file (byte-identical) |

cargo-about did not associate the packaged `dpi` and `libm` MIT files with
the declared MIT license: `dpi`'s `LICENSE-LIBM-MIT` scored 0.762, below the
0.8 threshold, and `libm`'s `LICENSE.txt` was detected as Apache-2.0 (0.915)
because it contains both the MIT grant for libm as a whole and an Apache-2.0
alternative for contributor code. The vendored files are the exact packaged
bytes. The egui family shares one pinned `LICENSE-MIT`; the five Windows
crates share one byte-identical packaged `license-mit`.

The Apache file shared by `gl_generator` and `khronos_api`, and
`accesskit`'s MIT file, have no copyright line in the upstream license file
itself:

- `gl_generator` and `khronos_api` use the Apache-2.0 text with the stock
  `[yyyy] [name of copyright owner]` placeholder. The notice adds the exact
  copyright lines from the pinned source headers and Khronos registry data.
- `accesskit` ships a `LICENSE-MIT` with no copyright line. The notice adds
  the exact copyright lines from `src/lib.rs` and `src/geometry.rs`, plus
  the authors listed for copyright purposes in the pinned `AUTHORS` file.

`accesskit` also states that `src/lib.rs` is derived from Chromium and that
`LICENSE.chromium` applies. That BSD-3-Clause text is outside the crate's
declared `MIT OR Apache-2.0` expression, so it is carried as a supplemental
upstream notice rather than folded into the MIT section.

## Local verification for this candidate

Observed on the Linux development host, not on Windows and not on a hosted
runner:

```text
$ cargo-about --version
cargo-about 0.9.3

$ scripts/generate-windows-notices --offline --cargo-about /tmp/cargo-about-0.9.3/bin/cargo-about
wrote .../THIRD-PARTY-NOTICES.txt (110 third-party crates, 3 workspace crates, 4 font license files, 7 resolved upstream texts, 1 supplemental notice)
Cargo.lock SHA-256: f0f85f82ceee61b6028bbea5384ebca616f529677ce3b8c434034ff40fc5fe87

$ scripts/generate-windows-notices --offline --check --cargo-about /tmp/cargo-about-0.9.3/bin/cargo-about
ok: .../THIRD-PARTY-NOTICES.txt matches the locked Windows graph
```

Before generation, each git origin revision in the manifest was compared with
the corresponding crate's `.cargo_vcs_info.json`; all 11 matched. Each
packaged-file origin was extracted from its `.crate` archive in the local
Cargo cache and matched the vendored SHA-256. All eight vendored text files
matched their manifest SHA-256 values. A second offline
generation was byte-identical to the first (`cmp` exited 0). The generated
crate set is 113 packages: 110 third-party crates plus the three
first-party workspace crates (`rwildfire-cpu`, `rwildfire-desktop`,
`rwildfire-flame-document`). That set matches the locked Windows desktop
`cargo tree` output.

Negative checks were also run:

```text
$ scripts/generate-windows-notices --check --offline --output /tmp/notices-stale.txt
error: /tmp/notices-stale.txt is stale; regenerate with scripts/generate-windows-notices
# exit 1

$ scripts/generate-windows-notices --offline --cargo-about /bin/true
error: cargo-about version mismatch: expected 'cargo-about 0.9.3', ...
# exit 1

# with packaging/windows/license-texts/libm-LICENSE.txt temporarily moved
error: libm-mit: missing license text file: ...
# exit 1

# with OFL.txt temporarily moved out of packaging/windows/font-licenses/
error: font license inputs do not match manifest: ...
# exit 1

# direct calls with a wrong SHA-256 and with a canonical MIT section
test: license text hash mismatch for libm-LICENSE.txt: expected 000..., got 3823...
canonical MIT text remains for demo 1.0.0; add an exact upstream text to packaging/windows/license-texts/manifest.json
# both raised GenerationError
```

## Refresh the packaging inputs

Regenerate and stage the notice, any changed manifests or lockfile, and the
notice-generation inputs. Rebuild the package binding list from staged blobs:

```sh
git ls-files -- Cargo.toml ':(glob)**/Cargo.toml' Cargo.lock THIRD-PARTY-NOTICES.txt packaging/windows scripts/generate-windows-notices |
  while IFS= read -r path; do
    test "$path" = packaging/windows/notice-inputs.txt && continue
    printf '%s %s\n' "$(git rev-parse ":$path")" "$path"
  done > packaging/windows/notice-inputs.txt
```

The packager also checks that the notice identifies the LF-normalized lockfile
it builds from. Stage the resulting binding list with the other changes.

## Limits

The generator checks vendored notice bytes and dependency identities. It does
not fetch upstream license texts during verification. The original Apache
license templates may retain their example placeholders; recovered source
copyright lines are listed separately where available. The generated
notice covers the Cargo dependency graph and embedded fonts, not the Rust
standard library. Its matching source is in the source archive, and its
notices are in the binary ZIP. The Microsoft Visual C++ x64 Redistributable
is a separate prerequisite and is not included. A CI smoke test is not interactive Windows proof.
