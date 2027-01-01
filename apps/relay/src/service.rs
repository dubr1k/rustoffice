//! Управление только штатной службой из packaging/relay. Другой файл
//! конфигурации может обслуживаться вручную, в том числе на том же VPS.

use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub const DEFAULT_CONFIG: &str = "/etc/rustoffice-relay/relay.conf";
const UNIT: &str = "rustoffice-relay.service";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Running,
    Stopped,
    Starting,
    Restarting,
    Stopping,
    Failed,
    Missing,
    Unavailable,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

fn systemctl() -> io::Result<Command> {
    let binary = ["/usr/bin/systemctl", "/bin/systemctl"]
        .into_iter()
        .find(|path| cfg!(target_os = "linux") && Path::new(path).is_file())
        .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "systemctl is unavailable"))?;
    let mut command = Command::new(binary);
    // В частности, не наследуем подмену адреса системной шины и пейджера.
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C")
        .args(["--system", "--no-pager", "--no-ask-password"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

fn wait(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result.err().unwrap_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "systemctl timed out, check the service state before retrying",
                    )
                }));
            }
        }
    }
}

fn parse_state(fields: &str) -> State {
    let field = |key| fields.lines().find_map(|line| line.strip_prefix(key));
    match (field("LoadState="), field("ActiveState=")) {
        (Some("loaded"), Some("active")) => State::Running,
        (Some("loaded"), Some("inactive")) => State::Stopped,
        (Some("loaded"), Some("failed")) => State::Failed,
        (Some("loaded"), Some("activating")) => match field("SubState=") {
            Some("auto-restart" | "auto-restart-queued") => State::Restarting,
            _ => State::Starting,
        },
        (Some("loaded"), Some("deactivating")) => State::Stopping,
        (Some("not-found"), _) => State::Missing,
        _ => State::Unavailable,
    }
}

fn query() -> io::Result<State> {
    let mut child = systemctl()?
        .args(["show", "--property=LoadState,ActiveState,SubState", UNIT])
        .stdout(Stdio::piped())
        .spawn()?;
    let status = wait(&mut child, Duration::from_secs(2))?;
    let mut fields = String::new();
    if let Some(output) = child.stdout {
        output.take(256).read_to_string(&mut fields)?;
    }
    let state = parse_state(&fields);
    Ok(if status.success() || state == State::Missing {
        state
    } else {
        State::Unavailable
    })
}

pub fn state(path: &Path) -> State {
    if path.as_os_str() != DEFAULT_CONFIG {
        return State::Custom;
    }
    query().unwrap_or(State::Unavailable)
}

pub fn apply(path: &Path, action: Action) -> io::Result<()> {
    match state(path) {
        State::Custom => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "systemd controls only /etc/rustoffice-relay/relay.conf",
            ));
        }
        State::Missing => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "install rustoffice-relay.service first",
            ));
        }
        State::Unavailable => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "cannot query rustoffice-relay.service with systemd",
            ));
        }
        State::Running
        | State::Stopped
        | State::Failed
        | State::Starting
        | State::Restarting
        | State::Stopping => {}
    }
    let verb = match action {
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Restart => "restart",
    };
    let mut child = systemctl()?.args([verb, UNIT]).spawn()?;
    if wait(&mut child, Duration::from_secs(15))?.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "systemctl {verb} failed, check permissions and journalctl -u {UNIT}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_configuration_can_manage_the_service() {
        for other in [
            "relay.conf",
            "/tmp/relay.conf",
            "/etc/rustoffice-relay/other.conf",
            "/etc/rustoffice-relay/./relay.conf",
            "/etc/rustoffice-relay/relay.conf/",
        ] {
            let path = Path::new(other);
            assert_eq!(state(path), State::Custom);
            for action in [Action::Start, Action::Stop, Action::Restart] {
                assert_eq!(
                    apply(path, action).unwrap_err().kind(),
                    io::ErrorKind::InvalidInput
                );
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(state(Path::new(DEFAULT_CONFIG)), State::Unavailable);
            assert_eq!(
                apply(Path::new(DEFAULT_CONFIG), Action::Restart)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::Unsupported
            );
        }
    }

    #[test]
    fn missing_services_are_distinct_from_stopped_and_failed_services() {
        for (fields, expected) in [
            ("LoadState=loaded\nActiveState=active\n", State::Running),
            ("ActiveState=inactive\nLoadState=loaded\n", State::Stopped),
            ("LoadState=loaded\nActiveState=failed\n", State::Failed),
            (
                "LoadState=not-found\nActiveState=inactive\n",
                State::Missing,
            ),
            (
                "LoadState=masked\nActiveState=inactive\n",
                State::Unavailable,
            ),
            (
                "LoadState=loaded\nActiveState=activating\n",
                State::Starting,
            ),
            (
                "LoadState=loaded\nActiveState=activating\nSubState=auto-restart\n",
                State::Restarting,
            ),
            (
                "LoadState=loaded\nActiveState=deactivating\n",
                State::Stopping,
            ),
            ("ActiveState=active\n", State::Unavailable),
            ("", State::Unavailable),
        ] {
            assert_eq!(parse_state(fields), expected);
        }
    }

    #[test]
    fn a_stalled_subprocess_times_out_and_is_reaped() {
        const CHILD: &str = "RO_TEST_RELAY_STALLED_CHILD";
        if std::env::var_os(CHILD).is_some() {
            std::thread::sleep(Duration::from_secs(10));
            return;
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("a_stalled_subprocess_times_out_and_is_reaped")
            .env(CHILD, "1")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let err = wait(&mut child, Duration::from_millis(100)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(child.try_wait().unwrap().is_some());
    }
}
