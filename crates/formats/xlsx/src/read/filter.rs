//! Распознаём отбор лишь при полном совпадении условия, имени диапазона
//! и скрытых строк. В остальных случаях оставляем его исходному приложению.

use ro_calc::{Cell, Range, column_name};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_sheets::{ColumnFilter, DateGroup, RowFilter, Workbook};

use super::{flag, number};
use crate::text;

pub(crate) const NAME: &str = "_xlnm._FilterDatabase";

pub(crate) fn reference(sheet: &str, range: Range) -> String {
    let name = ro_calc::syntax::quote_sheet(sheet);
    let absolute = |cell: Cell| format!("${}${}", column_name(cell.column), cell.row + 1);
    format!("{name}!{}:{}", absolute(range.start), absolute(range.end))
}

pub(crate) fn names(tree: &XmlTree, index: usize) -> impl Iterator<Item = NodeId> + '_ {
    tree.child(tree.root(), ns::SHEET, "definedNames")
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "definedName"))
        .filter(move |node| {
            tree.attribute(*node, "name").as_deref() == Some(NAME)
                && number::<usize>(tree, *node, "localSheetId") == Some(index)
        })
}

pub(super) fn load(book: &XmlTree, tree: &XmlTree, index: usize, workbook: &mut Workbook) {
    let layout = &workbook.layouts[index];
    let sheet = layout.id;
    let Some(data) = workbook.book.sheet(sheet) else {
        return;
    };
    let mut names = names(book, index);
    let name = names.next();
    let mut filters = tree.children_named(tree.root(), ns::SHEET, "autoFilter");
    let filter = filters.next();
    let mode = tree
        .child(tree.root(), ns::SHEET, "sheetPr")
        .and_then(|node| flag(tree, node, "filterMode"))
        == Some(true);
    if filter.is_none() && name.is_none() && !mode {
        return;
    }
    let valid = || {
        let name = name?;
        if !mode
            || filters.count() != 0
            || names.count() != 0
            || flag(book, name, "hidden") != Some(true)
            || book.attributes(name).len() != 3
            || book.elements(name).next().is_some()
        {
            return None;
        }
        let (filter, groups) = read(tree, filter?)?;
        let (rows, inputs) = workbook.filter_rows(sheet, &filter).ok()?;
        let actual = book.text(name);
        let expected = reference(&data.name, filter.range);
        // Некоторые приложения заключают в кавычки и простые имена листов.
        let quoted = expected
            .strip_prefix(&data.name)
            .is_some_and(|tail| actual == format!("'{}'{}", data.name.replace('\'', "''"), tail));
        if (actual != expected && !quoted) || rows != data.filtered_rows {
            return None;
        }
        for column in groups {
            let own = filter.columns.get(&column)?;
            crate::filter_dates::days(workbook, sheet, filter.range, column, own)?;
        }
        Some((filter, inputs))
    };
    let (filter, inputs) = valid().unzip();
    let layout = &mut workbook.layouts[index];
    layout.filter_locked = filter.is_none();
    layout.filter = filter;
    layout.filter_inputs = inputs.unwrap_or_default();
}

fn read(tree: &XmlTree, node: NodeId) -> Option<(RowFilter, Vec<u32>)> {
    let mut groups = Vec::new();
    // Excel добавляет идентификатор фильтра при пересохранении книги.
    // Это не условие отбора. Все остальные расширения остаются защищены.
    let revision = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";
    let uid = tree.attribute_ns(node, revision, "uid");
    if tree.attributes(node).len() != 1 + usize::from(uid.is_some()) {
        return None;
    }
    let range = Range::parse(&tree.attribute(node, "ref")?)?;
    let mut columns = std::collections::BTreeMap::new();
    let mut count = 0;
    for column in tree.elements(node) {
        // openpyxl явно записывает стандартное состояние кнопки. Другие
        // параметры сохраняем без правок вместе с исходным фильтром.
        let hidden = tree.attribute(column, "hiddenButton");
        let shown = tree.attribute(column, "showButton");
        if !tree.is(column, ns::SHEET, "filterColumn")
            || hidden
                .as_deref()
                .is_some_and(|v| !matches!(v, "0" | "false"))
            || shown.as_deref().is_some_and(|v| !matches!(v, "1" | "true"))
            || tree.attributes(column).len()
                != 1 + usize::from(hidden.is_some()) + usize::from(shown.is_some())
            || columns.len() >= RowFilter::MAX_COLUMNS
        {
            return None;
        }
        let id = range
            .start
            .column
            .checked_add(number(tree, column, "colId")?)?;
        let mut parts = tree.elements(column);
        let part = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        let own = if tree.is(part, ns::SHEET, "filters") && !is_blank(tree, part) {
            let (own, has_days) = values(tree, part, &mut count)?;
            if has_days {
                groups.push(id);
            }
            own
        } else {
            super::filter_rule::read(tree, part)?
        };
        if columns.insert(id, own).is_some() {
            return None;
        }
    }
    Some((RowFilter { range, columns }, groups))
}

/// Отбор одних пустых ячеек. Вместе со значениями он не поддерживается.
fn is_blank(tree: &XmlTree, list: NodeId) -> bool {
    flag(tree, list, "blank") == Some(true) && tree.elements(list).next().is_none()
}

/// Перечень значений и признак того, что это отдельные дни.
fn values(tree: &XmlTree, list: NodeId, count: &mut usize) -> Option<(ColumnFilter, bool)> {
    if !tree.attributes(list).is_empty() {
        return None;
    }
    let mut values = std::collections::BTreeSet::new();
    let (mut dates, mut group) = (false, None);
    for value in tree.elements(list) {
        *count += 1;
        if *count > RowFilter::MAX_VALUES || tree.elements(value).next().is_some() {
            return None;
        }
        let is_date = tree.is(value, ns::SHEET, "dateGroupItem");
        if !values.is_empty() && dates != is_date {
            return None;
        }
        let text = if is_date {
            let (period, text) = crate::filter_dates::read_group(tree, value)?;
            group = match values.is_empty() || period == group {
                true => period,
                false => Some(DateGroup::Mixed),
            };
            text
        } else if tree.is(value, ns::SHEET, "filter") && tree.attributes(value).len() == 1 {
            text::decode(&tree.attribute(value, "val")?).into_owned()
        } else {
            return None;
        };
        dates = is_date;
        if text.len() > 1024 || !values.insert(text) {
            return None;
        }
    }
    let has_days = dates && group.is_none();
    let list = values;
    Some((ColumnFilter::Values { list, group }, has_days))
}
