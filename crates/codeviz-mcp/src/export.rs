//! Image export through the draw.io desktop CLI, when it is installed:
//! `drawio -x -f svg -o <out>.svg <in>.drawio`. The `.drawio` file never
//! depends on it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What the finder can see of the machine. Injected so tests never launch anything.
pub trait OpenEnv {
    fn which(&self, bin: &str) -> Option<PathBuf>;
    fn exists(&self, path: &Path) -> bool;
    fn os(&self) -> &str;
    fn var(&self, key: &str) -> Option<String>;
}

pub struct RealEnv;

impl OpenEnv for RealEnv {
    fn which(&self, bin: &str) -> Option<PathBuf> {
        which::which(bin).ok()
    }
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn os(&self) -> &str {
        std::env::consts::OS
    }
    fn var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }
}

/// Find the draw.io desktop binary: `$CODEVIZ_DRAWIO`, then `drawio` on
/// PATH, then the macOS app, then the Windows install.
pub fn find_drawio(env: &dyn OpenEnv) -> Option<PathBuf> {
    if let Some(p) = env.var("CODEVIZ_DRAWIO").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    if let Some(p) = env.which("drawio") {
        return Some(p);
    }
    match env.os() {
        "macos" => {
            let p = PathBuf::from("/Applications/draw.io.app/Contents/MacOS/draw.io");
            env.exists(&p).then_some(p)
        }
        "windows" => {
            let base = env.var("LOCALAPPDATA")?;
            let p = PathBuf::from(base)
                .join("Programs")
                .join("draw.io")
                .join("draw.io.exe");
            env.exists(&p).then_some(p)
        }
        _ => None,
    }
}

/// An image format draw.io can export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Format {
    Svg,
    Png,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Svg => "svg",
            Format::Png => "png",
        }
    }
}

/// `drawio,svg,png` → the image formats. `drawio` is always written.
pub fn parse_formats(list: &[String]) -> Result<Vec<Format>, String> {
    let mut out = Vec::new();
    for f in list.iter().flat_map(|s| s.split(',')).map(str::trim) {
        let f = match f.to_ascii_lowercase().as_str() {
            "" | "drawio" => continue,
            "svg" => Format::Svg,
            "png" => Format::Png,
            other => return Err(format!("unknown format `{other}` (use drawio, svg or png)")),
        };
        if !out.contains(&f) {
            out.push(f);
        }
    }
    Ok(out)
}

/// Runs the draw.io CLI. Injected so tests never launch anything.
pub trait Runner {
    /// Run to completion; Err holds what went wrong.
    fn run(&self, bin: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String>;
}

/// How long one export may take before draw.io is stopped.
pub const EXPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

pub struct RealRunner;

impl Runner for RealRunner {
    fn run(&self, bin: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
        run_bounded(bin, args, EXPORT_TIMEOUT)
    }
}

/// Run `bin` with a time limit. Nothing here waits without a bound: the child is killed after
/// `limit`, and its stderr is read for at most two seconds after it exits (a process it started
/// may keep the pipe open).
fn run_bounded(
    bin: &Path,
    args: &[&std::ffi::OsStr],
    limit: std::time::Duration,
) -> Result<(), String> {
    // Never inherited: under `codeviz mcp` stdout carries the protocol.
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut e) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = std::io::Read::read_to_string(&mut e, &mut s);
            let _ = tx.send(s);
        });
    }
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "draw.io did not finish within {} s and was stopped",
                    limit.as_secs()
                ));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };
    if status.success() {
        return Ok(());
    }
    let err = rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap_or_default();
    let last = err
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    Err(format!("{status} {last}").trim().to_string())
}

