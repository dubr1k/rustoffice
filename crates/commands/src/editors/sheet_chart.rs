//! Диаграммы XLSX для CLI и MCP. Адрес — `Итоги/chart1`.

use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{ChartAnchor, ChartEdit, ChartId, ChartObject, Workbook};

use super::message;
use super::sheets::resolve;
use crate::chart::{ChartData, ChartFields, grouping_name, kind_name, legend_name};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item};

fn split(at: &str) -> Option<(&str, ChartId)> {
    // В имени листа Excel косой черты не бывает.
    let (sheet, id) = at.trim().rsplit_once('/')?;
    Some((sheet, ChartId(id.strip_prefix("chart")?.parse().ok()?)))
}

pub(super) fn is_address(at: &str) -> bool {
    split(at).is_some()
}

fn address(book: &Workbook, sheet: SheetId, id: ChartId) -> String {
    let name = book.book.sheet(sheet).map_or("", |own| own.name.as_str());
    format!("{}/chart{}", ro_calc::syntax::quote_sheet(name), id.0)
}

fn find<'a>(book: &'a Workbook, at: &str) -> Result<(SheetId, &'a ChartObject), CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let (home, id) = split(at).ok_or_else(unknown)?;
    let (sheet, own) = book.chart_place(id).ok_or_else(unknown)?;
    let is_here = resolve(book, home)?.0 == sheet;
    is_here.then_some((sheet, own)).ok_or_else(unknown)
}

fn corner(own: &ChartObject) -> Cell {
    match &own.anchor {
        ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. } => from.cell,
    }
}

fn source(book: &Workbook, own: &ChartObject) -> Option<String> {
    let (sheet, range, _) = book.chart_range(own)?;
    let start = book.address(CellKey::new(sheet, range.start));
    Some(match range.is_single() {
        true => start,
        false => format!("{start}:{}", range.end),
    })
}

fn item(book: &Workbook, sheet: SheetId, own: &ChartObject) -> Item {
    let chart = &own.chart;
    let text = chart.title.clone().unwrap_or_default();
    let formulas = chart.series.iter();
    let formulas = formulas.filter_map(|series| series.values.formula.clone());
    let names: Vec<String> = chart.series.iter().map(|series| series.title()).collect();
    let item = Item::new(address(book, sheet, own.id), "chart", text)
        .with("name", own.name.clone())
        .with("kind", kind_name(chart))
        .maybe("grouping", grouping_name(chart))
        .maybe("data", source(book, own))
        .maybe(
            "pivot",
            book.chart_pivot(own.id).map(|pivot| pivot.name.clone()),
        )
        .with("series", names)
        .with("values", formulas.collect::<Vec<_>>())
        .with("legend", legend_name(chart))
        .with("cell", book.address(CellKey::new(sheet, corner(own))));
    match &own.anchor {
        ChartAnchor::Cells { to, .. } => {
            item.with("to", book.address(CellKey::new(sheet, to.cell)))
        }
        ChartAnchor::Sized { width, height, .. } => {
            item.with("width", *width).with("height", *height)
        }
    }
}

pub(super) fn describe(book: &Workbook, at: &str) -> Result<Item, CommandError> {
    let (sheet, own) = find(book, at)?;
    Ok(item(book, sheet, own))
}

/// Диаграммы книги для её оглавления.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let layouts = book.layouts.iter();
    let all = layouts.flat_map(|layout| {
        let charts = layout.charts.iter();
        charts.map(|own| item(book, layout.id, own))
    });
    all.collect()
}

fn data(book: &Workbook, fields: &ChartFields) -> Result<Option<(SheetId, Range)>, CommandError> {
    if fields.rect.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "место на листе задают to, width и height",
            "to, width and height set the place on a sheet",
        )));
    }
    match &fields.data {
        None => Ok(None),
        Some(ChartData::Range(at)) => resolve(book, at).map(Some),
        Some(ChartData::Cells(_)) => Err(CommandError::invalid(&Phrase::new(
            "в книге data — адрес диапазона, например Итоги!A1:C5",
            "in a workbook data is a range address such as Totals!A1:C5",
        ))),
    }
}

/// Ячейка того же листа: `B5` или полный адрес.
fn target(book: &Workbook, sheet: SheetId, to: &str) -> Result<Cell, CommandError> {
    let found = book.parse_range(to, sheet);
    let found = found.filter(|(home, range)| *home == sheet && range.is_single());
    let found = found.map(|(_, range)| range.start);
    found.ok_or_else(|| CommandError::unknown_address(to))
}

