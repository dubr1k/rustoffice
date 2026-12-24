//! Интерактивный запуск. Передаём адрес вкладки и настройки транспорта,
//! без имени файла, содержимого и текста пользовательского задания.
use super::Harness;
use std::{io, process::Command};

pub fn start_terminal(agent: &Harness, tab: u64, config: &str, opencode: &str) -> io::Result<()> {
    let path = &agent.path;
    if agent.graphical {
        #[cfg(target_os = "macos")]
        return status(Command::new("/usr/bin/open").arg(path));
        #[cfg(not(target_os = "macos"))]
        return Command::new(path).spawn().map(|_| ());
    }
    let tab = format!("tab:{tab}");
    let vars = [("RUSTOFFICE_TAB", tab.as_str()), ("RUSTOFFICE_MCP", config)];
    let mut args = Vec::new();
    if agent.id == "claude" {
        args.extend(["--mcp-config", config]);
    }
    if agent.id == "openclaw" {
        args.push("tui");
    }
    if agent.id == "hermes" {
        args.push("chat");
    }

    #[cfg(target_os = "macos")]
    {
        use std::{fs, io::Write, os::unix::fs::OpenOptionsExt};
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let script = std::env::temp_dir().join(format!(
            "RustOffice-{}-{unique}.command",
            std::process::id()
        ));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o700)
            .open(&script)?;
        let result = (|| {
            writeln!(
                file,
                "#!/bin/sh\n/bin/rm -f -- \"$0\"\ncd \"$HOME\" || exit 1\nexport PATH=\"/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin:$PATH\""
            )?;
            for (key, value) in vars {
                writeln!(file, "export {key}={}", quote(value))?;
            }
            if agent.id == "opencode" {
                writeln!(file, "export OPENCODE_CONFIG_CONTENT={}", quote(opencode))?;
            }
            writeln!(file, "printf '%s\\n' 'RustOffice · {tab}'")?;
            write!(
                file,
                "exec {}",
                quote(path.to_str().ok_or(io::ErrorKind::InvalidInput)?)
            )?;
            for arg in args {
                write!(file, " {}", quote(arg))?;
            }
            writeln!(file)?;
            drop(file);
            status(
                Command::new("/usr/bin/open")
                    .args(["-a", "Terminal"])
                    .arg(&script),
            )
        })();
        if result.is_err() {
            let _ = fs::remove_file(script);
        }
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        let prepare = |cmd: &mut Command| {
            cmd.envs(vars);
            if agent.id == "opencode" {
                cmd.env("OPENCODE_CONFIG_CONTENT", opencode);
            }
            if let Some(home) = std::env::home_dir() {
                cmd.current_dir(home);
            }
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut cmd = Command::new(path);
            prepare(&mut cmd);
            // Не передавать JSON обработчику cmd.exe.
            if path.extension().is_some_and(|ext| ext == "exe") {
                cmd.args(args);
            }
            cmd.creation_flags(0x10).spawn().map(|_| ())
        }
        #[cfg(not(windows))]
        {
            for (terminal, flag) in [
                ("x-terminal-emulator", "-e"),
                ("gnome-terminal", "--"),
                ("konsole", "-e"),
                ("xterm", "-e"),
            ] {
                let mut cmd = Command::new(terminal);
                prepare(&mut cmd);
                match cmd.arg(flag).arg(path).args(&args).spawn() {
                    Ok(_) => return Ok(()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                }
            }
            Err(io::ErrorKind::NotFound.into())
        }
    }
}

#[cfg(target_os = "macos")]
fn status(cmd: &mut Command) -> io::Result<()> {
    if cmd.status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other("open"))
    }
}

#[cfg(target_os = "macos")]
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn literal_argument() {
    assert_eq!(quote("a'b $(cmd)"), "'a'\\''b $(cmd)'");
}
