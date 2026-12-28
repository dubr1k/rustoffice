//! Настройки окна между запусками. Пути документов и их содержимое сюда не
//! попадают.

use std::fs;
use std::path::{Path, PathBuf};

use ro_i18n::{Language, Localize};
use ro_shell::{Panels, Theme};
use ro_storage::{Fingerprint, read, replace, write_new};
use serde::{Deserialize, Deserializer, Serialize};

use crate::assistant::Connection;

/// Настроек больше этого не бывает: повреждённый файл не читается целиком.
const MAX_BYTES: u64 = 64 * 1024;

pub const OUTLINE_SIZES: [u8; 7] = [12, 14, 16, 18, 20, 22, 24];
pub const DEFAULT_OUTLINE_SIZE: u8 = 16;

/// Неизвестный размер не должен сбрасывать язык, тему и подключение помощника.
fn outline_size<'de, D: Deserializer<'de>>(input: D) -> Result<u8, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(value
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| OUTLINE_SIZES.contains(n))
        .unwrap_or(DEFAULT_OUTLINE_SIZE))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Метка языка. Без неё язык задаёт система.
    pub language: Option<String>,
    pub theme: String,
    pub editor_tint: bool,
    pub updates: crate::updates::Mode,
    /// 0 — по файлу, 1 — табуляция, 2 и 4 — пробелы.
    pub code_indent: u8,
    pub code_whitespace: bool,
    pub code_guides: bool,
    pub interface: String,
    pub formatting_marks: bool,
    pub writer_counts: crate::word_count::Counters,
    pub outline: bool,
    pub outline_width: u16,
    /// Явный выбор режима для каждого редактора.
    pub thumbnails: std::collections::BTreeMap<String, bool>,
    /// Размер текста левой панели в логических точках.
    #[serde(deserialize_with = "outline_size")]
    pub outline_size: u8,
    pub inspector: bool,
    /// Подчёркивать ошибки правописания.
    pub marks_mistakes: bool,
    /// Складывать прежние версии документов при сохранении.
    pub keeps_versions: bool,
    /// Языки распознавания в записи Tesseract.
    pub ocr: String,
    /// Имя, которым подписываются примечания. Пустое заменяет название
    /// программы.
    pub author: String,
    /// Служба помощника. Без неё помощник ничего не отправляет.
    pub assistant: Option<Connection>,
    pub harness: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let panels = Panels::default();
        Self {
            language: None,
            theme: Theme::default().id().to_owned(),
            editor_tint: false,
            updates: Default::default(),
            code_indent: 0,
            code_whitespace: false,
            code_guides: true,
            interface: ro_shell::Interface::default().id().to_owned(),
            formatting_marks: false,
            writer_counts: Default::default(),
            outline: panels.outline,
            outline_width: 220,
            thumbnails: Default::default(),
            outline_size: DEFAULT_OUTLINE_SIZE,
            inspector: panels.inspector,
            marks_mistakes: true,
            keeps_versions: true,
            ocr: ro_ocr::DEFAULT_LANGUAGES.to_owned(),
            author: String::new(),
            assistant: None,
            harness: None,
        }
    }
}

impl Settings {
    pub fn code_style(&self, tinted: bool) -> ro_view_kit::code::Style {
        use ro_view_kit::code::{Indent, Style};
        Style {
            indent: match self.code_indent {
                1 => Indent::Tab,
                2 => Indent::Two,
                4 => Indent::Four,
                _ => Indent::Auto,
            },
            whitespace: self.code_whitespace,
            guides: self.code_guides,
            tinted,
        }
    }

    pub fn remember_code(&mut self, style: ro_view_kit::code::Style) {
        use ro_view_kit::code::Indent;
        self.code_indent = match style.indent {
            Indent::Auto => 0,
            Indent::Tab => 1,
            Indent::Two => 2,
            Indent::Four => 4,
        };
        self.code_whitespace = style.whitespace;
        self.code_guides = style.guides;
    }

    /// Повреждённые настройки не мешают запуску: берутся обычные.
    pub fn load(folder: &Path) -> Self {
        let bytes = read(&path(folder), MAX_BYTES).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path, language: Language) -> Result<(), String> {
        store(&path(folder), self, language)
    }

    pub fn language(&self) -> Option<Language> {
        self.language.as_deref().and_then(Language::from_tag)
    }

    pub fn theme(&self) -> Theme {
        Theme::from_id(&self.theme).unwrap_or_default()
    }
}

/// Записывает данные программы, если они изменились.
pub fn store<T: Serialize>(path: &Path, value: &T, language: Language) -> Result<(), String> {
    let text = |error: ro_storage::StorageError| error.localize(language);
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    match read(path, u64::MAX) {
        Ok(old) if old == bytes => Ok(()),
        Ok(old) => replace(path, &bytes, &Fingerprint::of(&old))
            .map(drop)
            .map_err(text),
        Err(_) => write_new(path, &bytes).map(drop).map_err(text),
    }
}

fn path(folder: &Path) -> PathBuf {
    folder.join("settings.json")
}