/// Диаграмма, её новое место и исходные ячейки внутри разрешённой области.
pub(super) fn covers(book: &Workbook, scope: &str, edit: &Edit) -> bool {
    let Ok((home, area)) = resolve(book, scope) else {
        return false;
    };
    let is_inside = |(sheet, range): (SheetId, Range)| {
        sheet == home && area.contains(range.start) && area.contains(range.end)
    };
    let is_known = |at: &str| {
        let Ok((sheet, own)) = find(book, at) else {
            return false;
        };
        let near = corner(own);
        let far = match &own.anchor {
            ChartAnchor::Cells { to, .. } => to.cell,
            ChartAnchor::Sized { .. } => near,
        };
        is_inside((sheet, Range::new(near, far)))
    };
    // Данные чужих ячеек диаграмма раскрыла бы за пределами области.
    let is_data = |fields: &ChartFields| match data(book, fields) {
        Ok(found) => found.is_none_or(is_inside),
        Err(_) => false,
    };
    match edit {
        Edit::Delete { at } => is_known(at),
        Edit::InsertChart(fields) => {
            is_data(fields) && resolve(book, &fields.at).is_ok_and(is_inside)
        }
        Edit::SetChart(fields) => {
            let is_target = fields.to.as_deref().is_none_or(|to| {
                let to = target(book, home, to);
                to.is_ok_and(|to| area.contains(to))
            });
            is_known(&fields.at) && is_data(fields) && is_target
        }
        _ => false,
    }
}

fn summary(book: &Workbook, own: &ChartObject) -> String {
    let mut parts = vec![kind_name(&own.chart).to_owned(), corner(own).to_string()];
    if let ChartAnchor::Sized { width, height, .. } = &own.anchor {
        parts.push(format!("{width} × {height}"));
    }
    parts.extend(source(book, own));
    parts.extend(own.chart.title.clone());
    parts.join(", ")
}

pub(super) fn insert(
    scratch: &mut Scratch<Workbook>,
    fields: &ChartFields,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, &fields.at)?;
    let source = data(book, fields)?.ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "укажите data: диапазон с числами",
            "set data: a range with numbers",
        ))
    })?;
    let place = match &fields.to {
        Some(to) => target(book, sheet, to)?,
        None => range.start,
    };
    let at = Some(CellKey::new(sheet, place));
    let done = book.insert_chart(source, fields.by()?, &fields.change()?, at);
    scratch.commit(done.map_err(|error| message(&error))?)?;
    let id = scratch.model().charts_on(sheet).last().map(|own| own.id);
    if let (Some(id), Some((width, height))) = (id, fields.size()?) {
        let edit = ChartEdit::Size(width, height);
        let done = scratch.model().edit_chart(id, &edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let book = scratch.model();
    let change = book.charts_on(sheet).last().map(|own| Change {
        at: address(book, sheet, own.id),
        after: summary(book, own),
        ..Change::default()
    });
    Ok(change.into_iter().collect())
}

/// Меняет данные, вид и место или удаляет.
pub(super) fn change(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let at = match edit {
        Edit::Delete { at } => at,
        Edit::SetChart(fields) => &fields.at,
        _ => return Err(CommandError::unknown_address("")),
    };
    let book = scratch.model();
    let (sheet, own) = find(book, at)?;
    let (id, before) = (own.id, summary(book, own));
    let mut edits = Vec::new();
    match edit {
        Edit::SetChart(fields) => {
            let look = fields.change()?;
            let by = fields.by()?;
            let known = book.chart_range(own);
            let source = match data(book, fields)? {
                Some(source) => Some(source),
                // Одно направление рядов меняют у прежнего диапазона.
                None if by.is_some() => {
                    let known = known.map(|(sheet, range, _)| (sheet, range));
                    Some(known.ok_or_else(|| {
                        CommandError::invalid(&Phrase::new(
                            "ряды взяты из разных мест, укажите data",
                            "the series come from different places, set data",
                        ))
                    })?)
                }
                None => None,
            };
            // Вид раньше данных: от него зависит, где в диапазоне координаты.
            if look != Default::default() {
                edits.push(ChartEdit::Look(Box::new(look)));
            }
            edits.extend(source.map(|(sheet, range)| ChartEdit::Data { sheet, range, by }));
            if let Some((width, height)) = fields.size()? {
                edits.push(ChartEdit::Size(width, height));
            }
            if let Some(to) = &fields.to {
                edits.push(ChartEdit::Move(target(book, sheet, to)?));
            }
        }
        _ => edits.push(ChartEdit::Remove),
    }
    for edit in &edits {
        let done = scratch.model().edit_chart(id, edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let book = scratch.model();
    let after = match book.chart_place(id) {
        Some((_, own)) => summary(book, own),
        None => language.pick("удалено", "deleted").to_owned(),
    };
    Ok(vec![Change {
        at: at.clone(),
        before,
        after,
        ..Change::default()
    }])
}
