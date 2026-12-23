//! Запись значений в таблицу: полосы строк, список текстов и счётчики.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::record::{self, Change, Fresh};
use crate::edit::Edits;
use crate::file::{Draft, File, Message};
use crate::ids;

/// Новое значение ячейки до записи.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Blank,
    Number(f64),
    Bool(bool),
    Text(Rc<str>),
    Error,
}

/// Правки ячеек по строкам и столбцам: значение и осталась ли формула.
pub type Cells = BTreeMap<(u32, u32), (Value, bool)>;

/// Строк в полосе, если таблица не говорит иначе.
const TILE: u64 = 256;

/// Описание и содержимое таблицы.
pub fn model(file: &File, id: u64) -> Option<Message<'_>> {
    let info = file.object(id)?;
    let info = match info.kind {
        ids::PAGES_TABLE => info.message.message(1)?,
        _ => info.message,
    };
    file.get(info.reference(2), &[ids::TABLE_MODEL])
}

/// Записывает ячейки таблицы `id`. `None` — таблица устроена иначе, и правок
/// в ней нет.
pub fn write(edits: &mut Edits, id: u64, cells: &Cells) -> Option<()> {
    let file = edits.file;
    let store = model(file, id)?.message(4)?;
    let (keys, strings) = Strings::plan(edits, store.reference(4)?, cells)?;
    let tiles = store.message(3)?;
    let size = tiles.number(2).filter(|own| *own > 0).unwrap_or(TILE);
    let mut rows: BTreeMap<u64, BTreeMap<u64, BTreeMap<u32, Change>>> = BTreeMap::new();
    for ((row, column), (value, keeps_formula)) in cells {
        let value = match value {
            Value::Blank => Fresh::Blank,
            Value::Number(own) => Fresh::Number(*own),
            Value::Bool(own) => Fresh::Bool(*own),
            Value::Text(own) => Fresh::Text(*keys.get(own)?),
            Value::Error => Fresh::Error,
        };
        let change = Change {
            value,
            keeps_formula: *keeps_formula,
        };
        let row = u64::from(*row);
        let tile = rows.entry(row / size).or_default();
        tile.entry(row % size).or_default().insert(*column, change);
    }
    let mut ready = Vec::new();
    let mut freed = Vec::new();
    let mut added = Vec::new();
    for (index, changes) in rows {
        let mut known = tiles.messages(1);
        let own = known.find(|own| own.number(1).unwrap_or(0) == index)?;
        let id = own.reference(2)?;
        let own = edits.message(id, &[ids::TILE])?;
        let fresh = tile(own, &changes, |row, own| {
            freed.extend(own.freed);
            let row = u32::try_from(index * size + row).unwrap_or(u32::MAX);
            added.extend(own.added.into_iter().map(|column| (row, column)));
        })?;
        ready.push((id, fresh));
    }
    let list = strings.finish(edits, &freed)?;
    let counts = counters(edits, store, &added)?;
    // Всё готово: таблица меняется целиком или не меняется совсем.
    for (id, own) in ready.into_iter().chain(list).chain(counts) {
        edits.put(id, own);
    }
    Some(())
}

fn tile(
    own: Message,
    changes: &BTreeMap<u64, BTreeMap<u32, Change>>,
    mut report: impl FnMut(u64, record::Row),
) -> Option<Vec<u8>> {
    const ROWS: u64 = 5;
    let mut left = changes.clone();
    let mut output = Draft::default();
    let mut rows: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut added = 0;
    for (field, raw, inner) in own.fields()? {
        let Some(own) = inner.filter(|_| field == ROWS) else {
            // Число ячеек дописывается ниже.
            if field != 3 {
                output.raw(raw);
            }
            continue;
        };
        let index = own.number(1).unwrap_or(0);
        match left.remove(&index) {
            Some(changes) => {
                let mut fresh = record::row(Some(own), index, &changes)?;
                added += fresh.added.len() as u64;
                rows.push((index, std::mem::take(&mut fresh.message)));
                report(index, fresh);
            }
            None => rows.push((index, own.raw().to_vec())),
        }
    }
    for (index, changes) in left {
        let mut fresh = record::row(None, index, &changes)?;
        added += fresh.added.len() as u64;
        rows.push((index, std::mem::take(&mut fresh.message)));
        report(index, fresh);
    }
    rows.sort_by_key(|own| own.0);
    output.number(3, own.number(3).unwrap_or(0) + added);
    for (_, own) in rows {
        output.bytes(ROWS, &own);
    }
    Some(output.finish())
}

