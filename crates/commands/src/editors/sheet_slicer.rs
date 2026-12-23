//! Срезы для CLI и MCP. Адрес — `Отчёт/slicer1`.

use ro_calc::{CellKey, SheetId};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{ChartAnchor, PivotId, Slicer, SlicerEdit, SlicerId, Workbook};

use super::sheets::resolve;
use super::{message, sheet_pivot};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, ErrorCode, Item, SlicerFields, SlicerSettings};

fn split(at: &str) -> Option<(&str, SlicerId)> {
    // В имени листа Excel косой черты не бывает.
    let (sheet, id) = at.trim().rsplit_once('/')?;
    Some((sheet, SlicerId(id.strip_prefix("slicer")?.parse().ok()?)))
}

pub(super) fn is_address(at: &str) -> bool {
    split(at).is_some()
}

fn address(book: &Workbook, sheet: SheetId, id: SlicerId) -> String {
    let name = book.book.sheet(sheet).map_or("", |own| own.name.as_str());
    format!("{}/slicer{}", ro_calc::syntax::quote_sheet(name), id.0)
}

fn find<'a>(book: &'a Workbook, at: &str) -> Result<(SheetId, &'a Slicer), CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let (home, id) = split(at).ok_or_else(unknown)?;
    let (sheet, own) = book.slicer(id).ok_or_else(unknown)?;
    let is_here = resolve(book, home)?.0 == sheet;
    is_here.then_some((sheet, own)).ok_or_else(unknown)
}

fn pivots(book: &Workbook, own: &Slicer) -> Vec<String> {
    let known = own.pivots.iter().filter_map(|id| book.pivot(*id));
    known.map(|(_, pivot)| pivot.name.clone()).collect()
}

/// Выбранные значения, пока показаны не все.
fn selected(book: &Workbook, own: &Slicer) -> Option<Vec<String>> {
    /// Длиннее перечень агенту не нужен.
    const MAX: usize = 50;
    let items = book.slicer_items(own).into_iter();
    let shown = items.filter(|item| item.is_on).take(MAX);
    book.is_slicing(own)
        .then(|| shown.map(|item| item.label).collect())
}

fn item(book: &Workbook, sheet: SheetId, own: &Slicer) -> Item {
    let item = Item::new(address(book, sheet, own.id), "slicer", own.caption.clone())
        .with("field", own.field.clone())
        .with("pivots", pivots(book, own))
        .maybe("selected", selected(book, own))
        .with("columns", own.columns)
        .with("cell", book.address(CellKey::new(sheet, own.cell())));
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

/// Срезы книги для её оглавления.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let all = book.slicers();
    all.map(|(sheet, own)| item(book, sheet, own)).collect()
}

fn summary(book: &Workbook, own: &Slicer, language: Language) -> String {
    let values = match selected(book, own) {
        Some(list) => list.join(", "),
        None => language.pick("все значения", "all values").to_owned(),
    };
    let pivots = pivots(book, own).join(", ");
    format!("{}: {values} → {pivots}, {}", own.caption, own.cell())
}

/// Ячейка листа `sheet`: `B5` или полный адрес.
fn target(book: &Workbook, sheet: SheetId, to: &str) -> Result<CellKey, CommandError> {
    let found = book.parse_range(to, sheet);
    let found = found.filter(|(_, range)| range.is_single());
    let found = found.map(|(home, range)| CellKey::new(home, range.start));
    found.ok_or_else(|| CommandError::unknown_address(to))
}

fn style(name: &str) -> Result<Option<String>, CommandError> {
    let short = name.trim();
    let short = short.strip_prefix("SlicerStyle").unwrap_or(short);
    let is_known = ["Light", "Dark"].into_iter().any(|kind| {
        let number = short.strip_prefix(kind).and_then(|rest| rest.parse().ok());
        number.is_some_and(|number: u32| (1..=6).contains(&number))
    });
    match is_known {
        true => Ok(Some(format!("SlicerStyle{short}"))),
        false => Err(CommandError::invalid(&Phrase::new(
            "стиль среза: Light1–Light6 или Dark1–Dark6",
            "slicer style: Light1 to Light6 or Dark1 to Dark6",
        ))),
    }
}

