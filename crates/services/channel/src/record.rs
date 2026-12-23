//! Файл с портом и секретом. Его читает только владелец.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::proof::{hex, random, unhex};

/// Порт и секрет принимающей стороны.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    pub port: u16,
    pub secret: [u8; 32],
}

impl Record {
    /// Запись из файла. Пустой, чужой и повреждённый файл — это её отсутствие.
    pub fn read(file: &Path) -> Option<Self> {
        let mut text = String::new();
        let file = fs::File::open(file).ok()?;
        file.take(256).read_to_string(&mut text).ok()?;
        Self::parse(&text)
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        (lines.next()? == "2").then_some(())?;
        let port = lines.next()?.parse().ok()?;
        let secret = unhex(lines.next()?)?.try_into().ok()?;
        Some(Self { port, secret })
    }

    pub fn text(&self) -> String {
        format!("2\n{}\n{}\n", self.port, hex(&self.secret))
    }

    /// Публикует запись, только если её ещё нет. Жёсткая ссылка появляется
    /// сразу целиком, поэтому соперник не прочитает половину файла.
    pub fn publish_new(&self, file: &Path) -> io::Result<()> {
        let temporary = self.temporary(file)?;
        let linked = fs::hard_link(&temporary, file);
        let _ = fs::remove_file(&temporary);
        match linked {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                // Том без жёстких ссылок: создаём файл сразу под нужным именем.
                private().open(file)?.write_all(self.text().as_bytes())
            }
            other => other,
        }
    }

    /// Заменяет запись одним переименованием.
    pub fn replace(&self, file: &Path) -> io::Result<()> {
        let temporary = self.temporary(file)?;
        let placed = fs::rename(&temporary, file);
        if placed.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        placed
    }

    /// Убирает свою запись. Файл, который уже занял другой процесс, остаётся.
    pub fn withdraw(&self, file: &Path) {
        if Self::read(file).is_some_and(|known| known == *self) {
            let _ = fs::remove_file(file);
        }
    }

    /// Временный файл с правами только владельца рядом с записью.
    fn temporary(&self, file: &Path) -> io::Result<PathBuf> {
        let temporary = file.with_extension(hex(&random::<8>()?));
        let written = private().open(&temporary).and_then(|mut opened| {
            opened.write_all(self.text().as_bytes())?;
            opened.sync_all()
        });
        match written {
            Ok(()) => Ok(temporary),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                Err(error)
            }
        }
    }
}

fn private() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}
