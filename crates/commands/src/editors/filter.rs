//! Фильтр строк XLSX с явным диапазоном для CLI и MCP.

use ro_calc::{CellKey, SheetId, parse_column};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{ColumnFilter, DateGroup, EditError, FilterKind, Join, RowFilter, Workbook};

use super::sheets::resolve;
use crate::scratch::Scratch;
use crate::{Change, CommandError, ErrorCode, FilterBy};

pub(super) fn filter(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    criterion: Option<&[FilterBy]>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    if range.rows() < 2 {
        return Err(CommandError::invalid(&Phrase::new(
            "нужен диапазон с заголовком и хотя бы одной строкой данных",
            "include a header and at least one data row",
        )));
    }
    let edit = match criterion {
        Some(criteria) => {
            let filter = parse(book, criteria, range, language)?;
            book.set_filter(sheet, filter)
        }
        None => book.clear_filter(sheet, range),
    }
    .map_err(|error| match error {
        EditError::Locked(_) => CommandError::new(ErrorCode::Unsupported, &error),
        _ => CommandError::invalid(&error),
    })?;
    if edit.operations.is_empty() {
        return Ok(Vec::new());
    }
    let start = book.address(CellKey::new(sheet, range.start));
    let before = summary(book, sheet, language);
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: format!("{start}:{}", range.end),
        before,
        after: summary(scratch.model(), sheet, language),
        ..Change::default()
    }])
}

fn summary(book: &Workbook, sheet: SheetId, language: Language) -> String {
    let Some(criteria) = book.filter_text(sheet, language) else {
        return language.pick("без фильтра", "no filter").to_owned();
    };
    let count = book
        .book
        .sheet(sheet)
        .map_or(0, |sheet| sheet.filtered_rows.len());
    tr!(
        language,
        "{criteria}, скрыто строк {count}",
        "{criteria}, {count} rows hidden"
    )
}

const VALUES: Phrase = Phrase::new(
    "укажите разные столбцы диапазона и непустые значения без повторов (до 64 столбцов и 1024 значений)",
    "use distinct columns within the range and unique nonempty values (up to 64 columns and 1024 values)",
);
const PERIOD: Phrase = Phrase::new(
    "для group=month задайте месяц ГГГГ-ММ, для quarter — ГГГГ-Q1, для year — год ГГГГ, для mixed сочетайте ГГГГ, ГГГГ-Q1, ГГГГ-ММ или ГГГГ-ММ-ДД",
    "use YYYY-MM with group=month, YYYY-Q1 with quarter or YYYY with year, combine YYYY, YYYY-Q1, YYYY-MM or YYYY-MM-DD with mixed",
);
const ONE: Phrase = Phrase::new(
    "для столбца нужны либо values, либо when. Поля value, value2, and и or относятся к when, group — к values",
    "a column needs either values or when. The fields value, value2, and and or go with when, group goes with values",
);
const SECOND: Phrase = Phrase::new(
    "соединить через and или or можно одно сравнение с другим: equal, not_equal, greater, greater_or_equal, less, less_or_equal, contains, not_contains, begins, ends, not_blank",
    "and or or joins one comparison with another: equal, not_equal, greater, greater_or_equal, less, less_or_equal, contains, not_contains, begins, ends, not_blank",
);

fn parse(
    book: &Workbook,
    criteria: &[FilterBy],
    range: ro_calc::Range,
    language: Language,
) -> Result<RowFilter, CommandError> {
    let invalid = || CommandError::invalid(&VALUES);
    if criteria.is_empty()
        || criteria.len() > RowFilter::MAX_COLUMNS
        || criteria.iter().map(|c| c.values.len()).sum::<usize>() > RowFilter::MAX_VALUES
    {
        return Err(invalid());
    }
    let mut columns = std::collections::BTreeMap::new();
    for criterion in criteria {
        let column = parse_column(&criterion.column)
            .filter(|c| (range.start.column..=range.end.column).contains(c))
            .ok_or_else(invalid)?;
        let own = match &criterion.when {
            Some(when) => condition(book, criterion, when, language)?,
            None => values(criterion)?,
        };
        if columns.insert(column, own).is_some() {
            return Err(invalid());
        }
    }
    Ok(RowFilter { range, columns })
}

