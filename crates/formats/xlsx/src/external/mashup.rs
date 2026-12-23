//! Запросы Power Query. Лежат в `customXml` как вложенный пакет в base64
//! (MS-QDEFF): версия, длина, пакет с текстом M. Текст только показывается.

mod steps;

use ro_codecs::base64;
use ro_codecs::xml::XmlTree;
use ro_opc::Package;
use ro_sheets::Query;

use crate::XlsxError;

const MASHUP: &str = "http://schemas.microsoft.com/DataMashup";
const SECTION: &str = "Formulas/Section1.m";
/// Длиннее в одной книге текста запросов не показываем.
const MAX_TEXT: usize = 4 << 20;

pub(super) fn queries(package: &Package, main: &str) -> Result<Vec<Query>, XlsxError> {
    let relationships = package.relationships(main)?;
    let items = relationships.iter().filter(|own| own.is_kind("customXml"));
    let mut output = Vec::new();
    for item in items.filter(|own| !own.is_external()) {
        let Ok(bytes) = package.part(&item.target) else {
            continue;
        };
        let Some(text) = text(bytes).filter(|text| text.contains(MASHUP)) else {
            continue;
        };
        // Повреждённое описание не мешает открыть книгу: оно сохранится как есть.
        if let Some(section) = section(package, &item.target, &text) {
            output.extend(split(&section));
        }
    }
    Ok(output)
}

/// Excel записывает эту часть в UTF-16.
fn text(bytes: &[u8]) -> Option<String> {
    let units = |read: fn([u8; 2]) -> u16| {
        let (pairs, _) = bytes[2..].as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|pair| read(*pair)).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, ..] => units(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => units(u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

fn section(package: &Package, name: &str, text: &str) -> Option<String> {
    let text = text.trim_start_matches('\u{feff}');
    let tree = XmlTree::parse(name, text.as_bytes(), package.limits()).ok()?;
    let root = tree.root();
    if !tree.is(root, MASHUP, "DataMashup") {
        return None;
    }
    let encoded: String = tree.text(root).split_whitespace().collect();
    let data = base64::decode(&encoded)?;
    let length = data.get(4..8)?.try_into().ok().map(u32::from_le_bytes)?;
    let inner = data.get(8..)?.get(..usize::try_from(length).ok()?)?;
    let inner = Package::open(inner.to_vec(), *package.limits()).ok()?;
    let section = inner.part(SECTION).ok()?;
    let section = section.get(..section.len().min(MAX_TEXT))?;
    Some(String::from_utf8_lossy(section).into_owned())
}

/// Делит раздел `shared Имя = …;` на запросы. Точка с запятой внутри строк,
/// имён в кавычках и примечаний ничего не заканчивает.
fn split(section: &str) -> Vec<Query> {
    let mut output = Vec::new();
    let (mut start, mut at) = (0, 0);
    while at < section.len() {
        let rest = &section[at..];
        if rest.starts_with('"') {
            at += quoted(rest);
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            at += rest.find("*/").map_or(rest.len(), |end| end + 2);
        } else if rest.starts_with(';') {
            output.extend(query(&section[start..at]));
            at += 1;
            start = at;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    output.extend(query(&section[start..]));
    output
}

/// Длина строки в кавычках. Удвоенная кавычка строку не закрывает.
fn quoted(text: &str) -> usize {
    let mut at = 1;
    while let Some(end) = text[at..].find('"') {
        at += end + 1;
        if !text[at..].starts_with('"') {
            return at;
        }
        at += 1;
    }
    text.len()
}

fn query(text: &str) -> Option<Query> {
    let text = without_attributes(without_notes(text));
    let rest = text.strip_prefix("shared")?.trim_start();
    let (name, body) = match rest.strip_prefix('#') {
        Some(rest) if rest.starts_with('"') => {
            let end = quoted(rest);
            let name = rest.get(1..end.checked_sub(1)?)?;
            (name.replace("\"\"", "\""), &rest[end..])
        }
        _ => {
            let (name, _) = rest.split_once('=')?;
            (name.trim().to_owned(), &rest[name.len()..])
        }
    };
    let expression = body.trim_start().strip_prefix('=')?.trim();
    Some(Query {
        name,
        steps: steps::names(expression).unwrap_or_default(),
        text: expression.to_owned(),
    })
}

/// Пропускает пробелы и примечания перед запросом.
fn without_notes(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        let rest = match text.get(..2) {
            Some("//") => text.split_once('\n').map(|(_, rest)| rest),
            Some("/*") => text.split_once("*/").map(|(_, rest)| rest),
            _ => return text,
        };
        text = rest.unwrap_or_default().trim_start();
    }
}

/// Перед запросом бывает описание в квадратных скобках: `[ Description = "…" ]`.
fn without_attributes(text: &str) -> &str {
    if !text.starts_with('[') {
        return text;
    }
    let (mut at, mut depth) = (0, 0usize);
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with('"') {
            at += quoted(rest);
            continue;
        }
        match rest.chars().next() {
            Some('[') => depth += 1,
            Some(']') if depth == 1 => return without_notes(&rest[1..]),
            Some(']') => depth -= 1,
            _ => {}
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_is_split_into_queries() {
        let text = "section Section1;\r\n\r\nshared Sales = let a = \"x;\"\"y\" in a;\r\n\
                    [ Description = \"[old]\" ]\r\n// note\r\nshared #\"Net \"\"A\"\"\" = 1 /* ; */ + 2; // ;";
        let queries = split(text);
        let queries: Vec<_> = queries.iter().map(|own| (&*own.name, &*own.text)).collect();
        assert_eq!(
            queries,
            [
                ("Sales", "let a = \"x;\"\"y\" in a"),
                ("Net \"A\"", "1 /* ; */ + 2"),
            ]
        );
    }
}
