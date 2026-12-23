//! Открытые вкладки окна RustOffice.
//!
//! Агент видит только вкладки, доступ к которым дал человек. Окно слушает
//! локальный канал, пока такие вкладки есть, и отвечает тем же движком, что
//! читает файлы. Правок по каналу никто не применяет: агент предлагает,
//! решает человек в окне.

mod client;
mod wire;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ro_commands::ErrorCode;
use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_storage::Fingerprint;

use crate::Failure;
pub use wire::{Ask, answer};

/// Имя файла записи в папке состояния и приветствие канала.
pub const RECORD: &str = "agent";
pub const GREETING: &str = "rustoffice-agent 1";
/// Знакомство двух программ на одном компьютере.
pub const MEETING: Duration = Duration::from_secs(2);
/// Сколько ждать большой документ.
pub const PATIENCE: Duration = Duration::from_secs(120);
/// Предел запроса и ответа.
pub const MAX_MESSAGE: u32 = 64 << 20;

const PREFIX: &str = "tab:";

/// Адрес вкладки для поля `path`.
pub fn address(tab: u64) -> String {
    format!("{PREFIX}{tab}")
}

/// Номер вкладки, если путь указывает на неё, а не на файл.
pub fn tab_of(path: &str) -> Option<u64> {
    path.strip_prefix(PREFIX)?.parse().ok()
}

/// Документ вкладки в том виде, в каком он открыт сейчас.
#[derive(Clone)]
pub struct OpenTab {
    pub address: String,
    pub document: Arc<OpenDocument>,
    pub revision: Fingerprint,
    /// Файл, от которого отсчитываются рисунки заметки.
    pub home: Option<PathBuf>,
}

impl OpenTab {
    /// `launch` отличает ревизии этого запуска программы от прошлых: номера
    /// документов каждый раз начинаются заново.
    pub fn new(tab: u64, document: OpenDocument, home: Option<&Path>, launch: &[u8]) -> Self {
        let id = document.id().value().to_le_bytes();
        let revision = document.revision().value().to_le_bytes();
        Self {
            address: address(tab),
            revision: Fingerprint::of_parts(&[launch, &id, &revision]),
            document: Arc::new(document),
            home: home.map(Path::to_owned),
        }
    }

    /// Исходные байты PDF для распознавания сканов.
    pub(crate) fn scans(&self) -> Arc<[u8]> {
        match &*self.document {
            OpenDocument::Pdf(opened) => Arc::clone(opened.file.bytes()),
            _ => Arc::default(),
        }
    }
}

/// Команде нужен файл, а названа вкладка.
pub(crate) fn needs_file() -> Failure {
    Failure::invalid(
        "эта команда работает только с файлами. Вкладку читают inspect, read, search, spelling и snapshot, правки проверяет preview и предлагает propose",
        "this command works with files only. Read a tab with inspect, read, search, spelling and snapshot, check edits with preview and suggest them with propose",
    )
}

/// Вкладки нет или она закрыта для агентов. Причины не различаются: иначе по
/// ответу видно, что ещё открыто.
pub fn closed_tab() -> Failure {
    let message = Phrase::new(
        "такой вкладки нет среди открытых агенту. Список выдаёт tabs, доступ даёт пользователь в панели помощника",
        "there is no such tab open to agents. tabs lists them, the user gives access in the assistant panel",
    );
    Failure::new(ErrorCode::NotFound, &message)
}
