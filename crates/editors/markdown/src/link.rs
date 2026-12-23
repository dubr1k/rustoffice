//! Ссылки между заметками и на места внутри них.

use std::collections::HashMap;

use ro_source::Source;

use crate::commands::headings;
use crate::picture::{decode, local_path, local_picture};

/// Куда ведёт ссылка, которая не выходит в сеть.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLink {
    /// Файл. `None` — та же заметка.
    pub file: Option<NoteFile>,
    /// Заголовок или метка абзаца `^метка`.
    pub place: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteFile {
    /// Путь от папки заметки.
    Path(String),
    /// Имя из `[[имя]]`: файл ищется во всех папках заметок.
    Name(String),
}

/// Разбирает адрес из предпросмотра. `None` — ссылка ведёт в сеть.
pub fn note_link(target: &str) -> Option<NoteLink> {
    let wiki = target
        .strip_prefix("[[")
        .and_then(|own| own.strip_suffix("]]"));
    let address = wiki.unwrap_or(target);
    let (path, place) = address.split_once('#').unwrap_or((address, ""));
    // `Заметка#Глава#Раздел` ведёт к последнему заголовку.
    let place = place.rsplit('#').next().unwrap_or_default().trim();
    let place = decode(place).unwrap_or_else(|| place.to_owned());
    let place = (!place.is_empty()).then_some(place);
    if path.trim().is_empty() {
        return place.is_some().then_some(NoteLink { file: None, place });
    }
    let path = match wiki {
        // В имени заметки знак вопроса — обычный.
        Some(_) => local_path(path)?,
        None => local_picture(path)?,
    };
    let file = match wiki {
        Some(_) => NoteFile::Name(path),
        None => NoteFile::Path(path),
    };
    Some(NoteLink {
        file: Some(file),
        place,
    })
}

/// Место заголовка по его тексту или якорю GitHub, абзаца — по `^метке`.
pub fn place_of(source: &Source, name: &str) -> Option<usize> {
    if let Some(mark) = name.strip_prefix('^') {
        return marked(source, mark);
    }
    let wanted = anchor(name);
    let anchors = anchors(source).into_iter();
    let mut places = anchors.zip(headings(source));
    let found =
        places.find(|((_, own), heading)| *own == wanted || heading.text().trim() == name.trim());
    found.map(|((start, _), _)| start)
}

/// Начало каждого заголовка и его якорь. Второй заголовок с тем же текстом
/// получает якорь с `-1`.
pub fn anchors(source: &Source) -> Vec<(usize, String)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let headings = headings(source).into_iter();
    let named = headings.map(|heading| {
        let own = anchor(&heading.text());
        let count = seen.entry(own.clone()).or_default();
        *count += 1;
        let name = match *count {
            1 => own,
            same => format!("{own}-{}", same - 1),
        };
        (heading.range.start, name)
    });
    named.collect()
}

fn marked(source: &Source, mark: &str) -> Option<usize> {
    let mut start = 0;
    for line in source.text().split_inclusive('\n') {
        let words = line.trim_end();
        if words.strip_suffix(mark).is_some_and(|rest| {
            let rest = rest.strip_suffix('^');
            rest.is_some_and(|rest| rest.is_empty() || rest.ends_with(char::is_whitespace))
        }) {
            return Some(start);
        }
        start += line.len();
    }
    None
}

/// Якорь заголовка по правилам GitHub: строчные буквы, дефисы вместо пробелов,
/// без знаков препинания.
fn anchor(text: &str) -> String {
    let symbols = text.trim().chars().flat_map(char::to_lowercase);
    symbols
        .filter_map(|symbol| match symbol {
            ' ' => Some('-'),
            '-' | '_' => Some(symbol),
            symbol => symbol.is_alphanumeric().then_some(symbol),
        })
        .collect()
}
