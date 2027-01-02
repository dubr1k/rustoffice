//! Источники запроса за пределами книги. Закрытое обращение запоминается:
//! окно показывает его пользователю и повторяет расчёт только с разрешением.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, tr};
use ro_mashup::{DatabaseRequest, Fault, FileEntry, Table, WebRequest};
use ro_sheets::{QueryAccess, Workbook};
use ro_tasks::Cancel;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::database::{Bases, Place};

const MAX_BYTES: u64 = 256 << 20;
/// Больше файлов одной папки запрос не получит.
const MAX_FILES: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outside {
    File(PathBuf),
    Folder(PathBuf),
    /// Сайт целиком: схема, узел и порт.
    Site(String),
    /// База данных: вместо простого согласия нужны имя и пароль.
    Database(Place),
}

impl Outside {
    pub fn question(&self, language: Language) -> String {
        match self {
            Self::File(path) => {
                let path = path.display();
                tr!(
                    language,
                    "Запрос хочет прочитать файл {path}",
                    "The query wants to read the file {path}"
                )
            }
            Self::Folder(path) => {
                let path = path.display();
                tr!(
                    language,
                    "Запрос хочет прочитать папку {path}",
                    "The query wants to read the folder {path}"
                )
            }
            Self::Site(site) => tr!(
                language,
                "Запрос хочет обратиться к {site}. Сайт увидит адрес и параметры запроса.",
                "The query wants to contact {site}. The site will see the request address and parameters."
            ),
            Self::Database(place) => place.question(language),
        }
    }
}

pub(super) struct Access {
    pub allowed: Vec<Outside>,
    pub asked: Mutex<Vec<Outside>>,
    pub options: OpenOptions,
    pub cancel: Cancel,
    pub bases: Bases,
}

fn failed(what: &str, error: impl std::fmt::Display) -> Fault {
    Fault::source(format!("{what}: {error}"), format!("{what}: {error}"))
}

/// Схема и узел адреса без имени пользователя и пути.
fn site(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_lowercase();
    if !matches!(&*scheme, "http" | "https") {
        return None;
    }
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    // Имя пользователя в адресе маскирует настоящий узел.
    if host.is_empty() || host.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{}", host.to_lowercase()))
}

impl Access {
    fn check(&self, wanted: Outside) -> Result<(), Fault> {
        if self.allowed.contains(&wanted) {
            return Ok(());
        }
        Err(self.ask(wanted))
    }

    fn ask(&self, wanted: Outside) -> Fault {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if !asked.contains(&wanted) {
            asked.push(wanted.clone());
        }
        let (russian, english) = (
            wanted.question(Language::Russian),
            wanted.question(Language::English),
        );
        Fault::source(russian, english)
    }

    fn collect(
        &self,
        folder: &Path,
        is_deep: bool,
        output: &mut Vec<FileEntry>,
    ) -> Result<(), Fault> {
        let place = folder.display().to_string();
        let mut paths: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|error| failed(&place, error))?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        paths.sort();
        for path in paths {
            // Ссылка могла бы вывести чтение за пределы разрешённой папки.
            let Ok(kind) = fs::symlink_metadata(&path) else {
                continue;
            };
            if kind.is_dir() && is_deep {
                self.collect(&path, is_deep, output)?;
            }
            if !kind.is_file() || kind.len() > MAX_BYTES {
                continue;
            }
            if output.len() >= MAX_FILES || self.cancel.is_cancelled() {
                return Err(failed(&place, "too many files"));
            }
            let name = path.file_name().unwrap_or_default();
            output.push(FileEntry {
                name: name.to_string_lossy().into_owned(),
                folder: format!("{place}{}", std::path::MAIN_SEPARATOR),
                content: Some(fs::read(&path).map_err(|error| failed(&place, error))?),
                created: None,
                modified: None,
            });
        }
        Ok(())
    }
}

