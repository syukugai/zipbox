//! Command line actions for the file manager menus.
//!
//! The Dolphin service menu and the Nautilus extension call the binary
//! with `--extract-here`, `--test` and friends.  These run without a
//! window: they talk to the 7-Zip engine directly and report on the
//! terminal, which is what the file manager shows in its own output.

use std::path::{Path, PathBuf};
use zs_engine::job::Engine;
use zs_engine::{EngineError, ExtractRequest, OverwriteMode, SimpleRequest};

/// The actions the file manager menus use.  Anything else starts the GUI.
pub enum Action {
    ExtractHere(Vec<PathBuf>),
    Test(Vec<PathBuf>),
    Crc { method: String, paths: Vec<PathBuf> },
}

/// Reads the first argument as an action name.  Returns `None` when the
/// command line is not an action, which means "start the GUI".
pub fn parse(args: &[String]) -> Option<Action> {
    let (first, rest) = args.split_first()?;
    match first.as_str() {
        "--extract-here" | "-e" => Some(Action::ExtractHere(paths(rest))),
        "--test" | "-t" => Some(Action::Test(paths(rest))),
        "--crc" | "-h" => {
            let (method, files) = rest.split_first()?;
            Some(Action::Crc {
                method: method.clone(),
                paths: paths(files),
            })
        }
        _ => None,
    }
}

fn paths(rest: &[String]) -> Vec<PathBuf> {
    rest.iter().map(PathBuf::from).collect()
}

/// Runs an action to completion.  The return value becomes the exit code.
pub fn run(action: Action) -> i32 {
    let engine = match Engine::detect() {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("7zipShell: {error}");
            return 1;
        }
    };

    let mut failed = false;
    match action {
        Action::ExtractHere(archives) => {
            for archive in &archives {
                if !extract_here(&engine, archive) {
                    failed = true;
                }
            }
        }
        Action::Test(archives) => {
            for archive in &archives {
                if !test(&engine, archive) {
                    failed = true;
                }
            }
        }
        Action::Crc { method, paths } => {
            for path in &paths {
                if !crc(&engine, &method, path) {
                    failed = true;
                }
            }
        }
    }

    if failed {
        1
    } else {
        0
    }
}

/// Extracts an archive into the folder that holds it.
fn extract_here(engine: &Engine, archive: &Path) -> bool {
    if !archive.is_file() {
        eprintln!("7zipShell: no such file: {}", archive.display());
        return false;
    }
    let Some(parent) = archive.parent() else {
        eprintln!("7zipShell: cannot find a folder for {}", archive.display());
        return false;
    };

    let mut request = ExtractRequest::new(archive, parent);
    // The file manager menus extract everything, keeping the folder
    // structure, overwriting silently - the same as 7-Zip's own shell
    // extension on Windows.
    request.restore_paths = true;
    request.overwrite = OverwriteMode::Overwrite;

    println!("{} -> {}", archive.display(), parent.display());
    match engine.extract(&request, &mut |_update| (), &Default::default()) {
        Ok(report) => {
            if report.output.exit_code == 0 {
                println!("  done");
                true
            } else {
                eprintln!("{}", report.output.stderr);
                false
            }
        }
        Err(error) => {
            report(&error, archive);
            false
        }
    }
}

/// Tests an archive and reports the result.
fn test(engine: &Engine, archive: &Path) -> bool {
    if !archive.is_file() {
        eprintln!("7zipShell: no such file: {}", archive.display());
        return false;
    }
    let request = SimpleRequest {
        archive: archive.to_path_buf(),
        ..SimpleRequest::default()
    };
    print!("testing {} ... ", archive.display());
    match engine.test(&request) {
        Ok(output) => {
            if output.exit_code == 0 {
                println!("OK");
                true
            } else {
                println!("FAILED");
                eprintln!("{}", output.stderr);
                false
            }
        }
        Err(error) => {
            println!();
            report(&error, archive);
            false
        }
    }
}

/// Prints the checksum of a file, like 7-Zip's `h` command.
fn crc(engine: &Engine, method: &str, path: &Path) -> bool {
    if !path.is_file() {
        eprintln!("7zipShell: no such file: {}", path.display());
        return false;
    }
    let args: Vec<std::ffi::OsString> = vec![
        "h".into(),
        // 26.05 wants the method attached directly: -scrcSHA256.
        format!("-scrc{method}").into(),
        path.display().to_string().into(),
    ];
    let mut stdout = Vec::new();
    match engine.run_in(path.parent(), &args, |chunk| {
        stdout.extend_from_slice(chunk)
    }) {
        Ok(output) => {
            // 7-Zip prints a table; keep the hash lines and drop the rest.
            // 7-Zip prints a banner and a table.  Keep the lines that
            // carry the hash: a long run of hex digits.
            let stdout = String::from_utf8_lossy(&stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let first = trimmed.split_whitespace().next().unwrap_or("");
                let is_hash = first.len() >= 8
                    && first.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
                    && first.chars().any(|c| c.is_ascii_alphanumeric());
                if is_hash {
                    println!("{trimmed}");
                }
            }
            output.exit_code == 0
        }
        Err(error) => {
            report(&error, path);
            false
        }
    }
}

fn report(error: &EngineError, path: &Path) {
    if matches!(error, EngineError::PasswordRequired) {
        eprintln!(
            "7zipShell: {} needs a password; open it in 7zipShell to enter one",
            path.display()
        );
    } else {
        eprintln!("7zipShell: {}: {error}", path.display());
    }
}
