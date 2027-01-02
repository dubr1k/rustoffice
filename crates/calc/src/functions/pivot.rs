//! Итоги сводных таблиц: GETPIVOTDATA.

use super::Row;
use crate::address::{Area, Cell, CellKey};
use crate::book::{PivotData, PivotPlaceKey, PivotSpot};
use crate::coerce;
use crate::eval::Call;
use crate::value::{ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[("GETPIVOTDATA", "rr(ss)*", get)];

/// Группа из запроса: поле, если оно названо, и его значение.
type Wanted = (Option<String>, Value);

fn get(c: &mut Call<'_, '_>) -> Result<Value, ErrorKind> {
    // В прежней записи сначала идёт сводная, затем всё остальное одной строкой.
    if c.len() == 2
        && c.area(1).is_err()
        && let Ok(area) = c.area(0)
    {
        let text = c.text(1)?;
        let pivot = pivot_at(c, &area).ok_or(ErrorKind::Ref)?;
        let (name, function, wanted) = older(pivot, &text).ok_or(ErrorKind::Ref)?;
        let key = find(pivot, &name, function.as_deref(), &wanted);
        return read(c, key);
    }
    let name = c.text(0)?.trim().to_lowercase();
    let area = c.area(1)?;
    let mut wanted = Vec::new();
    for index in (2..c.len()).step_by(2) {
        if index + 1 >= c.len() {
            return Err(ErrorKind::Ref);
        }
        let field = c.text(index)?.trim().to_lowercase();
        let item = c.value(index + 1);
        if let Value::Error(kind) = item {
            return Err(kind);
        }
        wanted.push((Some(field), item));
    }
    let key = pivot_at(c, &area).and_then(|pivot| find(pivot, &name, None, &wanted));
    read(c, key)
}

fn read(c: &mut Call<'_, '_>, key: Option<CellKey>) -> Result<Value, ErrorKind> {
    match c.evaluator.read(key.ok_or(ErrorKind::Ref)?) {
        Value::Error(kind) => Err(kind),
        value => Ok(value),
    }
}

fn pivot_at<'b>(c: &Call<'_, 'b>, area: &Area) -> Option<&'b PivotData> {
    let book = c.evaluator.book;
    book.pivots().iter().find(|pivot| {
        let is_here = |range: &crate::address::Range| range.contains(area.range.start);
        pivot.sheet == area.sheet && pivot.areas.iter().any(is_here)
    })
}

/// Разбирает прежнюю запись: `Север 'Год'['2026';Max] '9232'`. Имя значения
/// стоит первым, если значений несколько. Возвращает его, функцию итога группы
/// и сами группы.
fn older(pivot: &PivotData, text: &str) -> Option<(String, Option<String>, Vec<Wanted>)> {
    let lower = text.trim().to_lowercase();
    let names = pivot.values.iter().flatten();
    let found = names
        .filter(|own| !own.is_empty())
        .filter(|own| {
            let rest = lower.strip_prefix(own.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        })
        .max_by_key(|own| own.len());
    let (name, mut rest) = match (found, pivot.values.as_slice()) {
        (Some(name), _) => (name.clone(), &lower[name.len()..]),
        (None, [only]) => (only.first()?.clone(), lower.as_str()),
        _ => return None,
    };
    let (mut function, mut wanted) = (None, Vec::new());
    let mut field: Option<String> = None;
    let keys = || {
        let spots = pivot.rows.iter().chain(&pivot.columns);
        spots.flat_map(|own| &own.keys).chain(&pivot.pages)
    };
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let (word, tail) = word(rest, &[' ', '['])?;
        rest = tail;
        if let Some(inside) = rest.strip_prefix('[') {
            let (item, tail) = self::word(inside, &[';', ']'])?;
            wanted.push((Some(word), Value::text(item)));
            let tail = match tail.strip_prefix(';') {
                Some(tail) => {
                    let (own, tail) = self::word(tail, &[']'])?;
                    function = Some(own);
                    tail
                }
                None => tail,
            };
            rest = tail.strip_prefix(']')?;
        } else if field.is_none() && keys().any(|key| key.names.contains(&word)) {
            // «Год 2026»: имя поля относится к следующему слову.
            field = Some(word);
        } else {
            wanted.push((field.take(), Value::text(word)));
        }
    }
    field.is_none().then_some((name, function, wanted))
}

/// Слово до одного из знаков. В апострофах знаки ничего не значат.
fn word<'t>(text: &'t str, ends: &[char]) -> Option<(String, &'t str)> {
    let Some(quoted) = text.strip_prefix('\'') else {
        let end = text.find(ends).unwrap_or(text.len());
        return Some((text[..end].trim().to_owned(), &text[end..]));
    };
    let mut output = String::new();
    let mut rest = quoted;
    loop {
        let (part, tail) = rest.split_once('\'')?;
        output.push_str(part);
        match tail.strip_prefix('\'') {
            Some(tail) => {
                output.push('\'');
                rest = tail;
            }
            None => return Some((output, tail)),
        }
    }
}

