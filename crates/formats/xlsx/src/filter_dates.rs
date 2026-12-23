//! Дневную группу Excel используем только для однородного столбца дат.
//! Текст, похожий на дату, не должен менять тип при сохранении.

use crate::read::number;
use ro_calc::{Cell, CellKey, Range, SheetId, Value, datetime::Date};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_sheets::{ColumnFilter, DateGroup, Workbook};

pub(crate) fn read_group(tree: &XmlTree, node: NodeId) -> Option<(Option<DateGroup>, String)> {
    let year: u32 = number(tree, node, "year")?;
    let fields = tree.attributes(node).len();
    match (tree.attribute(node, "dateTimeGrouping")?.as_ref(), fields) {
        ("year", 2) => Some((Some(DateGroup::Year), format!("{year:04}"))),
        ("month", 3) => {
            let month: u32 = number(tree, node, "month")?;
            Some((Some(DateGroup::Month), format!("{year:04}-{month:02}")))
        }
        ("day", 4) => {
            let month: u32 = number(tree, node, "month")?;
            let day: u32 = number(tree, node, "day")?;
            Some((None, format!("{year:04}-{month:02}-{day:02}")))
        }
        _ => None,
    }
}

pub(crate) fn write_period(xml: &mut String, p: &str, group: DateGroup, value: &str) {
    if let Some((year, month, day)) = group.parse(value) {
        let kind = if day.is_some() {
            "day"
        } else if month.is_some() {
            "month"
        } else {
            "year"
        };
        let month = month
            .map(|m| format!(r#" month="{m}""#))
            .unwrap_or_default();
        let day = day.map(|d| format!(r#" day="{d}""#)).unwrap_or_default();
        xml.push_str(&format!(
            r#"<{p}dateGroupItem year="{year}"{month}{day} dateTimeGrouping="{kind}"/>"#
        ));
    }
}

/// Вызывается после проверки диапазона и ограничений на число ячеек.
/// Для каждой группы нужен реальный день в данных книги.
pub(crate) fn days(
    book: &Workbook,
    sheet: SheetId,
    range: Range,
    column: u32,
    own: &ColumnFilter,
) -> Option<Vec<Date>> {
    let ColumnFilter::Values { list: values, .. } = own else {
        return None;
    };
    if !values.iter().all(|value| {
        value.len() == 10 && value.as_bytes()[4] == b'-' && value.as_bytes()[7] == b'-'
    }) {
        return None;
    }
    let mut days = std::collections::BTreeSet::new();
    for row in range.start.row + 1..=range.end.row {
        let key = CellKey::new(sheet, Cell::new(row, column));
        if matches!(book.book.value(key), Value::Blank) {
            continue;
        }
        let date = book.filter_day(key)?;
        if values.contains(&book.filter_value(key).ok()?) {
            days.insert(date);
        }
    }
    (values.len() == days.len()).then(|| days.into_iter().collect())
}
