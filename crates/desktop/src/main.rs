// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod document;
#[cfg(target_os = "linux")]
mod preview;
#[cfg(all(test, target_os = "linux"))]
mod tests;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use std::{ffi::OsStr, path::PathBuf, process::ExitCode};

    const HELP: &str = "Native Linux X11 flame editor prototype.

Usage: rwildfire-desktop [--] [FLAME]

Open a local .flame document, or launch without one and choose Open.

Options:
  -h, --help     Print help
      --version  Print version";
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

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("rwildfire-desktop: this prototype targets Linux X11");
    std::process::ExitCode::FAILURE
}