impl QueryAccess for Access {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        let place = PathBuf::from(path);
        self.check(Outside::File(place.clone()))?;
        let size = fs::metadata(&place).map_err(|error| failed(path, error))?;
        if size.len() > MAX_BYTES {
            return Err(failed(path, "> 256 MiB"));
        }
        fs::read(&place).map_err(|error| failed(path, error))
    }

    fn read_folder(&self, path: &str, is_deep: bool) -> Result<Vec<FileEntry>, Fault> {
        let place = PathBuf::from(path);
        self.check(Outside::Folder(place.clone()))?;
        let mut output = Vec::new();
        self.collect(&place, is_deep, &mut output)?;
        Ok(output)
    }

    fn fetch(&self, request: &WebRequest) -> Result<Vec<u8>, Fault> {
        let Some(site) = site(&request.url) else {
            return Err(Fault::source(
                "нужен адрес http или https без имени пользователя",
                "an http or https address without a user name is required",
            ));
        };
        self.check(Outside::Site(site.clone()))?;
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        // Перенаправление увело бы запрос на сайт, которого пользователь не видел.
        let agent: Agent = Agent::config_builder()
            .tls_config(tls)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        let wrong = |error: ureq::Error| failed(&site, error);
        let response = match &request.content {
            Some(content) => {
                let mut call = agent.post(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.send(&content[..])
            }
            None => {
                let mut call = agent.get(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.call()
            }
        };
        let mut response = response.map_err(wrong)?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .map_err(wrong)
    }

    fn read_database(&self, request: &DatabaseRequest) -> Result<Table, Fault> {
        let stop = || self.cancel.is_cancelled();
        self.bases.read(request, &stop).map_err(|own| match own {
            Ok(place) => self.ask(Outside::Database(place)),
            Err(fault) => fault,
        })
    }

    fn open(&self, data: &[u8]) -> Result<Workbook, Fault> {
        match OpenDocument::open(data.to_vec(), &self.options) {
            Ok(OpenDocument::Sheets(opened)) => Ok(opened.session.model().clone()),
            Ok(_) => Err(Fault::format("это не книга", "this is not a workbook")),
            Err(error) => Err(Fault::format(
                error.localize(Language::Russian),
                error.localize(Language::English),
            )),
        }
    }
}

/// Запрос, который читает выбранный файл. Разделитель и кодировка CSV
/// определяются по началу файла.
pub(super) fn query_over(path: &Path, language: Language) -> Result<(String, String), String> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let name: String = name
        .chars()
        .map(|letter| {
            if matches!(letter, '"' | '.') {
                '_'
            } else {
                letter
            }
        })
        .take(60)
        .collect();
    let source = language.pick("Источник", "Source");
    let contents = format!(
        "File.Contents(\"{}\")",
        path.to_string_lossy().replace('"', "\"\"")
    );
    let kind = path.extension().unwrap_or_default().to_string_lossy();
    let steps = match &*kind.to_lowercase() {
        "json" => format!("    {source} = Json.Document({contents})\nin\n    {source}"),
        "csv" | "txt" | "tsv" => {
            use std::io::Read;
            let mut start = Vec::new();
            fs::File::open(path)
                .and_then(|file| file.take(64 << 10).read_to_end(&mut start))
                .map_err(|error| error.to_string())?;
            let line = start.split(|byte| *byte == b'\n').next().unwrap_or(&start);
            let count = |sign: u8| line.iter().filter(|byte| **byte == sign).count();
            let (sign, _) = [(b',', ","), (b';', ";"), (b'\t', "#(tab)"), (b'|', "|")]
                .map(|(byte, sign)| (sign, count(byte)))
                .into_iter()
                .rev()
                .max_by_key(|(_, count)| *count)
                .unwrap_or((",", 0));
            // Знак на границе прочитанного куска может быть обрезан.
            let is_utf = match std::str::from_utf8(&start) {
                Ok(_) => true,
                Err(error) => error.valid_up_to() + 4 > start.len(),
            };
            let page = if is_utf { 65001 } else { 1251 };
            let header = language.pick("Заголовки", "Headers");
            format!(
                "    {source} = Csv.Document({contents}, [Delimiter=\"{sign}\", Encoding={page}]),\n    {header} = Table.PromoteHeaders({source}, [PromoteAllScalars=true])\nin\n    {header}"
            )
        }
        _ => {
            let (sheet, header) = language.pick(("Лист", "Заголовки"), ("Sheet", "Headers"));
            format!(
                "    {source} = Excel.Workbook({contents}),\n    {sheet} = {source}{{0}}[Data],\n    {header} = Table.PromoteHeaders({sheet}, [PromoteAllScalars=true])\nin\n    {header}"
            )
        }
    };
    Ok((name, format!("let\n{steps}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_read_without_tricks() {
        assert_eq!(
            site("HTTPS://Example.com:8443/a?b=c").as_deref(),
            Some("https://example.com:8443")
        );
        for wrong in [
            "https://good.com@evil.com/",
            "file:///etc/passwd",
            "ftp://x",
            "https://",
            "plain",
        ] {
            assert_eq!(site(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn closed_sources_are_remembered_and_not_read() {
        let access = Access {
            allowed: vec![Outside::Site("https://a.test".to_owned())],
            asked: Mutex::default(),
            options: OpenOptions::default(),
            cancel: Cancel::new(),
            bases: Bases::default(),
        };
        assert!(access.read_file("/etc/hostname").is_err());
        assert!(access.read_file("/etc/hostname").is_err());
        let request = WebRequest {
            url: "https://b.test/x".to_owned(),
            ..WebRequest::default()
        };
        assert!(access.fetch(&request).is_err());
        let asked = access.asked.into_inner().unwrap();
        assert_eq!(
            asked,
            [
                Outside::File("/etc/hostname".into()),
                Outside::Site("https://b.test".to_owned())
            ]
        );
    }
}
