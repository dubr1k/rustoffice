//! Правка текста на месте. Вместе со знаками сдвигаются все таблицы, где
//! записано, с какого места действует оформление.

use std::collections::{BTreeMap, BTreeSet};

use super::{OBJECT, Track, object};
use crate::file::{Draft, Message};

/// Правки одного текста по номерам его абзацев.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Прежний и новый текст абзаца.
    pub texts: BTreeMap<usize, (String, String)>,
    pub removed: BTreeSet<usize>,
    /// Новые абзацы: после какого стоят и что в них. `None` — в самом начале.
    pub added: Vec<(Option<usize>, String)>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty() && self.removed.is_empty() && self.added.is_empty()
    }
}

/// Итог правки.
pub struct Written {
    pub message: Vec<u8>,
    /// Каким должен прочитаться текст.
    pub lines: Vec<String>,
    /// Абзац прочитан не так, как его видел редактор, и остался прежним.
    pub has_refused: bool,
}

/// Абзац в общей строке. Места — в UTF-16.
#[derive(Debug, Default)]
struct Row {
    start: usize,
    end: usize,
    /// Знак, которым кончается абзац. У последнего его нет.
    close: Option<char>,
    /// Знаки, которые видит редактор, и их места.
    letters: Vec<(char, usize)>,
}

impl Row {
    fn text(&self) -> String {
        self.letters.iter().map(|own| own.0).collect()
    }

    /// Абзац заканчивается разрывом, который сам по себе не текст.
    fn is_special(&self) -> bool {
        self.close.is_some_and(|own| own != '\n')
    }
}

/// Удаление целого абзаца не должно заодно стереть невидимые данные:
/// вложения, знаки сносок или скрытый при рецензировании текст.
fn can_apply(changes: &Changes, rows: &[Row]) -> bool {
    let present = |index: &usize| *index < rows.len() && !changes.removed.contains(index);
    let valid = |text: &str| {
        text.chars().all(|symbol| {
            symbol != OBJECT && (!symbol.is_control() || matches!(symbol, '\n' | '\t'))
        })
    };
    changes.removed.iter().all(|index| {
        rows.get(*index).is_some_and(|row| {
            let width: usize = row
                .letters
                .iter()
                .map(|(letter, _)| letter.len_utf16())
                .sum();
            width == row.end - row.start
        })
    }) && changes
        .texts
        .iter()
        .all(|(index, (_, text))| present(index) && valid(text))
        && changes
            .added
            .iter()
            .all(|(index, text)| index.as_ref().is_none_or(present) && valid(text))
}

/// Замена участка общей строки.
#[derive(Debug)]
struct Splice {
    at: usize,
    end: usize,
    text: String,
}

fn rows(own: Message, text: &str) -> Vec<Row> {
    let mut deleted = Track::new(own, 22, object);
    let mut is_deleted = false;
    let mut output = Vec::new();
    let mut row = Row::default();
    let mut at = 0;
    for symbol in text.chars() {
        if let Some(own) = deleted.advance(at) {
            is_deleted = own.is_some();
        }
        let next = at + symbol.len_utf16();
        match symbol {
            '\n' | '\u{4}' | '\u{5}' | '\u{C}' => {
                row.end = at;
                row.close = Some(symbol);
                let fresh = Row {
                    start: next,
                    ..Row::default()
                };
                output.push(std::mem::replace(&mut row, fresh));
            }
            _ if is_deleted => {}
            '\r' | '\u{B}' | '\u{2028}' => row.letters.push(('\n', at)),
            OBJECT => {}
            '\t' => row.letters.push(('\t', at)),
            other if other.is_control() => {}
            other => row.letters.push((other, at)),
        }
        at = next;
    }
    row.end = at;
    output.push(row);
    output
}

/// Абзацы так, как их видит редактор: без объектов и удалённого рецензентом.
pub fn lines(own: Message) -> Vec<String> {
    let text = own.texts(3).concat();
    rows(own, &text).iter().map(Row::text).collect()
}

/// Знаки, которые можно вставить в текст.
fn clean(text: &str) -> String {
    let own = text.chars().filter_map(|symbol| match symbol {
        '\n' => Some('\u{2028}'),
        '\t' => Some('\t'),
        OBJECT => None,
        other => (!other.is_control()).then_some(other),
    });
    own.collect()
}

