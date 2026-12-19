//! Opening a written diagram: draw.io desktop first, then the OS default handler,
//! then a printed hint.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What the opener can see of the machine. Injected so tests never launch anything.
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opener {
    /// The draw.io desktop binary.
    Drawio(PathBuf),
    /// macOS app bundle, opened with `open -a`.
    MacApp(PathBuf),
    /// The OS default handler: program plus leading arguments.
    OsDefault(String, Vec<String>),
    /// Nothing can open the file.
    None,
}

/// Find the draw.io desktop CLI binary, for opening and exporting.
pub fn find_drawio(env: &dyn OpenEnv) -> Option<PathBuf> {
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

/// Lookup order: `drawio` on PATH, the macOS app, the Windows install, then the
/// OS default handler (`open`, `start`, `xdg-open`).
pub fn find_opener(env: &dyn OpenEnv) -> Opener {
    if let Some(p) = env.which("drawio") {
        return Opener::Drawio(p);
    }
    match env.os() {
        "macos" => {
            let app = PathBuf::from("/Applications/draw.io.app");
            if env.exists(&app) {
                return Opener::MacApp(app);
            }
            Opener::OsDefault("open".into(), vec![])
        }
        "windows" => {
            if let Some(p) = find_drawio(env) {
                return Opener::Drawio(p);
            }
            Opener::OsDefault(
                "cmd".into(),
                vec!["/C".into(), "start".into(), String::new()],
            )
        }
        _ => match env.which("xdg-open") {
            Some(p) => Opener::OsDefault(p.display().to_string(), vec![]),
            None => Opener::None,
        },
    }
}

/// Launch the opener without waiting for it. Returns a short description.
pub fn open(opener: &Opener, file: &Path) -> Result<String, std::io::Error> {
    let (mut cmd, what) = match opener {
        Opener::Drawio(p) => (Command::new(p), "draw.io".to_string()),
        Opener::MacApp(app) => {
            let mut c = Command::new("open");
            c.arg("-a").arg(app);
            (c, "draw.io".to_string())
        }
        Opener::OsDefault(prog, args) => {
            let mut c = Command::new(prog);
            c.args(args);
            (c, "the default app".to_string())
        }
        Opener::None => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no opener",
            ));
        }
    };
    cmd.arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(what)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    struct Fake {
        os: &'static str,
        on_path: BTreeSet<&'static str>,
        files: BTreeSet<PathBuf>,
        localappdata: Option<&'static str>,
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
            (key == "LOCALAPPDATA").then_some(self.localappdata?.to_string())
        }
    }

    fn fake(os: &'static str) -> Fake {
        Fake {
            os,
            on_path: BTreeSet::new(),
            files: BTreeSet::new(),
            localappdata: None,
        }
    }

    #[test]
    fn drawio_on_path_wins() {
        let mut f = fake("linux");
        f.on_path.insert("drawio");
        f.on_path.insert("xdg-open");
        assert_eq!(find_opener(&f), Opener::Drawio("/usr/bin/drawio".into()));
    }

    #[test]
    fn macos_app_then_open() {
        let mut f = fake("macos");
        assert_eq!(find_opener(&f), Opener::OsDefault("open".into(), vec![]));
        f.files.insert("/Applications/draw.io.app".into());
        assert_eq!(
            find_opener(&f),
            Opener::MacApp("/Applications/draw.io.app".into())
        );
    }

    #[test]
    fn windows_localappdata_then_start() {
        let mut f = fake("windows");
        assert!(matches!(find_opener(&f), Opener::OsDefault(p, _) if p == "cmd"));
        f.localappdata = Some("C:/Users/x/AppData/Local");
        let exe = PathBuf::from("C:/Users/x/AppData/Local")
            .join("Programs")
            .join("draw.io")
            .join("draw.io.exe");
        f.files.insert(exe.clone());
        assert_eq!(find_opener(&f), Opener::Drawio(exe));
    }

    #[test]
    fn linux_xdg_open_then_nothing() {
        let mut f = fake("linux");
        assert_eq!(find_opener(&f), Opener::None);
        f.on_path.insert("xdg-open");
        assert_eq!(
            find_opener(&f),
            Opener::OsDefault("/usr/bin/xdg-open".into(), vec![])
        );
    }
}