fn insert(
    scratch: &mut Scratch<Workbook>,
    fields: &SlicerFields,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, pivot) = sheet_pivot::find(book, &fields.at)?;
    let field = pivot.field(&fields.field);
    let field = field.ok_or_else(|| sheet_pivot::unknown_field(&fields.field))?;
    let at = fields.to.as_deref();
    let at = at.map(|to| target(book, sheet, to)).transpose()?;
    let made = book.add_slicer(pivot.id, field, at);
    scratch.commit(made.map_err(|error| message(&error))?)?;
    let newest = scratch.model().slicers().max_by_key(|(_, own)| own.id);
    let Some(id) = newest.map(|(_, own)| own.id) else {
        return Ok(Vec::new());
    };
    let edits = [
        fields.name.clone().map(SlicerEdit::Caption),
        fields.columns.map(SlicerEdit::Columns),
    ];
    for edit in edits.into_iter().flatten() {
        let done = scratch.model().edit_slicer(id, &edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let book = scratch.model();
    let change = book.slicer(id).map(|(sheet, own)| Change {
        at: address(book, sheet, id),
        after: summary(book, own, language),
        ..Change::default()
    });
    Ok(change.into_iter().collect())
}

/// Значения среза по подписям кнопок.
fn picked(book: &Workbook, own: &Slicer, names: &[String]) -> Result<SlicerEdit, CommandError> {
    let items = book.slicer_items(own);
    let find = |name: &String| {
        let wanted = name.trim().to_lowercase();
        let known = items
            .iter()
            .find(|item| item.label.to_lowercase() == wanted);
        known.map(|item| item.value.clone()).ok_or_else(|| {
            CommandError::with(ErrorCode::NotFound, |language| {
                tr!(
                    language,
                    "в срезе нет значения «{name}», имена берутся с его кнопок",
                    "the slicer has no value \"{name}\", use the names from its buttons"
                )
            })
        })
    };
    let values: Result<Vec<_>, _> = names.iter().map(find).collect();
    values.map(SlicerEdit::Pick)
}

/// Подключает недостающие сводные, затем отключает лишние.
fn connections(
    book: &Workbook,
    own: &Slicer,
    names: &[String],
) -> Result<Vec<SlicerEdit>, CommandError> {
    let mut wanted: Vec<PivotId> = Vec::new();
    for name in names {
        wanted.push(sheet_pivot::find(book, name)?.1.id);
    }
    let added = wanted.iter().filter(|id| !own.pivots.contains(id));
    let gone = own.pivots.iter().filter(|id| !wanted.contains(id));
    let added = added.map(|id| SlicerEdit::Connect(*id, true));
    Ok(added
        .chain(gone.map(|id| SlicerEdit::Connect(*id, false)))
        .collect())
}

fn settings(
    book: &Workbook,
    (sheet, own): (SheetId, &Slicer),
    fields: &SlicerSettings,
) -> Result<Vec<SlicerEdit>, CommandError> {
    let mut edits = Vec::new();
    if let Some(names) = &fields.pivots {
        edits.extend(connections(book, own, names)?);
    }
    if let Some(names) = &fields.selected {
        edits.push(picked(book, own, names)?);
    }
    edits.extend(fields.name.clone().map(SlicerEdit::Caption));
    edits.extend(fields.columns.map(SlicerEdit::Columns));
    edits.extend(fields.header.map(SlicerEdit::Header));
    if let Some(name) = &fields.style {
        edits.push(SlicerEdit::Style(style(name)?));
    }
    match (fields.width, fields.height) {
        (Some(width), Some(height)) => edits.push(SlicerEdit::Size(width, height)),
        (None, None) => {}
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "укажите width и height вместе",
                "set width and height together",
            )));
        }
    }
    if let Some(to) = &fields.to {
        let to = target(book, sheet, to)?;
        if to.sheet != sheet {
            return Err(CommandError::invalid(&Phrase::new(
                "срез остаётся на своём листе",
                "a slicer stays on its sheet",
            )));
        }
        edits.push(SlicerEdit::Move(to.cell));
    }
    match edits.is_empty() {
        true => Err(CommandError::invalid(&Phrase::new(
            "укажите, что изменить в срезе",
            "say what to change in the slicer",
        ))),
        false => Ok(edits),
    }
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let at = match edit {
        Edit::CreateSlicer(fields) => return insert(scratch, fields, language),
        Edit::SetSlicer(fields) => &fields.at,
        Edit::Delete { at } => at,
        _ => return Err(CommandError::unknown_address("")),
    };
    let book = scratch.model();
    let (sheet, own) = find(book, at)?;
    let (id, before) = (own.id, summary(book, own, language));
    let edits = match edit {
        Edit::SetSlicer(fields) => settings(book, (sheet, own), fields)?,
        _ => vec![SlicerEdit::Remove],
    };
    for edit in &edits {
        let done = scratch.model().edit_slicer(id, edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let book = scratch.model();
    let after = match book.slicer(id) {
        Some((_, own)) => summary(book, own, language),
        None => language.pick("удалено", "deleted").to_owned(),
    };
    Ok(vec![Change {
        at: at.clone(),
        before,
        after,
        ..Change::default()
    }])
}