fn width(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Замены внутри абзаца: только те слова, которые изменились.
fn change(row: &Row, before: &str, after: &str, output: &mut Vec<Splice>) {
    let (old, new) = (ro_difference::words(before), ro_difference::words(after));
    let mut place = 0;
    for step in ro_difference::compare(&old, &new) {
        let old = old[step.old].concat();
        let count = old.chars().count();
        let range = place..place + count;
        place += count;
        if step.is_same {
            continue;
        }
        let fresh = new[step.new].concat();
        // У слова меняется только середина.
        let same = old.chars().zip(fresh.chars()).take_while(|(a, b)| a == b);
        let start = same.count();
        let left = count.min(fresh.chars().count()) - start;
        let ends = old.chars().rev().zip(fresh.chars().rev()).take(left);
        let end = ends.take_while(|(a, b)| a == b).count();
        let length = fresh.chars().count() - end - start;
        let mut text = clean(&fresh.chars().skip(start).take(length).collect::<String>());
        let range = range.start + start..range.end - end;
        if range.is_empty() {
            let at = match range.start.checked_sub(1).map(|own| row.letters[own]) {
                Some((letter, at)) => at + letter.len_utf16(),
                None => row.start,
            };
            output.push(Splice { at, end: at, text });
            continue;
        }
        // Объекты между удалёнными знаками остаются.
        let mut current: Option<(usize, usize)> = None;
        for (letter, at) in &row.letters[range] {
            let next = at + letter.len_utf16();
            match &mut current {
                Some((_, end)) if end == at => *end = next,
                _ => {
                    if let Some((at, end)) = current.replace((*at, next)) {
                        let text = std::mem::take(&mut text);
                        output.push(Splice { at, end, text });
                    }
                }
            }
        }
        output.extend(current.map(|(at, end)| Splice { at, end, text }));
    }
}

/// Замены всего текста и то, что должно получиться.
fn plan(rows: &[Row], changes: &Changes) -> (Vec<Splice>, Vec<String>, bool) {
    let mut splices = Vec::new();
    let mut lines = Vec::new();
    let mut has_refused = false;
    let mut added: BTreeMap<Option<usize>, Vec<String>> = BTreeMap::new();
    for (after, text) in &changes.added {
        added.entry(*after).or_default().push(clean(text));
    }
    let seen = |own: &String| own.replace('\u{2028}', "\n");
    if let Some(head) = added.remove(&None) {
        lines.extend(head.iter().map(seen));
        splices.push(Splice {
            at: 0,
            end: 0,
            text: head.iter().map(|own| format!("{own}\n")).collect(),
        });
    }
    let mut index = 0;
    while let Some(row) = rows.get(index) {
        if changes.removed.contains(&index) {
            // Подряд удалённые абзацы уходят вместе до первого разрыва.
            let first = index;
            while !rows[index].is_special()
                && index + 1 < rows.len()
                && changes.removed.contains(&(index + 1))
            {
                index += 1;
            }
            let last = &rows[index];
            let before = first.checked_sub(1).map(|own| &rows[own]);
            let (at, end) = match last.close {
                Some('\n') => (row.start, last.end + 1),
                None if before.is_some_and(|own| !own.is_special()) => (row.start - 1, last.end),
                _ => {
                    lines.push(String::new());
                    (row.start, last.end)
                }
            };
            splices.push(Splice {
                at,
                end,
                text: String::new(),
            });
        } else {
            let own = row.text();
            match changes.texts.get(&index) {
                Some((before, after)) if *before == own => {
                    change(row, before, after, &mut splices);
                    lines.push(seen(&clean(after)));
                }
                known => {
                    has_refused |= known.is_some();
                    lines.push(own);
                }
            }
        }
        for own in added.remove(&Some(index)).unwrap_or_default() {
            lines.push(seen(&own));
            let at = rows[index].end;
            splices.push(Splice {
                at,
                end: at,
                text: format!("\n{own}"),
            });
        }
        index += 1;
    }
    // Место среди удалённых абзацев бывает только у ошибочной правки.
    has_refused |= !added.is_empty();
    splices.sort_by_key(|own| own.at);
    (splices, lines, has_refused)
}

/// Что привязано к месту в тексте.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tie {
    /// Свойство абзаца: стоит в его начале.
    Paragraph,
    /// Свойство знаков до следующей записи.
    Letters,
    /// Сам знак-заменитель.
    Object,
    /// Участок с длиной.
    Range,
}