/// Счётчики ячеек у строк и столбцов, где появились новые записи.
fn counters(edits: &Edits, store: Message, added: &[(u32, u32)]) -> Option<Vec<(u64, Vec<u8>)>> {
    let mut rows: HashMap<u64, u64> = HashMap::new();
    let mut columns: HashMap<u64, u64> = HashMap::new();
    for (row, column) in added {
        *rows.entry(u64::from(*row)).or_default() += 1;
        *columns.entry(u64::from(*column)).or_default() += 1;
    }
    let buckets = store.message(1).unwrap_or_default();
    let buckets = buckets.references(2).map(|id| (id, &rows));
    let buckets = buckets.chain(store.reference(2).map(|id| (id, &columns)));
    let mut output = Vec::new();
    for (id, counts) in buckets {
        let Some(own) = edits.message(id, &[ids::HEADERS]) else {
            continue;
        };
        let mut fresh = Draft::default();
        let mut is_changed = false;
        for (field, raw, inner) in own.fields()? {
            let known = inner.filter(|_| field == 2);
            let count = known.and_then(|own| counts.get(&own.number(1).unwrap_or(0)));
            match known.zip(count) {
                Some((own, count)) => {
                    let count = own.number(4).unwrap_or(0) + count;
                    fresh.bytes(field, &own.with_numbers(&[(4, count)])?);
                    is_changed = true;
                }
                None => fresh.raw(raw),
            }
        }
        if is_changed {
            output.push((id, fresh.finish()));
        }
    }
    Some(output)
}

/// Общий список текстов таблицы. Большой список разделён на части.
struct Strings {
    id: u64,
    /// Часть, в которую встанут новые тексты.
    target: u64,
    /// Новые тексты: номер, сколько ячеек его показывают и сам текст.
    fresh: Vec<(u32, u64, Rc<str>)>,
    next: u32,
}

const ENTRIES: u64 = 3;
const SEGMENTS: u64 = 4;

impl Strings {
    /// Раздаёт новым текстам свободные номера.
    fn plan(edits: &Edits, id: u64, cells: &Cells) -> Option<(HashMap<Rc<str>, u32>, Self)> {
        let own = edits.message(id, &[ids::DATA_LIST])?;
        let parts: Vec<u64> = own.references(SEGMENTS).collect();
        let mut next = own.fixed(2).unwrap_or(1).max(1);
        let lists = parts
            .iter()
            .filter_map(|id| edits.message(*id, &[ids::DATA_SEGMENT]));
        for own in std::iter::once(own).chain(lists) {
            let keys = own.messages(ENTRIES).filter_map(|own| own.fixed(1));
            next = next.max(keys.max().unwrap_or(0).checked_add(1)?);
        }
        let mut keys: HashMap<Rc<str>, u32> = HashMap::new();
        let mut fresh: Vec<(u32, u64, Rc<str>)> = Vec::new();
        for (value, _) in cells.values() {
            let Value::Text(own) = value else {
                continue;
            };
            if let Some(key) = keys.get(own) {
                let known = fresh.iter_mut().find(|own| own.0 == *key);
                known?.1 += 1;
                continue;
            }
            keys.insert(Rc::clone(own), next);
            fresh.push((next, 1, Rc::clone(own)));
            next = next.checked_add(1)?;
        }
        let target = parts.last().copied().unwrap_or(id);
        let own = Self {
            id,
            target,
            fresh,
            next,
        };
        Some((keys, own))
    }

    /// Списки с новыми текстами и без тех, что больше не показаны.
    fn finish(self, edits: &Edits, freed: &[u32]) -> Option<Vec<(u64, Vec<u8>)>> {
        let mut left: HashMap<u32, u64> = HashMap::new();
        for key in freed {
            *left.entry(*key).or_default() += 1;
        }
        let main = edits.message(self.id, &[ids::DATA_LIST])?;
        let mut parts = vec![self.id];
        parts.extend(main.references(SEGMENTS));
        let mut output = Vec::new();
        for id in parts {
            let is_main = id == self.id;
            let kind = if is_main {
                ids::DATA_LIST
            } else {
                ids::DATA_SEGMENT
            };
            let own = edits.message(id, &[kind])?;
            let mut fresh = Draft::default();
            let mut is_changed = false;
            for (field, raw, inner) in own.fields()? {
                let entry = inner.filter(|_| field == ENTRIES);
                let key = entry.and_then(|own| own.fixed(1));
                let gone = key.and_then(|key| left.get(&key));
                match (entry.zip(gone), field) {
                    (Some((entry, gone)), _) => {
                        is_changed = true;
                        let count = entry.number(2).unwrap_or(1).saturating_sub(*gone);
                        if count > 0 {
                            fresh.bytes(field, &entry.with_numbers(&[(2, count)])?);
                        }
                    }
                    // Следующий свободный номер и границы номеров части.
                    (None, 2) => {}
                    (None, _) => fresh.raw(raw),
                }
            }
            if id == self.target {
                for (key, count, text) in &self.fresh {
                    let mut entry = Draft::default();
                    entry.number(1, u64::from(*key));
                    entry.number(2, *count);
                    entry.bytes(3, text.as_bytes());
                    fresh.bytes(ENTRIES, &entry.finish());
                    is_changed = true;
                }
            }
            if is_main {
                fresh.number(2, u64::from(self.next));
                is_changed |= !self.fresh.is_empty();
            } else {
                let range = own.message(2)?;
                let (start, length) = (range.number(1)?, range.number(2)?);
                let end = match id == self.target {
                    true => (start + length).max(u64::from(self.next)),
                    false => start + length,
                };
                fresh.bytes(2, &range.with_numbers(&[(2, end - start)])?);
            }
            if is_changed {
                output.push((id, fresh.finish()));
            }
        }
        Some(output)
    }
}
