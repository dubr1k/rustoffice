//! Установленные агенты. Не открываем профили и не запускаем программы при поиске.
mod launch;
pub use launch::start_terminal;
use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Harness {
    pub id: &'static str,
    pub name: &'static str,
    pub path: PathBuf,
    pub graphical: bool,
}

struct Spec {
    name: &'static str,
    commands: &'static [&'static str],
    folders: &'static [&'static str],
}
const fn spec(
    name: &'static str,
    commands: &'static [&'static str],
    folders: &'static [&'static str],
) -> Spec {
    Spec {
        name,
        commands,
        folders,
    }
}

const CATALOG: &[Spec] = &[
    spec(
        "Codex",
        &["codex"],
        &[".codex", ".codex/packages/standalone/current"],
    ),
    spec("Claude Code", &["claude"], &[".claude", ".claude/local"]),
    spec("Pi", &["pi"], &[".pi", ".pi/agent"]),
    spec("Pi Bolt", &["pi-bolt"], &[".pi-bolt"]),
    spec("OMP", &["omp"], &[".omp", ".omp/agent"]),
    spec(
        "Hermes",
        &["hermes"],
        &[".hermes", ".hermes/hermes-agent/venv"],
    ),
    spec("OpenClaw", &["openclaw"], &[".openclaw"]),
    spec(
        "OpenCode",
        &["opencode"],
        &[".opencode", ".config/opencode"],
    ),
    spec(
        "MiMo Code",
        &["mimo", "mimocode", "mimo-code"],
        &[".mimocode", ".mimo"],
    ),
    spec(
        "Antigravity",
        &["agy", "antigravity"],
        &[".antigravity", ".gemini/antigravity"],
    ),
    spec("DeepSeek Harness", &["dsh"], &[".dsh"]),
    spec("Gemini CLI", &["gemini"], &[".gemini"]),
    spec("GitHub Copilot", &["copilot"], &[".copilot"]),
    spec("Cursor Agent", &["cursor-agent"], &[".cursor"]),
    spec("Qwen Code", &["qwen"], &[".qwen"]),
    spec("Kimi Code", &["kimi"], &[".kimi"]),
    spec("Amp", &["amp"], &[".amp", ".config/amp"]),
    spec("Goose", &["goose"], &[".config/goose"]),
    spec("Aider", &["aider"], &[".aider"]),
    spec("Mistral Vibe", &["vibe"], &[".vibe"]),
    spec("Kilo Code", &["kilo", "kilocode"], &[".kilocode"]),
];

fn executable(path: &Path, windows: bool) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        return false;
    }
    #[cfg(unix)]
    if !windows {
        use std::os::unix::fs::PermissionsExt;
        return meta.permissions().mode() & 0o111 != 0;
    }
    let _ = windows;
    true
}

#[derive(Default)]
struct Roots {
    home: PathBuf,
    bins: Vec<PathBuf>,
    apps: Vec<PathBuf>,
    config: Vec<PathBuf>,
    windows: bool,
    mac: bool,
}