fn tie(field: u64) -> Option<Tie> {
    match field {
        5 | 6 | 7 | 12 | 14 | 17 | 24 | 28 => Some(Tie::Paragraph),
        8 | 11 | 15 | 18..=23 | 27 => Some(Tie::Letters),
        9 | 16 => Some(Tie::Object),
        25 | 26 => Some(Tie::Range),
        _ => None,
    }
}

struct Shift<'a> {
    splices: &'a [Splice],
    /// Первая вставка добавляет целые абзацы перед исходным текстом.
    has_head: bool,
    /// Начала абзацев в прежнем и в новом тексте.
    starts: BTreeSet<usize>,
    fresh: BTreeSet<usize>,
    original_length: usize,
    length: usize,
}

impl Shift<'_> {
    /// Новое место. `None` — знак удалён.
    fn place(&self, at: usize, tie: Tie) -> Option<usize> {
        let mut added = 0;
        let mut dropped = 0;
        for (index, own) in self.splices.iter().enumerate() {
            if own.at > at {
                break;
            }
            let fresh = width(&own.text);
            if own.at == own.end && own.at == at {
                let stays = match tie {
                    // Абзацы наследуют начальный стиль. Ссылки и пометки
                    // знаков остаются у исходного текста.
                    Tie::Paragraph => true,
                    _ if self.has_head && index == 0 => false,
                    Tie::Object => false,
                    // Новые знаки продолжают оформление тех, что слева.
                    Tie::Letters | Tie::Range => self.starts.contains(&at),
                };
                added += if stays { 0 } else { fresh };
                continue;
            }
            if at >= own.end {
                added += fresh;
                dropped += own.end - own.at;
                continue;
            }
            return match tie {
                Tie::Object => None,
                _ if at == own.at => Some(at + added - dropped),
                _ => Some(own.at + added + fresh - dropped),
            };
        }
        Some(at + added - dropped)
    }

    /// Таблица с новыми местами. Из записей на одном месте действует последняя.
    fn table(&self, own: Message, tie: Tie) -> Option<Vec<u8>> {
        let mut entries: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut other = Draft::default();
        for (field, raw, entry) in own.fields()? {
            let Some(entry) = entry.filter(|_| field == 1) else {
                other.raw(raw);
                continue;
            };
            if tie == Tie::Range {
                let range = entry.message(1)?;
                let (at, length) = (range.size(1)?, range.size(2)?);
                let end = at.checked_add(length)?;
                if end > self.original_length {
                    return None;
                }
                let start = self.place(at, tie)?;
                let end = self.place(end, tie)?;
                if end <= start {
                    continue;
                }
                let sizes = [(1, start as u64), (2, (end - start) as u64)];
                let range = range.with_numbers(&sizes)?;
                let mut fresh = Draft::default();
                fresh.bytes(1, &range);
                for (field, raw, _) in entry.fields()? {
                    if field != 1 {
                        fresh.raw(raw);
                    }
                }
                entries.push((start, fresh.finish()));
                continue;
            }
            let original = entry.size(1).unwrap_or(0);
            if original > self.original_length {
                return None;
            }
            let Some(at) = self.place(original, tie) else {
                continue;
            };
            let is_lost = match tie {
                Tie::Paragraph => !self.fresh.contains(&at),
                _ => at > self.length,
            };
            if is_lost {
                continue;
            }
            let fresh = entry.with_numbers(&[(1, at as u64)])?;
            match entries.last_mut() {
                Some(last) if last.0 == at => last.1 = fresh,
                _ => entries.push((at, fresh)),
            }
        }
        let mut output = Draft::default();
        for (_, own) in entries {
            output.bytes(1, &own);
        }
        output.raw(&other.finish());
        Some(output.finish())
    }
}

fn starts(rows: &[Row]) -> BTreeSet<usize> {
    rows.iter().map(|own| own.start).collect()
}

