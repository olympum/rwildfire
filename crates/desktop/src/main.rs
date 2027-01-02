// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod app;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod catalog;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod document;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod export;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod preview;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod render_queue;
#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
mod tests;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod thumbnails;

#[cfg(target_os = "linux")]
const HELP: &str = "Native Linux X11 flame editor prototype.

Usage: rwildfire-desktop [--] [FLAME]

Open a local .flame document, or launch without one and choose Open.

Options:
  -h, --help     Print help
      --version  Print version";

#[cfg(target_os = "windows")]
const HELP: &str = "Native Windows flame editor prototype.

Usage: rwildfire-desktop.exe [--] [FLAME]

Open a local .flame document, or launch without one and choose Open.
This build edits and saves documents and previews ordinary CPU flames
under a bounded no-denoising contract. Solid rendering is unavailable
on Windows.

Options:
  -h, --help     Print help
      --version  Print version";

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    use std::ffi::OsStr;
    use std::{path::PathBuf, process::ExitCode};

    let args = std::env::args_os().skip(1);
    let mut paths_only = false;
    let mut path = None;
    for arg in args {
        if !paths_only {
            match arg.to_str() {
                Some("-h" | "--help") => {
                    println!("{HELP}");
                    return ExitCode::SUCCESS;
                }
                Some("--version") => {
                    println!("rwildfire-desktop {}", env!("CARGO_PKG_VERSION"));
                    return ExitCode::SUCCESS;
                }
                Some("--") => {
                    paths_only = true;
                    continue;
                }
                _ => {}
            }
        }
        if (!paths_only && arg.as_encoded_bytes().starts_with(b"-")) || path.is_some() {
            eprintln!(
                "rwildfire-desktop: unexpected argument {:?}; see --help",
                arg
            );
            return ExitCode::from(2);
        }
        path = Some(PathBuf::from(arg));
    }
    let result = (|| -> Result<(), String> {
        let document = path.map(document::OpenDocument::open).transpose()?;
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY")
            .as_deref()
            .is_none_or(OsStr::is_empty)
        {
            return Err("an X11 display is required (DISPLAY is not set)".into());
        }
        app::run(document).map_err(|error| error.to_string())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rwildfire-desktop: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn main() -> std::process::ExitCode {
    eprintln!("rwildfire-desktop: this prototype targets Linux X11 and Windows x64");
    std::process::ExitCode::FAILURE
}
