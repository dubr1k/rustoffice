//! Контракт с systemd для процесса службы. Обычные команды по-прежнему
//! требуют файл без каких-либо прав группы и прочих пользователей.

use std::{io, path::Path};

#[cfg(any(target_os = "linux", test))]
const DIRECTORY: &str = "/run/credentials/rustoffice-relay.service";

#[cfg(any(target_os = "linux", test))]
fn unit_file(path: &Path, directory: Option<&std::ffi::OsStr>) -> bool {
    directory == Some(std::ffi::OsStr::new(DIRECTORY))
        && path.as_os_str() == "/run/credentials/rustoffice-relay.service/relay.conf"
}

pub fn credential(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    return unit_file(path, std::env::var_os("CREDENTIALS_DIRECTORY").as_deref());

    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}

/// Type=notify завершает запуск лишь после успешной привязки порта.
/// Сообщение уходит по локальному сокету без адреса и ключа комнаты.
pub fn ready() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(socket) = std::env::var_os("NOTIFY_SOCKET") {
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::net::{SocketAddr, UnixDatagram};
        let address = match socket.as_bytes().strip_prefix(b"@") {
            Some(name) => SocketAddr::from_abstract_name(name)?,
            None => SocketAddr::from_pathname(socket)?,
        };
        let sender = UnixDatagram::unbound()?;
        sender.set_write_timeout(Some(std::time::Duration::from_secs(2)))?;
        sender.send_to_addr(b"READY=1", &address)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_matching_system_credential_is_recognized() {
        let path = Path::new(DIRECTORY).join("relay.conf");
        let dir = Some(std::ffi::OsStr::new(DIRECTORY));
        assert!(unit_file(&path, dir));
        assert!(!unit_file(&path, None));
        assert!(!unit_file(&path, Some(std::ffi::OsStr::new("/tmp"))));
        assert!(!unit_file(
            Path::new("/etc/rustoffice-relay/relay.conf"),
            dir
        ));
        assert!(!unit_file(
            Path::new(DIRECTORY).join("other.conf").as_path(),
            dir
        ));
    }
}