/// Export `file` to `dest_dir/<stem>.<format>` (next to it when None).
/// Returns the written files and a warning for each failure.
pub fn export(
    drawio: Option<&Path>,
    runner: &dyn Runner,
    file: &Path,
    dest_dir: Option<&Path>,
    formats: &[Format],
) -> (Vec<PathBuf>, Vec<String>) {
    let mut done = Vec::new();
    let mut warnings = Vec::new();
    if formats.is_empty() {
        return (done, warnings);
    }
    let Some(bin) = drawio else {
        let list: Vec<&str> = formats.iter().map(|f| f.as_str()).collect();
        warnings.push(format!(
            "No {} written: the draw.io desktop app was not found (install it, put `drawio` on PATH, or set CODEVIZ_DRAWIO).",
            list.join("/")
        ));
        return (done, warnings);
    };
    for f in formats {
        let stem = file.file_stem().unwrap_or(file.as_os_str());
        let dir = dest_dir
            .map(Path::to_path_buf)
            .or_else(|| file.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let mut name = stem.to_owned();
        name.push(".");
        name.push(f.as_str());
        let out = dir.join(name);
        let args = [
            "-x".as_ref(),
            "-f".as_ref(),
            f.as_str().as_ref(),
            "-o".as_ref(),
            out.as_os_str(),
            file.as_os_str(),
        ];
        match runner.run(bin, &args) {
            Ok(()) if out.exists() => done.push(out),
            Ok(()) => warnings.push(format!("draw.io exited without writing {}.", out.display())),
            Err(e) => warnings.push(format!("Export to {} failed: {e}", f.as_str())),
        }
    }
    (done, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeSet;

    struct Fake {
        os: &'static str,
        on_path: BTreeSet<&'static str>,
        files: BTreeSet<PathBuf>,
        vars: Vec<(&'static str, &'static str)>,
    }

    impl OpenEnv for Fake {
        fn which(&self, bin: &str) -> Option<PathBuf> {
            self.on_path
                .contains(bin)
                .then(|| PathBuf::from(format!("/usr/bin/{bin}")))
        }
        fn exists(&self, path: &Path) -> bool {
            self.files.contains(path)
        }
        fn os(&self) -> &str {
            self.os
        }
        fn var(&self, key: &str) -> Option<String> {
            self.vars
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        }
    }

    fn fake(os: &'static str) -> Fake {
        Fake {
            os,
            on_path: BTreeSet::new(),
            files: BTreeSet::new(),
            vars: vec![],
        }
    }

    #[test]
    fn finds_drawio() {
        let mut f = fake("linux");
        assert_eq!(find_drawio(&f), None);
        f.on_path.insert("drawio");
        assert_eq!(find_drawio(&f), Some("/usr/bin/drawio".into()));
        f.vars.push(("CODEVIZ_DRAWIO", "/opt/drawio"));
        assert_eq!(find_drawio(&f), Some("/opt/drawio".into()));
        let mut m = fake("macos");
        let app = PathBuf::from("/Applications/draw.io.app/Contents/MacOS/draw.io");
        m.files.insert(app.clone());
        assert_eq!(find_drawio(&m), Some(app));
    }

    #[test]
    fn formats() {
        let f = |s: &str| parse_formats(&[s.to_string()]);
        assert_eq!(f("drawio,svg,png"), Ok(vec![Format::Svg, Format::Png]));
        assert_eq!(f("drawio"), Ok(vec![]));
        assert_eq!(f("SVG, svg"), Ok(vec![Format::Svg]));
        assert!(f("pdf").unwrap_err().contains("pdf"));
    }

    #[cfg(unix)]
    fn script(dir: &Path, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("drawio");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[test]
    fn a_hung_export_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        // The shell is killed; its `sleep` child keeps stderr open, which must not block.
        let bin = script(dir.path(), "sleep 5");
        let start = std::time::Instant::now();
        let err = run_bounded(&bin, &[], std::time::Duration::from_millis(300)).unwrap_err();
        assert!(err.contains("did not finish"), "{err}");
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_export_reports_stderr_without_waiting_on_children() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(dir.path(), "echo 'no display' >&2\nsleep 5 &\nexit 3");
        let start = std::time::Instant::now();
        let err = run_bounded(&bin, &[], EXPORT_TIMEOUT).unwrap_err();
        assert!(err.contains('3'), "{err}");
        assert!(start.elapsed() < std::time::Duration::from_secs(4));
    }

    struct Record(RefCell<Vec<String>>, bool);

    impl Runner for Record {
        fn run(&self, bin: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
            let line: Vec<String> = std::iter::once(bin.display().to_string())
                .chain(args.iter().map(|a| a.to_string_lossy().into_owned()))
                .collect();
            self.0.borrow_mut().push(line.join(" "));
            if self.1 {
                // Write the output, as draw.io does.
                std::fs::write(args[4], "<svg/>").map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    }

    #[test]
    fn runs_the_spec_command_per_format() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("system.drawio");
        let r = Record(RefCell::new(vec![]), true);
        let (done, warn) = export(
            Some(Path::new("/usr/bin/drawio")),
            &r,
            &file,
            None,
            &[Format::Svg, Format::Png],
        );
        let d = dir.path().display();
        assert_eq!(
            r.0.borrow().clone(),
            vec![
                format!("/usr/bin/drawio -x -f svg -o {d}/system.svg {d}/system.drawio"),
                format!("/usr/bin/drawio -x -f png -o {d}/system.png {d}/system.drawio"),
            ]
        );
        assert_eq!(done.len(), 2);
        assert!(warn.is_empty());
    }

    #[test]
    fn missing_app_or_output_is_a_warning() {
        let file = Path::new("/x/system.drawio");
        let r = Record(RefCell::new(vec![]), false);
        let (done, warn) = export(None, &r, file, None, &[Format::Svg]);
        assert!(done.is_empty());
        assert!(warn[0].contains("not found"));
        assert!(r.0.borrow().is_empty());
        let (done, warn) = export(Some(Path::new("/d")), &r, file, None, &[Format::Png]);
        assert!(done.is_empty());
        assert!(warn[0].contains("without writing"));
    }
}
