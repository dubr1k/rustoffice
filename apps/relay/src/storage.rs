//! Читаем только обычные закрытые файлы. Сначала полностью записываем
//! и проверяем файл в той же папке, затем публикуем его одним действием.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::config::Config;

const MAX_SIZE: u64 = 4096;

#[cfg(unix)]
fn private_mode(mode: u32, uid: u32, gid: u32, credential: bool) -> bool {
    // В Ubuntu 24.04 ACL разрешает чтение динамическому пользователю.
    // Маска ACL отражается в групповых битах файла root:root как 0440.
    mode & 0o077 == 0 || (credential && uid == 0 && gid == 0 && mode & 0o7777 == 0o440)
}

impl Config {
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::read_file(path, false)
    }

    pub fn load_listener(path: &Path) -> io::Result<Self> {
        Self::read_file(path, crate::daemon::credential(path))
    }

    fn read_file(path: &Path, credential: bool) -> io::Result<Self> {
        #[cfg(not(unix))]
        let _ = credential;
        let before = fs::symlink_metadata(path)?;
        if !before.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected a regular configuration file",
            ));
        }
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid relay configuration",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if before.dev() != metadata.dev() || before.ino() != metadata.ino() {
                return Err(changed());
            }
            if !private_mode(metadata.mode(), metadata.uid(), metadata.gid(), credential) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "configuration is not private, run chmod 600 on the file",
                ));
            }
        }
        let mut text = String::new();
        if file.take(MAX_SIZE + 1).read_to_string(&mut text)? as u64 > MAX_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "configuration too long",
            ));
        }
        Self::parse(&text)
    }

    /// None означает создание нового файла. При правке сверяем значение,
    /// прочитанное до открытия формы, с актуальными настройками на диске.
    pub fn save(&self, path: &Path, expected: Option<&Self>) -> io::Result<()> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut pending = Pending::write(dir, self)?;
        if let Some(previous) = expected {
            // На VPS блокируем родительскую папку на время сверки и замены.
            // Блокировка самого файла пропала бы при смене его inode.
            #[cfg(unix)]
            let _lock = {
                let lock = File::open(dir)?;
                lock.try_lock().map_err(io::Error::from)?;
                lock
            };
            // На других системах нет переносимого способа блокировать
            // каталог через File. Занимаем имя пустого файла на время записи.
            #[cfg(not(unix))]
            let _lock = Pending::create(dir.join(".relay-write.lock"))?;
            if &Self::load(path)? != previous {
                return Err(changed());
            }
            fs::rename(&pending.path, path)?;
            pending.moved = true;
        } else {
            // Создание ссылки атомарно отклоняет занятое имя, включая симлинк.
            fs::hard_link(&pending.path, path).map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    io::Error::new(
                        error.kind(),
                        "configuration already exists, refusing to overwrite",
                    )
                } else {
                    error
                }
            })?;
        }
        Ok(())
    }
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "configuration changed, reload it before saving",
    )
}

struct Pending {
    path: PathBuf,
    moved: bool,
}

impl Pending {
    fn create(path: PathBuf) -> io::Result<(Self, File)> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path)?;
        Ok((Self { path, moved: false }, file))
    }

    fn write(dir: &Path, config: &Config) -> io::Result<Self> {
        let nonce = getrandom::u64().map_err(io::Error::other)?;
        let path = dir.join(format!(".relay-{nonce:016x}.tmp"));
        let (pending, mut file) = Self::create(path)?;
        writeln!(
            file,
            "listen={}\nprofile={}",
            config.listen,
            config.profile.code()
        )?;
        file.sync_all()?;
        drop(file);
        if &Config::load(&pending.path)? != config {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "cannot verify configuration",
            ));
        }
        Ok(pending)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.moved {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[cfg(unix)]
    #[test]
    fn acl_mask_is_allowed_only_for_the_system_owned_credential() {
        assert!(private_mode(0o100440, 0, 0, true));
        assert!(!private_mode(0o100440, 0, 0, false));
        assert!(!private_mode(0o100440, 1, 0, true));
        assert!(!private_mode(0o100440, 0, 1, true));
        for mode in [0o640, 0o444, 0o460, 0o450, 0o2440] {
            assert!(!private_mode(mode, 0, 0, true));
        }
    }

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("relay-test-{:016x}", getrandom::u64().unwrap()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn updates_require_the_expected_valid_config_and_leave_no_old_secret_file() {
        let dir = Directory::new();
        let path = dir.0.join("relay.conf");
        let first = Config::new("office.example:7443", None).unwrap();
        let next = first.rotated().unwrap();
        first.save(&path, None).unwrap();
        assert!(next.save(&path, None).is_err());
        next.save(&path, Some(&first)).unwrap();
        assert_eq!(Config::load(&path).unwrap(), next);
        assert!(first.save(&path, Some(&first)).is_err());
        assert_eq!(Config::load(&path).unwrap(), next);
        let mut invalid = next.clone();
        invalid.listen.set_port(0);
        assert!(invalid.save(&path, Some(&next)).is_err());
        assert_eq!(Config::load(&path).unwrap(), next);
        fs::write(&path, b"broken").unwrap();
        assert!(first.save(&path, Some(&next)).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        assert_eq!(dir.0.read_dir().unwrap().count(), 1);
    }

    #[test]
    fn only_one_concurrent_update_wins() {
        let dir = Directory::new();
        let path = dir.0.join("relay.conf");
        let old = Config::new("office.example:7443", None).unwrap();
        old.save(&path, None).unwrap();
        let ready = Barrier::new(4);
        std::thread::scope(|scope| {
            let update = || {
                let next = old.rotated().unwrap();
                ready.wait();
                next.save(&path, Some(&old)).ok().map(|()| next)
            };
            let workers: Vec<_> = (0..4).map(|_| scope.spawn(update)).collect();
            let saved: Vec<_> = workers
                .into_iter()
                .filter_map(|task| task.join().unwrap())
                .collect();
            assert_eq!(saved, [Config::load(&path).unwrap()]);
        });
        assert_eq!(dir.0.read_dir().unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn never_replace_a_symlink_or_a_public_file() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = Directory::new();
        let path = dir.0.join("relay.conf");
        let link = dir.0.join("link");
        let first = Config::new("office.example:7443", None).unwrap();
        let next = first.rotated().unwrap();
        first.save(&path, None).unwrap();
        symlink(&path, &link).unwrap();
        assert!(next.save(&link, Some(&first)).is_err());
        assert!(link.is_symlink());
        assert_eq!(Config::load(&path).unwrap(), first);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(next.save(&path, Some(&first)).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(Config::load(&path).unwrap(), first);
    }
}