fn values(criterion: &FilterBy) -> Result<ColumnFilter, CommandError> {
    let has_test = criterion.value.is_some()
        || criterion.value2.is_some()
        || criterion.and.is_some()
        || criterion.or.is_some();
    if has_test {
        return Err(CommandError::invalid(&ONE));
    }
    let period = || CommandError::invalid(&PERIOD);
    let mut list = criterion.values.clone();
    let group = match criterion.group.as_deref() {
        None => None,
        Some("month") => Some(DateGroup::Month),
        Some("year") => Some(DateGroup::Year),
        Some(name @ ("quarter" | "mixed")) => {
            let mut periods = Vec::new();
            for value in &list {
                match ro_sheets::quarter_months(value) {
                    Some(months) => periods.extend(months),
                    None if name == "mixed" => periods.push(value.clone()),
                    None => return Err(period()),
                }
            }
            list = periods;
            // В файле квартал записан тремя месяцами.
            Some(match name {
                "quarter" => DateGroup::Month,
                _ => DateGroup::Mixed,
            })
        }
        Some(_) => return Err(period()),
    };
    if group.is_some_and(|group| !group.accepts(&list)) {
        return Err(period());
    }
    let mut seen = std::collections::BTreeSet::new();
    let is_valid = |value: &String| {
        !value.is_empty() && value.len() <= 1024 && !value.chars().any(char::is_control)
    };
    if list.is_empty()
        || !list.iter().all(is_valid)
        || !list.iter().all(|value| seen.insert(value.to_lowercase()))
    {
        return Err(CommandError::invalid(&VALUES));
    }
    let list = list.into_iter().collect();
    Ok(ColumnFilter::Values { list, group })
}

fn condition(
    book: &Workbook,
    criterion: &FilterBy,
    when: &str,
    language: Language,
) -> Result<ColumnFilter, CommandError> {
    if criterion.group.is_some() || !criterion.values.is_empty() {
        return Err(CommandError::invalid(&ONE));
    }
    let today = book.book.environment.now;
    let build = |when: &str, value: Option<&String>, second: Option<&String>| {
        let kind = FilterKind::ALL.into_iter().find(|kind| kind.name() == when);
        let kind = kind.ok_or_else(|| {
            let names = FilterKind::ALL.map(FilterKind::name).join(", ");
            CommandError::with(ErrorCode::InvalidRequest, |language| {
                tr!(
                    language,
                    "неизвестное условие «{when}», доступны {names}",
                    "unknown condition \"{when}\", use one of {names}"
                )
            })
        })?;
        let given = usize::from(value.is_some()) + usize::from(second.is_some());
        if given != kind.inputs() || (second.is_some() && value.is_none()) {
            return Err(CommandError::invalid(&Phrase::new(
                "для between нужны value и value2, для above_average, below_average, blank и not_blank значений нет, для остальных условий — одно value",
                "between needs value and value2, above_average, below_average, blank and not_blank take no value, other conditions take one value",
            )));
        }
        let text =
            |value: Option<&String>| value.map(String::as_str).unwrap_or_default().to_owned();
        kind.build(&text(value), &text(second), language, today)
            .map_err(|error| CommandError::invalid(&error))
    };
    let first = build(when, criterion.value.as_ref(), criterion.value2.as_ref())?;
    let (join, second) = match (&criterion.and, &criterion.or) {
        (None, None) => return Ok(first),
        (Some(second), None) => (Join::And, second),
        (None, Some(second)) => (Join::Or, second),
        (Some(_), Some(_)) => return Err(CommandError::invalid(&SECOND)),
    };
    let second = build(&second.when, second.value.as_ref(), None)?;
    let joined = first.joined(join, second);
    joined.ok_or_else(|| CommandError::invalid(&SECOND))
}

pub(super) fn details(
    book: &Workbook,
    sheet: &ro_calc::SheetData,
    name: &str,
    language: Language,
) -> Option<serde_json::Value> {
    use serde_json::json;
    let filter = book.layout(sheet.id)?.filter.as_ref()?;
    let criteria = filter
        .columns
        .iter()
        .map(|(column, own)| {
            let mut item = json!({"column": ro_calc::column_name(*column)});
            if let ColumnFilter::Values { list, group } = own {
                item["values"] = json!(list);
                if let Some(group) = group {
                    item["group"] = json!(group.name());
                }
                return item;
            }
            let show = |text: &str| book.filter_operand_text(sheet.id, *column, text, language);
            let rules = own.rules().unwrap_or_default().into_iter();
            let mut rules = rules.map(|(kind, value)| match kind.inputs() {
                0 => json!({"when": kind.name()}),
                _ => json!({"when": kind.name(), "value": show(&value)}),
            });
            if let Some(first) = rules.next() {
                item["when"] = first["when"].clone();
                if let Some(value) = first.get("value") {
                    item["value"] = value.clone();
                }
            }
            if let ColumnFilter::Tests {
                second: Some((join, _)),
                ..
            } = own
                && let Some(second) = rules.next()
            {
                let join = match join {
                    Join::And => "and",
                    Join::Or => "or",
                };
                item[join] = second;
            }
            item
        })
        .collect::<Vec<_>>();
    let mut details = json!({
        "at": format!("{name}!{}", filter.range),
        "hidden_rows": sheet.filtered_rows.len(),
        "criteria": criteria
    });
    if filter.columns.len() == 1
        && let Some((column, ColumnFilter::Values { list, group: None })) =
            filter.columns.first_key_value()
        && list.len() == 1
    {
        details["column"] = json!(ro_calc::column_name(*column));
        details["value"] = json!(list.first());
    }
    Some(details)
}