/// Применяет правки. `None` — нельзя однозначно определить место правки
/// либо сдвинуть все вложения и записи оформления без потерь.
pub fn write(own: Message, changes: &Changes) -> Option<Written> {
    let text = own.texts(3).concat();
    let old = rows(own, &text);
    if !can_apply(changes, &old) {
        return None;
    }
    let (splices, lines, has_refused) = plan(&old, changes);
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut fresh: Vec<u16> = Vec::with_capacity(units.len());
    let mut at = 0;
    for own in &splices {
        fresh.extend_from_slice(units.get(at..own.at)?);
        fresh.extend(own.text.encode_utf16());
        at = own.end;
    }
    fresh.extend_from_slice(units.get(at..)?);
    let fresh = String::from_utf16(&fresh).ok()?;
    let shift = Shift {
        splices: &splices,
        has_head: changes.added.iter().any(|(after, _)| after.is_none()),
        starts: starts(&old),
        fresh: starts(&rows(Message::default(), &fresh)),
        original_length: units.len(),
        length: width(&fresh),
    };
    let mut output = Draft::default();
    let mut is_written = false;
    for (field, raw, inner) in own.fields()? {
        match (field, inner) {
            (3, _) => {
                if !std::mem::replace(&mut is_written, true) {
                    output.bytes(3, fresh.as_bytes());
                }
            }
            (1 | 2 | 4 | 10, _) => output.raw(raw),
            (_, Some(own)) => output.bytes(field, &shift.table(own, tie(field)?)?),
            _ => return None,
        }
    }
    if !is_written {
        output.bytes(3, fresh.as_bytes());
    }
    Some(Written {
        message: output.finish(),
        lines,
        has_refused,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Текст с таблицами: поле и места записей с номерами объектов.
    fn story(text: &str, tables: &[(u64, &[(usize, u64)])]) -> Vec<u8> {
        let mut output = Draft::default();
        output.bytes(3, text.as_bytes());
        for (field, entries) in tables {
            let mut table = Draft::default();
            for (at, id) in *entries {
                let mut link = Draft::default();
                link.number(1, *id);
                let mut entry = Draft::default();
                entry.number(1, *at as u64);
                entry.bytes(2, &link.finish());
                table.bytes(1, &entry.finish());
            }
            output.bytes(*field, &table.finish());
        }
        output.finish()
    }

    fn places(own: Message, field: u64) -> Vec<(usize, u64)> {
        let table = own.message(field).unwrap_or_default();
        let read = |own: Message| (own.size(1).unwrap(), own.reference(2).unwrap_or(0));
        table.messages(1).map(read).collect()
    }

    fn changed(before: &str, after: &str) -> (String, String) {
        (before.to_owned(), after.to_owned())
    }

    #[test]
    fn styles_follow_their_text() {
        // Слово «два» полужирное, у второго абзаца свой стиль.
        let own = story(
            "раз два\nтри\u{FFFC} четыре",
            &[
                (5, &[(0, 10), (8, 11)]),
                (8, &[(0, 0), (4, 20), (7, 0)]),
                (9, &[(11, 30)]),
            ],
        );
        let own = Message::new(&own);
        let changes = Changes {
            texts: BTreeMap::from([
                (0, changed("раз два", "первый раз двадцать")),
                (1, changed("три четыре", "три пять")),
            ]),
            ..Changes::default()
        };
        let written = write(own, &changes).unwrap();
        let own = Message::new(&written.message);
        assert_eq!(
            own.text(3).as_deref(),
            Some("первый раз двадцать\nтри\u{FFFC} пять")
        );
        assert_eq!(lines(own), written.lines);
        assert_eq!(places(own, 5), [(0, 10), (20, 11)]);
        assert_eq!(places(own, 8), [(0, 0), (11, 20), (19, 0)]);
        assert_eq!(places(own, 9), [(23, 30)]);
    }

    #[test]
    fn paragraphs_are_added_and_removed() {
        let own = story("а\nб\nв", &[(5, &[(0, 1), (2, 2), (4, 3)])]);
        let own = Message::new(&own);
        let changes = Changes {
            removed: BTreeSet::from([1]),
            added: vec![(None, "ноль".into()), (Some(2), "г\nд".into())],
            ..Changes::default()
        };
        let written = write(own, &changes).unwrap();
        assert_eq!(written.lines, ["ноль", "а", "в", "г\nд"]);
        let own = Message::new(&written.message);
        assert_eq!(own.text(3).as_deref(), Some("ноль\nа\nв\nг\u{2028}д"));
        assert_eq!(lines(own), written.lines);
        assert_eq!(places(own, 5), [(0, 1), (7, 3)]);
    }

    #[test]
    fn the_last_paragraphs_and_breaks_are_kept_in_order() {
        let own = story("а\nб\nв", &[(5, &[(0, 1), (2, 2)])]);
        let changes = Changes {
            removed: BTreeSet::from([1, 2]),
            ..Changes::default()
        };
        let written = write(Message::new(&own), &changes).unwrap();
        let own = Message::new(&written.message);
        assert_eq!(own.text(3).as_deref(), Some("а"));
        assert_eq!(
            (written.lines, places(own, 5)),
            (vec!["а".to_owned()], vec![(0, 1)])
        );
        // Разрыв раздела переживает удаление своего абзаца.
        let own = story("а\u{4}б", &[(17, &[(0, 1), (2, 2)])]);
        let changes = Changes {
            removed: BTreeSet::from([0, 1]),
            ..Changes::default()
        };
        let written = write(Message::new(&own), &changes).unwrap();
        let own = Message::new(&written.message);
        assert_eq!(own.text(3).as_deref(), Some("\u{4}"));
        assert_eq!(lines(own), written.lines);
        assert_eq!(places(own, 17), [(0, 1), (1, 2)]);
    }

    #[test]
    fn unknown_tables_and_other_texts_are_refused() {
        let own = story("а", &[(40, &[(0, 1)])]);
        assert!(write(Message::new(&own), &Changes::default()).is_none());
        let own = story("а", &[]);
        let changes = Changes {
            texts: BTreeMap::from([(0, changed("б", "в"))]),
            ..Changes::default()
        };
        let written = write(Message::new(&own), &changes).unwrap();
        assert!(written.has_refused && written.lines == ["а"]);
    }

    #[test]
    fn removing_an_invisible_object_or_a_review_deletion_is_refused() {
        let changes = Changes {
            removed: BTreeSet::from([0]),
            ..Changes::default()
        };
        let attached = story("Сноска\u{E}\nвторая", &[(16, &[(6, 42)])]);
        let object = story("а\u{FFFC}\nвторая", &[(9, &[(1, 42)])]);
        let reviewed = story("скрыто\nвторая", &[(22, &[(0, 7), (6, 0)])]);
        for bytes in [attached, object, reviewed] {
            assert!(write(Message::new(&bytes), &changes).is_none());
        }
    }

    #[test]
    fn invalid_paragraph_numbers_cannot_redirect_an_edit() {
        let own = story("один", &[]);
        let own = Message::new(&own);
        let mut changes = Changes::default();
        changes.added.push((Some(1), "лишний".to_owned()));
        assert!(write(own, &changes).is_none());
        changes.added.clear();
        changes.removed.insert(7);
        assert!(write(own, &changes).is_none());
        changes.removed.clear();
        changes.texts.insert(1, changed("старый", "новый"));
        assert!(write(own, &changes).is_none());
    }

    #[test]
    fn new_paragraph_does_not_inherit_the_first_link_or_object() {
        let own = story(
            "Заголовок\u{FFFC}",
            &[(5, &[(0, 10)]), (11, &[(0, 12)]), (9, &[(9, 15)])],
        );
        let changes = Changes {
            added: vec![(None, "📌".to_owned())],
            ..Changes::default()
        };
        let result = write(Message::new(&own), &changes).unwrap();
        let own = Message::new(&result.message);
        assert_eq!(places(own, 5), [(0, 10)]);
        assert_eq!(places(own, 11), [(3, 12)]);
        assert_eq!(places(own, 9), [(12, 15)]);
    }

    #[test]
    fn invalid_utf16_offsets_cannot_overflow_on_insertion() {
        let own = story("📌", &[(8, &[(usize::MAX, 12)])]);
        let changes = Changes {
            added: vec![(None, "Перед".to_owned())],
            ..Changes::default()
        };
        assert!(write(Message::new(&own), &changes).is_none());
    }
}