fn absolute(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub fn discover() -> Vec<Harness> {
    let mut roots = Roots {
        windows: cfg!(windows),
        mac: cfg!(target_os = "macos"),
        home: env::home_dir().unwrap_or_default(),
        ..Roots::default()
    };
    roots.bins.extend(
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|p| p.is_absolute()),
    );
    if roots.home.is_absolute() {
        for sub in [
            ".local/bin",
            "bin",
            ".npm-global/bin",
            ".bun/bin",
            ".cargo/bin",
            ".volta/bin",
            ".local/share/pnpm",
            "scoop/shims",
        ] {
            roots.bins.push(roots.home.join(sub));
        }
        roots.apps.push(roots.home.join("Applications"));
        let versions = roots.home.join(".nvm/versions/node");
        if let Ok(entries) = versions.read_dir() {
            roots
                .bins
                .extend(entries.take(32).flatten().map(|e| e.path().join("bin")));
        }
    }
    for key in ["APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME"] {
        if let Some(dir) = absolute(key) {
            roots.bins.push(dir.join("npm"));
            roots.bins.push(dir.join("pnpm"));
            roots.apps.push(dir.join("Programs"));
            roots.config.push(dir);
        }
    }
    if roots.windows {
        roots.apps.extend(
            ["ProgramFiles", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(absolute),
        );
    } else {
        roots.bins.extend(
            [
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/usr/bin",
                "/snap/bin",
                "/home/linuxbrew/.linuxbrew/bin",
            ]
            .map(PathBuf::from),
        );
        if roots.mac {
            roots.apps.push("/Applications".into());
        }
    }
    roots.scan()
}

impl Roots {
    fn scan(&self) -> Vec<Harness> {
        CATALOG.iter().filter_map(|s| self.find(s)).collect()
    }
    fn find(&self, s: &Spec) -> Option<Harness> {
        let id = s.commands[0];
        let make = |path, graphical| Harness {
            id,
            name: s.name,
            path,
            graphical,
        };
        let mut dirs = self.bins.clone();
        let mut local = Vec::new();
        if self.home.is_absolute() {
            local.extend(s.folders.iter().map(|f| self.home.join(f)));
        }
        for base in &self.config {
            local.push(base.join(id));
            local.push(base.join(s.name));
        }
        for base in local {
            for sub in ["bin", "Scripts", "node_modules/.bin", ""] {
                dirs.push(base.join(sub));
            }
        }
        let extensions: &[&str] = if self.windows {
            &[".exe", ".cmd", ".bat"]
        } else {
            &[""]
        };
        for dir in dirs {
            for cmd in s.commands {
                for ext in extensions {
                    let path = dir.join(format!("{cmd}{ext}"));
                    if executable(&path, self.windows) {
                        return Some(make(path, false));
                    }
                }
            }
        }
        for base in &self.apps {
            if self.mac {
                for (key, bundle, bin) in [
                    ("agy", "Antigravity", "Antigravity"),
                    ("agy", "Antigravity IDE", "Electron"),
                    ("codex", "Codex", "Codex"),
                    ("opencode", "OpenCode", "OpenCode"),
                    ("dsh", "DeepSeek Harness", "DeepSeek Harness"),
                ] {
                    if id != key {
                        continue;
                    }
                    let app = base.join(format!("{bundle}.app"));
                    if executable(&app.join("Contents/MacOS").join(bin), false)
                        && app.join("Contents/Info.plist").is_file()
                    {
                        return Some(make(app, true));
                    }
                }
            }
            if self.windows {
                for name in [s.name, id] {
                    let dir = base.join(name);
                    let cli = dir.join("bin").join(format!("{id}.exe"));
                    if executable(&cli, true) {
                        return Some(make(cli, false));
                    }
                    let gui = dir.join(format!("{name}.exe"));
                    if executable(&gui, true) {
                        return Some(make(gui, true));
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_installed_no_duplicates() {
        let home = env::temp_dir().join(format!("ro-tools-{}", std::process::id()));
        let mut r = Roots {
            home: home.clone(),
            ..Roots::default()
        };
        let bin = home.join(".codex/bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert!(r.scan().is_empty());
        let stub = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "stub").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        };
        stub(bin.join("codex"));
        r.bins.push(bin.clone());
        assert_eq!(r.scan().len(), 1);
        r.windows = true;
        stub(bin.join("pi.cmd"));
        assert_eq!(r.scan()[0].id, "pi");
        r.windows = false;
        r.mac = true;
        r.apps.push(home.clone());
        stub(home.join("Antigravity.app/Contents/MacOS/Antigravity"));
        stub(home.join("Antigravity.app/Contents/Info.plist"));
        assert_eq!(r.scan()[1].id, "agy");
        // Обёртка Pi Bolt не означает, что установлен самостоятельный Pi.
        stub(bin.join("pi-bolt"));
        let agents = r.scan();
        assert!(!agents.iter().any(|a| a.id == "pi"));
        assert!(agents.iter().any(|a| a.id == "pi-bolt"));
        stub(bin.join("pi"));
        stub(bin.join("omp"));
        let agents = r.scan();
        let pairs = agents
            .windows(2)
            .filter(|pair| pair[0].id == "pi" && pair[1].id == "pi-bolt");
        assert_eq!(pairs.count(), 1);
        assert!(
            agents
                .iter()
                .any(|a| a.name == "Pi" && a.path == bin.join("pi"))
        );
        assert!(
            agents
                .iter()
                .any(|a| a.name == "Pi Bolt" && a.path == bin.join("pi-bolt"))
        );
        std::fs::remove_dir_all(home).unwrap();
    }
}
