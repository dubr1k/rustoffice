//! Последняя таблица объектов файла.

use super::Entries;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrailerKind {
    /// Текстовая таблица `xref` и словарь `trailer`.
    Table,
    /// Поток объектов, появившийся в PDF 1.5.
    Stream,
}

#[derive(Debug)]
pub(crate) struct Trailer {
    pub kind: TrailerKind,
    pub entries: Entries,
    /// Смещение таблицы. Новая редакция ссылается на неё через `Prev`.
    pub offset: usize,
}

fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let rest = data.get(from..)?;
    rest.windows(what.len())
        .position(|part| part == what)
        .map(|at| at + from)
}

impl Trailer {
    /// Читает таблицу по указателю `startxref`. Возвращает `None`, если
    /// структура нарушена: такой файл можно показать, но не дополнить.
    pub fn read(data: &[u8]) -> Option<Self> {
        if !data.starts_with(b"%PDF-") {
            return None;
        }
        let mark = b"startxref";
        let tail = data.len().saturating_sub(2048);
        let last = data[tail..]
            .windows(mark.len())
            .rposition(|part| part == mark)?;
        let digits = data[tail + last + mark.len()..].trim_ascii_start();
        let end = digits
            .iter()
            .position(|byte| !byte.is_ascii_digit())
            .unwrap_or(digits.len());
        let offset: usize = std::str::from_utf8(&digits[..end]).ok()?.parse().ok()?;
        let table = data.get(offset..)?;
        let (kind, at) = if table.starts_with(b"xref") {
            let mark = b"trailer";
            (TrailerKind::Table, find(data, mark, offset)? + mark.len())
        } else {
            let at = find(data, b"obj", offset)?;
            let head = data[offset..at].iter();
            let is_object = head.clone().count() < 24
                && head
                    .clone()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_whitespace());
            (is_object.then_some(TrailerKind::Stream)?, at + 3)
        };
        let entries = Entries::parse(&data[at..])?;
        entries.get("Root")?;
        Some(Self {
            kind,
            entries,
            offset,
        })
    }

    pub fn size(&self) -> Option<u32> {
        std::str::from_utf8(self.entries.get("Size")?)
            .ok()?
            .trim()
            .parse()
            .ok()
    }
}
