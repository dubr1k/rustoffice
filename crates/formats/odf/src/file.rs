//! Открытие файла: архив с частями или один файл XML.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::xml::NodeId;
use ro_opc::Package;

use crate::{OdfError, Part, Styles};

/// Что внутри. Шаблоны читаются как обычные документы.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Text,
    Table,
    Slides,
}

const PLACE: &str = "application/vnd.oasis.opendocument.";
/// Где искать объявление вида в несжатом начале архива и в файле XML.
const HEAD: usize = 16 * 1024;

impl Family {
    fn of_kind(kind: &str) -> Option<Self> {
        let name = kind.trim().strip_prefix(PLACE)?;
        match name.strip_suffix("-template").unwrap_or(name) {
            "text" | "text-master" | "text-web" => Some(Self::Text),
            "spreadsheet" => Some(Self::Table),
            "presentation" | "graphics" => Some(Self::Slides),
            _ => None,
        }
    }

    pub(crate) fn kind(self) -> &'static str {
        match self {
            Self::Text => "application/vnd.oasis.opendocument.text",
            Self::Table => "application/vnd.oasis.opendocument.spreadsheet",
            Self::Slides => "application/vnd.oasis.opendocument.presentation",
        }
    }

    /// Вид документа по началу файла, без разбора.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        let head = &bytes[..bytes.len().min(HEAD)];
        let is_archive = head.starts_with(b"PK\x03\x04");
        let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
        let is_xml = text.trim_ascii_start().starts_with(b"<") && find(text, b"office:document");
        if !is_archive && !is_xml {
            return None;
        }
        let start = head
            .windows(PLACE.len())
            .position(|window| window == PLACE.as_bytes())?;
        // В архиве эта часть обязана быть первой, иначе это имя чего-то другого.
        if is_archive && start > 128 {
            return None;
        }
        let tail = &head[start..];
        let end = tail
            .iter()
            .position(|byte| !(byte.is_ascii_lowercase() || b"/.-".contains(byte)));
        let kind = std::str::from_utf8(&tail[..end.unwrap_or(tail.len())]).ok()?;
        // За видом в архиве сразу идёт следующая запись, она начинается с «PK».
        Self::of_kind(kind)
    }
}

fn find(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|window| window == what)
}

/// Открытый документ.
#[derive(Debug, Clone)]
pub struct OdfFile {
    pub family: Family,
    pub content: Part,
    pub styles: Styles,
    pub(crate) meta: Option<Part>,
    /// Настройки вида: масштаб, закреплённые строки, открытый лист.
    settings: Option<Part>,
    /// Архив с рисунками. У документа из одного файла его нет.
    package: Option<Package>,
    limits: Limits,
}

impl OdfFile {
    pub fn open(bytes: impl Into<Arc<[u8]>>, limits: Limits) -> Result<Self, OdfError> {
        let bytes = bytes.into();
        let family = Family::sniff(&bytes).ok_or(OdfError::NotOdf)?;
        if !bytes.starts_with(b"PK") {
            let whole = Part::parse("content.xml", &bytes, &limits)?;
            return Ok(Self {
                family,
                styles: Styles::read(&whole, None),
                meta: Some(whole.clone()),
                settings: Some(whole.clone()),
                content: whole,
                package: None,
                limits,
            });
        }
        let package = Package::open_archive(bytes, limits)?;
        if let Ok(manifest) = package.part("META-INF/manifest.xml")
            && find(manifest, b"encryption-data")
        {
            return Err(OdfError::Locked);
        }
        let part = |name: &str| match package.part(name) {
            Ok(bytes) => Part::parse(name, bytes, &limits).map(Some),
            Err(_) => Ok(None),
        };
        let content = part("content.xml")?.ok_or(OdfError::NotOdf)?;
        let common = part("styles.xml")?;
        Ok(Self {
            family,
            styles: Styles::read(&content, common),
            // Без свойств документ всё равно читается.
            meta: part("meta.xml").ok().flatten(),
            settings: part("settings.xml").ok().flatten(),
            content,
            package: Some(package),
            limits,
        })
    }

    /// Часть архива по адресу из документа. Адреса наружу не открываются.
    pub fn resource(&self, address: &str) -> Option<&[u8]> {
        let name = address.strip_prefix("./").unwrap_or(address);
        self.package.as_ref()?.part(name).ok()
    }

    /// Вложенный документ со своими стилями: диаграмма или формула.
    pub fn object(&self, address: &str) -> Option<(Part, Styles)> {
        let folder = address.trim_end_matches('/');
        let part = |name: &str| {
            let name = format!("{folder}/{name}");
            Part::parse(&name, self.resource(&name)?, &self.limits).ok()
        };
        let content = part("content.xml")?;
        let styles = Styles::read(&content, part("styles.xml"));
        Some((content, styles))
    }

    /// Значение настройки вида. `path` — имена вложенных наборов, начиная с
    /// внешнего: у таблицы это набор видов, вид, листы и имя листа.
    pub fn setting(&self, path: &[&str], name: &str) -> Option<String> {
        let part = self.settings.as_ref()?;
        let named = |node: NodeId, wanted: &str| {
            let own = part.attribute(node, "config:name");
            // Первый вид книги безымянный.
            wanted.is_empty() || own.as_deref() == Some(wanted)
        };
        let mut node = part.child(part.root(), "office:settings")?;
        for wanted in path {
            node = part.elements(node).find(|node| named(*node, wanted))?;
        }
        let mut items = part.children(node, "config:config-item");
        let item = items.find(|node| named(*node, name))?;
        Some(part.text(item).trim().to_owned())
    }

    pub fn has_macros(&self) -> bool {
        let mut names = self.package.iter().flat_map(Package::part_names);
        names.any(|name| {
            name.split('/').any(|part| {
                part.eq_ignore_ascii_case("Basic") || part.eq_ignore_ascii_case("Scripts")
            })
        }) || self.content.descendants(self.content.root()).any(|node| {
            matches!(
                self.content.name(node),
                ("office", "script") | ("script", "event-listener")
            )
        })
    }

    /// Наличие части подписи не доказывает её подлинность. При записи
    /// через OOXML эти части исчезнут, поэтому важен сам факт их наличия.
    pub fn has_signature(&self) -> bool {
        self.package
            .iter()
            .flat_map(Package::part_names)
            .any(|name| {
                name.split_once('/').is_some_and(|(directory, file)| {
                    directory.eq_ignore_ascii_case("META-INF")
                        && file.to_ascii_lowercase().ends_with("signatures.xml")
                })
            })
    }
}