fn is_item(key: &PivotPlaceKey, (field, item): &Wanted) -> bool {
    if field.as_ref().is_some_and(|own| !key.names.contains(own)) {
        return false;
    }
    let text = |value: &Value| match value {
        Value::Text(text) => Some(text.trim().to_lowercase()),
        Value::Number(number) => Some(crate::value::general_text(*number).to_lowercase()),
        _ => None,
    };
    let own = key.caption.as_ref().map(|caption| caption.to_lowercase());
    match (&key.value, item) {
        (Value::Blank, Value::Text(text)) if own.is_none() => {
            text.is_empty() || matches!(text.to_lowercase().as_str(), "(blank)" | "(пусто)")
        }
        (value, item) => {
            coerce::compare(value, item).is_eq()
                || text(item).is_some_and(|item| own.as_deref() == Some(&item))
                || text(item).is_some() && text(value) == text(item)
        }
    }
}

/// Ячейка, группы которой в точности совпадают с запрошенными. `function` — своя
/// функция итога группы, без неё подходят только обычные итоги.
fn find(
    pivot: &PivotData,
    name: &str,
    function: Option<&str>,
    wanted: &[Wanted],
) -> Option<CellKey> {
    let by_name = |place: usize| {
        let names = |names: &Vec<String>| names.get(place).is_some_and(|own| own == name);
        pivot.values.iter().position(names)
    };
    let value = by_name(0).or_else(|| by_name(1))?;
    // Поле фильтра с тем же значением ничего не меняет.
    let rest: Vec<_> = wanted
        .iter()
        .filter(|pair| !pivot.pages.iter().any(|key| is_item(key, pair)))
        .collect();
    let fits = |own: &&PivotSpot| {
        let mut keys = own.keys.iter();
        own.value.is_none_or(|own| own == value)
            && keys.all(|key| rest.iter().any(|pair| is_item(key, pair)))
    };
    let columns: Vec<_> = pivot.columns.iter().filter(fits).collect();
    for row in pivot.rows.iter().filter(fits) {
        let found = columns.iter().find(|own| {
            let totals = [&own.total, &row.total];
            let is_total = match function {
                None => totals.iter().all(|own| own.is_empty()),
                Some(function) => totals
                    .iter()
                    .any(|own| own.iter().any(|name| name == function)),
            };
            is_total && own.keys.len() + row.keys.len() == rest.len()
        });
        if let Some(column) = found {
            return Some(CellKey::new(
                pivot.sheet,
                Cell::new(row.place, column.place),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::{Range, SheetId};

    #[test]
    fn total_is_found_by_the_exact_groups() {
        let key = |field: &str, value: Value| PivotPlaceKey {
            names: vec![field.into()],
            value,
            caption: None,
        };
        let north = || key("город", Value::text("Север"));
        let spot = |place: u32, value: Option<usize>, keys: Vec<PivotPlaceKey>| PivotSpot {
            place,
            value,
            total: Vec::new(),
            keys,
        };
        let best = PivotSpot {
            total: vec!["max".into()],
            ..spot(3, None, vec![north()])
        };
        let year = || key("год (дата)", Value::Number(2026.0));
        let pivot = PivotData {
            sheet: SheetId(0),
            areas: vec![Range::new(Cell::new(2, 0), Cell::new(5, 2))],
            values: vec![vec!["сумма по полю итог".into(), "итог".into()]],
            rows: vec![
                best,
                spot(4, None, vec![north()]),
                spot(5, None, Vec::new()),
            ],
            columns: vec![spot(1, Some(0), vec![year()]), spot(2, Some(0), Vec::new())],
            pages: Vec::new(),
        };
        let at = |pairs: &[(&str, Value)]| {
            let pairs = pairs
                .iter()
                .map(|(name, value)| (Some(name.to_string()), value.clone()));
            find(&pivot, "итог", None, &pairs.collect::<Vec<_>>()).map(|key| key.cell)
        };
        let year = ("год (дата)", Value::text("2026"));
        let city = ("город", Value::text("север"));
        assert_eq!(at(&[]), Some(Cell::new(5, 2)));
        assert_eq!(at(std::slice::from_ref(&city)), Some(Cell::new(4, 2)));
        assert_eq!(at(&[year, city]), Some(Cell::new(4, 1)));
        assert_eq!(at(&[("город", Value::text("Юг"))]), None);

        // Прежняя запись: значение можно не называть, поле тоже.
        let old = |text: &str| {
            let (name, function, wanted) = older(&pivot, text)?;
            find(&pivot, &name, function.as_deref(), &wanted).map(|key| key.cell)
        };
        for (text, cell) in [
            ("Север", Some((4, 2))),
            ("Сумма по полю Итог", Some((5, 2))),
            ("Итог Север '2026'", Some((4, 1))),
            ("'Год (дата)'['2026'] Город Север", Some((4, 1))),
            ("Город[Север;Max]", Some((3, 2))),
            ("Город[Север;Data,Max]", None),
            ("Юг", None),
            ("Город", None),
            ("Город[Север", None),
        ] {
            let cell = cell.map(|(row, column)| Cell::new(row, column));
            assert_eq!(old(text), cell, "{text}");
        }
    }
}
