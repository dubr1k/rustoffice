//! Ячейки XLSX. Адрес — `Итоги!A1:C3`, имя листа или имя диапазона.

use ro_calc::{CalculationState, CellKey, Range, SheetId, Value, ValueSource};
use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    HorizontalAlign, NumberFormat, Selection, SheetLine, SheetVisibility, VerticalAlign, Workbook,
};
use serde_json::{Map, json};

use super::{
    conditional, fill, filter, message, sheet_analysis, sheet_chart, sheet_comment, sheet_doubts,
    sheet_figure, sheet_lines, sheet_link, sheet_list, sheet_picture, sheet_pivot,
    sheet_protection, sheet_slicer, sheet_sources, sheet_table, sheet_what_if, sort, structure,
    unsuitable, validation,
};
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{
    CellAlign, Change, CommandError, Edit, ErrorCode, Formatting, Item, Overview, TextAlign,
};

/// Больше ячеек в перечне следствий агенту не нужно: остальное он прочитает.
const MAX_CONSEQUENCES: usize = 200;

pub(super) fn resolve(book: &Workbook, at: &str) -> Result<(SheetId, Range), CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let first = book.first_sheet().ok_or_else(unknown)?;
    if let Some(found) = book.parse_range(at, first) {
        return Ok(found);
    }
    let name = at
        .trim_end_matches('!')
        .trim_matches('\'')
        .replace("''", "'");
    if let Some(sheet) = book.book.sheet_by_name(&name) {
        return Ok((sheet.id, Range::new(Default::default(), sheet.extent())));
    }
    let defined = book.book.names().iter();
    defined
        .filter(|known| {
            known.name.eq_ignore_ascii_case(at) || known.name.to_lowercase() == at.to_lowercase()
        })
        .find_map(|known| book.parse_range(&known.source.replace('$', ""), first))
        .ok_or_else(unknown)
}

fn json_value(value: &Value) -> serde_json::Value {
    match value {
        Value::Number(number) => json!(number),
        Value::Bool(flag) => json!(flag),
        Value::Text(text) => json!(&**text),
        Value::Error(kind) => json!(kind.code()),
        _ => serde_json::Value::Null,
    }
}

/// Поля значения: имя и содержимое. Вложенная сущность названа своим текстом,
/// её поля читаются формулой `A1.Lead.Team`.
fn fields(book: &Workbook, key: CellKey) -> Option<serde_json::Value> {
    const LIMIT: usize = 50;
    let rich = book.book.rich(key)?;
    let known = rich.fields();
    let fields: serde_json::Map<_, _> = known
        .iter()
        .take(LIMIT)
        .map(|(name, value)| (name.to_string(), json_value(&value.clone().plain())))
        .collect();
    (!fields.is_empty()).then(|| {
        json!({
            "total": known.len(),
            "values": fields,
        })
    })
}

/// Описывает ячейки, пока их принимают. Условное форматирование считается
/// частями: читают обычно начало листа.
fn describe_all(
    book: &Workbook,
    keys: &[CellKey],
    language: Language,
    sink: &mut dyn FnMut(Item) -> bool,
) -> bool {
    const PART: usize = 256;
    for keys in keys.chunks(PART) {
        let marks = conditional::highlights(book, keys);
        for (key, mark) in keys.iter().zip(marks) {
            if let Some(item) = describe(book, *key, language)
                && !sink(item.maybe("highlight", mark))
            {
                return false;
            }
        }
    }
    true
}

fn describe(book: &Workbook, key: CellKey, language: Language) -> Option<Item> {
    let view = book.book.view(key);
    let comment = sheet_comment::value(book, key);
    if view.value.is_blank() && view.formula.is_none() && comment.is_none() {
        return None;
    }
    let shown = book.shown(key, language);
    let filtered = book
        .book
        .sheet(key.sheet)
        .is_some_and(|s| s.filtered_rows.contains(&key.cell.row));
    let state = match &view.state {
        CalculationState::Current => "current",
        CalculationState::Stale => "stale",
        CalculationState::Circular => "circular",
        CalculationState::Unsupported(_) => "unsupported",
    };
    let source = match view.source {
        ValueSource::Input => "input",
        ValueSource::Computed => "computed",
        ValueSource::Cached => "cached",
        ValueSource::None => "none",
    };
    let reason = match &view.state {
        CalculationState::Unsupported(name) => Some(name.clone()),
        _ => None,
    };
    let formula = view
        .formula
        .as_ref()
        .filter(|_| view.spilled_from.is_none());
    let layout = book.layout(key.sheet);
    let merged = layout.and_then(|layout| layout.merged_at(key.cell));
    Some(
        Item::new(book.address(key), "cell", shown.text)
            .maybe("merged", merged.map(|range| range.to_string()))
            .maybe("link", sheet_link::describe(book, key))
            .maybe("comment", comment)
            .maybe(
                "validation",
                book.validation_at(key).map(|own| own.describe(language)),
            )
            .with("value", json_value(&view.value))
            .maybe("fields", fields(book, key))
            .maybe(
                "reading",
                book.book.reading(key).map(|text| text.to_string()),
            )
            .maybe(
                "filter_value",
                matches!(view.value, Value::Number(_))
                    .then(|| book.filter_value(key).ok())
                    .flatten(),
            )
            .maybe("filtered", filtered.then_some(true))
            .with("value_type", view.value.type_name())
            .with("value_source", source)
            .with("calculation_state", state)
            .maybe(
                "formula",
                formula.and_then(|_| book.visible_formula(key, language)),
            )
            .maybe("formula_hidden", book.hides_formula(key).then_some(true))
            .maybe("unsupported", reason)
            .maybe(
                "spilled_from",
                view.spilled_from
                    .map(|cell| book.address(CellKey::new(key.sheet, cell))),
            ),
    )
}

/// Занятые ячейки листа и ячейки с примечаниями построчно.
pub(super) fn occupied(book: &Workbook, sheet: SheetId, range: Option<Range>) -> Vec<CellKey> {
    if let Some(range) = range.filter(Range::is_single) {
        let key = CellKey::new(sheet, range.start);
        let view = book.book.view(key);
        if !view.value.is_blank() || view.formula.is_some() || book.comment_at(key).is_some() {
            return vec![key];
        }
        return Vec::new();
    }
    let mut cells: Vec<_> = book
        .book
        .sheet(sheet)
        .into_iter()
        .flat_map(|sheet| sheet.values())
        .map(|(cell, _)| cell)
        .chain(book.comments(sheet).iter().map(|comment| comment.cell))
        .filter(|cell| range.is_none_or(|range| range.contains(*cell)))
        .collect();
    cells.sort_unstable_by_key(|cell| (cell.row, cell.column));
    cells.dedup();
    cells
        .into_iter()
        .map(|cell| CellKey::new(sheet, cell))
        .collect()
}

/// Формула и значение ячейки одной строкой, для перечня изменений.
fn summary(book: &Workbook, key: CellKey, language: Language) -> String {
    let shown = book.shown(key, language).text;
    match book.visible_formula(key, language) {
        Some(formula) => format!("{formula} → {shown}"),
        None => shown,
    }
}

impl Surface for Workbook {
    fn program(&self) -> Option<ro_macros::Program> {
        Some(ro_macros::Program::Excel)
    }

    fn project(&self) -> Option<&std::sync::Arc<ro_macros::Project>> {
        self.macros.as_ref()
    }

    fn set_project(
        &self,
        project: Option<std::sync::Arc<ro_macros::Project>>,
    ) -> Option<Self::Operation> {
        Some(ro_sheets::Operation::SetMacros(project))
    }

    fn visit(&self, language: Language, sink: &mut dyn FnMut(Item) -> bool) {
        for sheet in self.book.sheets() {
            if !describe_all(self, &occupied(self, sheet.id, None), language, sink) {
                return;
            }
        }
    }

    fn select(
        &self,
        at: &str,
        language: Language,
        sink: &mut dyn FnMut(Item) -> bool,
    ) -> Result<(), CommandError> {
        if sheet_comment::is_address(at) {
            sink(sheet_comment::describe(self, at)?);
            return Ok(());
        }
        if sheet_picture::is_address(at) {
            sink(sheet_picture::describe(self, at)?);
            return Ok(());
        }
        if sheet_slicer::is_address(at) {
            sink(sheet_slicer::describe(self, at)?);
            return Ok(());
        }
        if sheet_figure::is_address(at) {
            sink(sheet_figure::describe(self, at)?);
            return Ok(());
        }
        if sheet_chart::is_address(at) {
            sink(sheet_chart::describe(self, at)?);
            return Ok(());
        }
        let (sheet, range) = resolve(self, at)?;
        describe_all(self, &occupied(self, sheet, Some(range)), language, sink);
        Ok(())
    }

    fn selected(&self, selection: &ro_sheets::Selection) -> Vec<String> {
        let range = selection.range();
        let start = self.address(CellKey::new(selection.sheet, range.start));
        vec![match range.is_single() {
            true => start,
            false => format!("{start}:{}", range.end),
        }]
    }

    fn place(&self, at: &str) -> Option<ro_sheets::Selection> {
        let (sheet, range) = resolve(self, at).ok()?;
        Some(whole(sheet, range))
    }

    fn covers(&self, scope: &str, edit: &Edit) -> bool {
        let (at, size) = match edit {
            Edit::SetCells { at, values, .. } => {
                let columns = values.iter().map(Vec::len).max().unwrap_or(0);
                (at, Some((values.len(), columns)))
            }
            Edit::Fill { to, .. } => (to, None),
            Edit::Delete { at } if sheet_chart::is_address(at) => {
                return sheet_chart::covers(self, scope, edit);
            }
            Edit::InsertChart(_) | Edit::SetChart(_) => {
                return sheet_chart::covers(self, scope, edit);
            }
            Edit::Delete { at } if sheet_figure::is_address(at) => {
                return sheet_figure::covers(self, scope, edit);
            }
            Edit::InsertShape(_) | Edit::SetShape(_) | Edit::SetShapeEffects(_) => {
                return sheet_figure::covers(self, scope, edit);
            }
            Edit::Delete { at } if sheet_picture::is_address(at) => {
                return sheet_picture::covers(self, scope, at, None);
            }
            Edit::SetPicture { at, to, .. } => {
                return sheet_picture::covers(self, scope, at, to.as_deref());
            }
            Edit::CreateTable { .. } | Edit::SetTable(_) | Edit::RemoveTable { .. } => {
                return sheet_table::covers(self, scope, edit);
            }
            Edit::CreatePivot(_)
            | Edit::SetPivot(_)
            | Edit::RefreshPivots { .. }
            | Edit::RemovePivot { .. } => return sheet_pivot::covers(self, scope, edit),
            // Срез меняет сводные, которые могут стоять где угодно.
            Edit::CreateSlicer(_) | Edit::SetSlicer(_) => return false,
            Edit::Delete { at } if sheet_slicer::is_address(at) => return false,
            Edit::MergeCells { at, to, .. } => {
                return super::sheet_cells::covers(self, scope, at, to);
            }
            // Правило с номером может действовать и за пределами области.
            Edit::ConditionalFormat(edit) if edit.rule.is_none() => (&edit.at, None),
            Edit::RemoveConditionalFormat { at, rule: None } => (at, None),
            Edit::SetValidation(edit) => (&edit.at, None),
            Edit::Delete { at }
            | Edit::SetLink { at, .. }
            | Edit::SetText { at, .. }
            | Edit::InsertPicture { at, .. }
            | Edit::AddComment { at, .. }
            | Edit::ReplyComment { at, .. }
            | Edit::ResolveComment { at, .. }
            | Edit::RemoveValidation { at }
            | Edit::Format(Formatting { at, .. })
            | Edit::SetBorders { at, .. }
            | Edit::SplitCell { at }
            | Edit::Sort { at, .. }
            | Edit::SetSize { at, .. } => (at, None),
            _ => return false,
        };
        let at = sheet_comment::cell(at);
        let (Ok((home, scope)), Ok((sheet, mut range))) = (resolve(self, scope), resolve(self, at))
        else {
            return false;
        };
        if let (true, Some((rows, columns))) = (range.is_single(), size) {
            let last = |start: u32, count: usize| {
                start.saturating_add(u32::try_from(count.saturating_sub(1)).unwrap_or(u32::MAX))
            };
            range.end = ro_calc::Cell::new(
                last(range.start.row, rows),
                last(range.start.column, columns),
            );
        }
        home == sheet
            && scope.contains(range.start)
            && scope.contains(range.end)
            && self.range_is_visible(sheet, range)
    }

    fn overview(&self, language: Language) -> Overview {
        let sheets = self.book.sheets();
        let formulas: usize = sheets.iter().map(|sheet| sheet.formulas().count()).sum();
        let cells: usize = sheets.iter().map(|sheet| sheet.cell_count()).sum();
        let mut counts = Map::new();
        counts.insert("sheets".into(), sheets.len().into());
        counts.insert("cells".into(), cells.into());
        counts.insert("formulas".into(), formulas.into());
        counts.insert("names".into(), self.book.names().len().into());
        counts.insert("charts".into(), self.charts().count().into());
        let lines = |sheet, line| sheet_lines::hidden(self, sheet, line);
        let mut outline: Vec<Item> = sheets
            .iter()
            .map(|sheet| {
                let range = Range::new(Default::default(), sheet.extent());
                let hidden = self
                    .layout(sheet.id)
                    .is_some_and(|layout| layout.visibility != SheetVisibility::Visible);
                let name = ro_calc::syntax::quote_sheet(&sheet.name);
                let at = if sheet.is_empty() {
                    format!("{name}!A1")
                } else {
                    format!("{name}!{range}")
                };
                let filter = filter::details(self, sheet, &name, language);
                Item::new(at, "sheet", sheet.name.clone())
                    .maybe("filter", filter)
                    .maybe(
                        "conditional_formats",
                        conditional::details(self, sheet.id, language),
                    )
                    .maybe("validations", validation::details(self, sheet.id, language))
                    .maybe(
                        "links",
                        Some(self.links(sheet.id).len()).filter(|count| *count > 0),
                    )
                    .with("cells", sheet.cell_count())
                    .maybe("hidden", hidden.then_some(true))
                    .maybe("frozen", sheet_lines::frozen(self, sheet.id))
                    .maybe("protection", sheet_protection::details(self, sheet.id))
                    .maybe("scenarios", sheet_what_if::details(self, sheet.id))
                    .maybe("print", super::sheet_print::details(self, sheet.id))
                    .maybe("hidden_rows", lines(sheet.id, SheetLine::Rows))
                    .maybe("hidden_columns", lines(sheet.id, SheetLine::Columns))
            })
            .collect();
        outline.extend(
            self.book
                .names()
                .iter()
                // Имя отбора среза Excel тоже не показывает.
                .filter(|name| self.slicers().all(|(_, own)| own.cache != name.name))
                .map(|name| Item::new(name.name.clone(), "name", format!("={}", name.source))),
        );
        outline.extend(sheet_protection::describe(self));
        outline.extend(sheet_sources::outline(self));
        outline.extend(sheet_analysis::outline(self));
        outline.extend(sheet_comment::outline(self));
        outline.extend(sheet_table::outline(self));
        outline.extend(sheet_pivot::outline(self, language));
        outline.extend(sheet_slicer::outline(self));
        outline.extend(sheet_picture::outline(self));
        outline.extend(sheet_chart::outline(self));
        outline.extend(sheet_figure::outline(self));
        Overview { counts, outline }
    }

    fn edit(
        scratch: &mut Scratch<Self>,
        edit: &Edit,
        language: Language,
    ) -> Result<Vec<Change>, CommandError> {
        match edit {
            Edit::SetCells {
                at,
                values,
                interpret,
            } => set_cells(scratch, at, values, *interpret, language),
            Edit::InsertPicture {
                at, picture, text, ..
            } => sheet_picture::insert(scratch, at, picture.as_ref(), text),
            Edit::CreateTable { .. } | Edit::SetTable(_) | Edit::RemoveTable { .. } => {
                sheet_table::apply(scratch, edit, language)
            }
            Edit::CreatePivot(_)
            | Edit::SetPivot(_)
            | Edit::RefreshPivots { .. }
            | Edit::RemovePivot { .. } => sheet_pivot::apply(scratch, edit, language),
            Edit::GoalSeek { .. }
            | Edit::SetScenario { .. }
            | Edit::ShowScenario { .. }
            | Edit::RemoveScenario { .. }
            | Edit::ScenarioReport { .. } => sheet_what_if::apply(scratch, edit, language),
            Edit::SetQuery { .. }
            | Edit::RenameQuery { .. }
            | Edit::RemoveQuery { .. }
            | Edit::LoadQuery { .. }
            | Edit::RefreshQueries { .. }
            | Edit::SetModelTable { .. }
            | Edit::UsePowerPivot {}
            | Edit::RemoveModelTable { .. }
            | Edit::SetModelColumn { .. }
            | Edit::SetMeasure { .. }
            | Edit::RemoveMeasure { .. }
            | Edit::SetKpi { .. }
            | Edit::RemoveKpi { .. }
            | Edit::SetRelation { .. }
            | Edit::RemoveRelation { .. }
            | Edit::ModelReport { .. }
            | Edit::RefreshModel { .. }
            | Edit::LoadDax { .. } => sheet_analysis::apply(scratch, edit, language),
            Edit::TransformRange { at, name, plan } => {
                let (sheet, range) = resolve(scratch.model(), at)?;
                let area = ro_calc::Area::new(sheet, range);
                let result = scratch
                    .model()
                    .clone()
                    .transform_range(area, name, plan, &|| false)
                    .map_err(|error| message(&error))?;
                let (matched, rows) = (result.matched, result.rows);
                scratch.commit(result.edit)?;
                Ok(vec![Change {
                    at: ro_calc::syntax::quote_sheet(name.trim()),
                    after: ro_i18n::tr!(
                        language,
                        "Отобрано строк: {matched}. В результате: {rows}",
                        "Matching rows: {matched}. Output rows: {rows}"
                    ),
                    ..Change::default()
                }])
            }
            Edit::ImportCells { .. } | Edit::UpdateLink { .. } | Edit::BreakLink { .. } => {
                sheet_sources::apply(scratch, edit)
            }
            Edit::ProtectSheet { .. }
            | Edit::UnprotectSheet { .. }
            | Edit::ProtectStructure { .. }
            | Edit::UnprotectStructure { .. } => sheet_protection::apply(scratch, edit, language),
            Edit::CreateSlicer(_) | Edit::SetSlicer(_) => {
                sheet_slicer::apply(scratch, edit, language)
            }
            Edit::Delete { at } if sheet_slicer::is_address(at) => {
                sheet_slicer::apply(scratch, edit, language)
            }
            Edit::InsertShape(fields) => sheet_figure::insert(scratch, fields),
            Edit::SetShape(_) | Edit::SetShapeEffects(_) => {
                sheet_figure::change(scratch, edit, language)
            }
            Edit::Delete { at } if sheet_figure::is_address(at) => {
                sheet_figure::change(scratch, edit, language)
            }
            Edit::InsertChart(fields) => sheet_chart::insert(scratch, fields),
            Edit::SetChart(_) => sheet_chart::change(scratch, edit, language),
            Edit::Delete { at } if sheet_chart::is_address(at) => {
                sheet_chart::change(scratch, edit, language)
            }
            Edit::SetPicture { at, .. } => sheet_picture::change(scratch, at, edit, language),
            Edit::Delete { at } if sheet_picture::is_address(at) => {
                sheet_picture::change(scratch, at, edit, language)
            }
            Edit::AddComment {
                at,
                find,
                text,
                author,
            } => sheet_comment::add(scratch, at, find.as_deref(), text, author.as_ref()),
            Edit::SetText { at, .. }
            | Edit::ReplyComment { at, .. }
            | Edit::ResolveComment { at, .. } => sheet_comment::change(scratch, at, edit, language),
            Edit::Delete { at } if sheet_comment::is_address(at) => {
                sheet_comment::change(scratch, at, edit, language)
            }
            Edit::Delete { at } => {
                let (sheet, range) = resolve(scratch.model(), at)?;
                let selection = whole(sheet, range);
                tracked(scratch, sheet, range, language, |book| {
                    book.clear(&selection).map_err(|e| message(&e))
                })
            }
            Edit::Fill {
                from,
                to,
                series: Some(series),
                step,
            } => fill::extend(scratch, (from, to), *series, *step, language),
            Edit::Fill { step: Some(_), .. } => Err(CommandError::invalid(&Phrase::new(
                "step задают вместе с series",
                "step needs series",
            ))),
            Edit::Fill { from, to, .. } => {
                let (sheet, source) = resolve(scratch.model(), from)?;
                let (target, range) = resolve(scratch.model(), to)?;
                if !source.is_single() {
                    return Err(CommandError::invalid(&Phrase::new(
                        "копируется одна ячейка, для диапазона укажите series",
                        "fill copies a single cell, set series to extend a range",
                    )));
                }
                let from = CellKey::new(sheet, source.start);
                tracked(scratch, target, range, language, |book| {
                    book.copy(from, target, range).map_err(|e| message(&e))
                })
            }
            Edit::SetLink { at, find, url, tip } => {
                let fields = (find.as_deref(), url.as_deref(), tip.as_deref());
                sheet_link::set(scratch, at, fields, language)
            }
            Edit::SetName { name, formula } => {
                let find = |book: &Workbook| {
                    let known = book.book.names().iter().find(|known| known.name == *name);
                    known
                        .map(|known| format!("={}", known.source))
                        .unwrap_or_default()
                };
                let before = find(scratch.model());
                let edit = scratch.model().set_name(name, formula, language);
                scratch.commit(edit.map_err(|e| message(&e))?)?;
                Ok(vec![Change {
                    at: name.clone(),
                    before,
                    after: find(scratch.model()),
                    ..Change::default()
                }])
            }
            Edit::InsertRows { .. }
            | Edit::DeleteRows { .. }
            | Edit::InsertColumns { .. }
            | Edit::DeleteColumns { .. } => structure::restructure(scratch, edit, language),
            Edit::Filter { at, column, value } => filter::filter(
                scratch,
                at,
                Some(&[crate::FilterBy {
                    column: column.clone(),
                    values: vec![value.clone()],
                    ..Default::default()
                }]),
                language,
            ),
            Edit::FilterValues { at, criteria } => {
                filter::filter(scratch, at, Some(criteria), language)
            }
            Edit::ClearFilter { at } => filter::filter(scratch, at, None, language),
            Edit::Sort { at, keys, header } => sort::sort(scratch, at, keys, *header, language),
            Edit::AddSheet { .. }
            | Edit::CopySheet { .. }
            | Edit::DeleteSheet { .. }
            | Edit::MoveSheet { .. }
            | Edit::SetHidden { .. } => sheet_list::apply(scratch, edit, language),
            Edit::FreezePanes { at, rows, columns } => {
                super::sheet_lines::freeze(scratch, at, *rows, *columns, language)
            }
            Edit::RenameSheet { at, name } => structure::rename(scratch, at, name),
            Edit::Recalculate { all } => {
                let edit = scratch.model().calculate(*all, None);
                scratch.commit(edit)?;
                Ok(Vec::new())
            }
            Edit::SetSize { at, width, height } => {
                structure::resize(scratch, at, *width, *height, language)
            }
            Edit::Format(formatting) => format(scratch, formatting, language),
            Edit::SetBorders {
                at,
                sides,
                line,
                color,
            } => super::sheet_cells::set_borders(
                scratch,
                at,
                sides.unwrap_or_default(),
                line.unwrap_or_default(),
                color.as_deref(),
            ),
            Edit::MergeCells { at, to, discard } => {
                super::sheet_cells::merge(scratch, at, to, *discard, language)
            }
            Edit::SplitCell { at } => super::sheet_cells::split(scratch, at),
            Edit::ConditionalFormat(edit) => conditional::set(scratch, edit, language),
            Edit::SetValidation(edit) => validation::set(scratch, edit, language),
            Edit::SetPrint(edit) => super::sheet_print::set(scratch, edit, language),
            Edit::RemoveValidation { at } => validation::remove(scratch, at, language),
            Edit::RemoveConditionalFormat { at, rule } => {
                conditional::remove(scratch, at, *rule, language)
            }
            other => Err(unsuitable(other, DocumentKind::Sheets.name())),
        }
    }

    fn doubts(
        &self,
        before: &Self,
        edit: &Edit,
        change: &Change,
        language: Language,
    ) -> Vec<String> {
        // Остальные операции повторяют то, что в книге уже есть.
        if !matches!(edit, Edit::SetCells { .. } | Edit::Fill { .. }) {
            return Vec::new();
        }
        match resolve(self, &change.at) {
            Ok((sheet, range)) if range.is_single() => {
                sheet_doubts::find(self, before, CellKey::new(sheet, range.start), language)
            }
            _ => Vec::new(),
        }
    }

    fn consequences(&self, before: &Self, language: Language) -> Vec<Change> {
        let mut output = Vec::new();
        for sheet in self.book.sheets() {
            for (cell, _) in sheet.formulas() {
                let key = CellKey::new(sheet.id, cell);
                // Строки могли сдвинуться: формула сравнивается сама с собой.
                let Some(known) = self.place_before(before, key) else {
                    continue;
                };
                let (old, new) = (before.book.view(known), self.book.view(key));
                let same_formula = old.formula.is_some();
                if !same_formula || (old.value == new.value && old.state == new.state) {
                    continue;
                }
                let state = |view: &ro_calc::CellView, text: String| match view.state {
                    CalculationState::Stale => {
                        format!("{text} ({})", language.pick("устарело", "stale"))
                    }
                    _ => text,
                };
                output.push(Change {
                    at: self.address(key),
                    before: state(&old, before.shown(known, language).text),
                    after: state(&new, self.shown(key, language).text),
                    ..Change::default()
                });
                if output.len() == MAX_CONSEQUENCES {
                    return output;
                }
            }
        }
        output
    }
}

pub(super) fn whole(sheet: SheetId, range: Range) -> Selection {
    Selection {
        sheet,
        active: range.start,
        anchor: range.end,
    }
}

/// Выполняет правку диапазона и перечисляет изменившиеся в нём ячейки.
pub(super) fn tracked(
    scratch: &mut Scratch<Workbook>,
    sheet: SheetId,
    range: Range,
    language: Language,
    edit: impl FnOnce(&Workbook) -> Result<ro_sheets::SheetsTransaction, CommandError>,
) -> Result<Vec<Change>, CommandError> {
    let before = scratch.model().clone();
    let edit = edit(&before)?;
    scratch.commit(edit)?;
    let mut keys = occupied(&before, sheet, Some(range));
    keys.extend(occupied(scratch.model(), sheet, Some(range)));
    keys.sort_unstable_by_key(|key| (key.cell.row, key.cell.column));
    keys.dedup();
    Ok(keys
        .into_iter()
        .map(|key| Change {
            at: before.address(key),
            before: summary(&before, key, language),
            after: summary(scratch.model(), key, language),
            ..Change::default()
        })
        .filter(|change| change.before != change.after)
        .collect())
}

fn set_cells(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    values: &[Vec<serde_json::Value>],
    interpret: bool,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let (sheet, range) = resolve(scratch.model(), at)?;
    let rows = values.len();
    let columns = values.iter().map(Vec::len).max().unwrap_or(0);
    let fits =
        range.is_single() || (range.rows() as usize == rows && range.columns() as usize == columns);
    if rows == 0 || columns == 0 || !fits {
        return Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
            ro_i18n::tr!(
                language,
                "размер значений {rows}×{columns} не совпадает с диапазоном {at}",
                "values of size {rows}×{columns} do not match the range {at}"
            )
        }));
    }
    let mut changes = Vec::new();
    for (down, row) in values.iter().enumerate() {
        for (right, value) in row.iter().enumerate() {
            let cell = ro_calc::Cell::new(
                range.start.row.saturating_add(down as u32),
                range.start.column.saturating_add(right as u32),
            );
            let key = CellKey::new(sheet, cell);
            let book = scratch.model();
            let before = summary(book, key, language);
            let edit = match value {
                serde_json::Value::Null => book.set_value(key, Value::Blank),
                serde_json::Value::Bool(flag) => book.set_value(key, Value::Bool(*flag)),
                serde_json::Value::Number(number) => {
                    book.set_value(key, Value::number(number.as_f64().unwrap_or(f64::NAN)))
                }
                serde_json::Value::String(text) if interpret || text.starts_with('=') => {
                    book.enter(key, text, language).map_err(|e| message(&e))?
                }
                serde_json::Value::String(text) => book.set_value(key, Value::text(text)),
                _ => {
                    return Err(CommandError::invalid(&Phrase::new(
                        "значение ячейки — число, строка, логическое или null",
                        "a cell value is a number, a string, a boolean or null",
                    )));
                }
            };
            scratch.commit(edit)?;
            changes.push(Change {
                at: scratch.model().address(key),
                before,
                after: summary(scratch.model(), key, language),
                ..Change::default()
            });
        }
    }
    Ok(changes)
}

/// Excel отклоняет книгу с более длинным именем шрифта.
fn is_wrong_font(name: &str) -> bool {
    let name = name.trim();
    name.is_empty() || name.chars().count() > 31 || name.chars().any(char::is_control)
}

fn format(
    scratch: &mut Scratch<Workbook>,
    formatting: &Formatting,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    formatting.check(DocumentKind::Sheets)?;
    let align = match formatting.align {
        None => None,
        Some(TextAlign::Start) => Some(HorizontalAlign::Left),
        Some(TextAlign::Center) => Some(HorizontalAlign::Center),
        Some(TextAlign::End) => Some(HorizontalAlign::Right),
        Some(TextAlign::Justify) => {
            return Err(CommandError::new(
                ErrorCode::Unsupported,
                &Phrase::new(
                    "ячейки не выравниваются по ширине",
                    "cells cannot be justified",
                ),
            ));
        }
    };
    let (size, color, fill) = (
        formatting.size(409.0)?,
        formatting.color()?,
        formatting.fill()?,
    );
    if formatting.font.as_deref().is_some_and(is_wrong_font) {
        return Err(CommandError::invalid(&Phrase::new(
            "имя шрифта — от 1 до 31 знака",
            "a font name has 1 to 31 characters",
        )));
    }
    let vertical = formatting.vertical.map(|align| match align {
        CellAlign::Top => VerticalAlign::Top,
        CellAlign::Center => VerticalAlign::Center,
        CellAlign::Bottom => VerticalAlign::Bottom,
    });
    let at = &formatting.at;
    let (sheet, range) = resolve(scratch.model(), at)?;
    let transaction = scratch.model().restyle(&whole(sheet, range), |format| {
        format.bold = formatting.bold.unwrap_or(format.bold);
        format.italic = formatting.italic.unwrap_or(format.italic);
        format.underline = formatting.underline.unwrap_or(format.underline);
        format.strike = formatting.strike.unwrap_or(format.strike);
        format.size = size.unwrap_or(format.size);
        if let Some(font) = &formatting.font {
            format.font = font.trim().to_owned();
        }
        format.wrap = formatting.wrap.unwrap_or(format.wrap);
        format.is_locked = formatting.locked.unwrap_or(format.is_locked);
        format.hides_formula = formatting.hide_formula.unwrap_or(format.hides_formula);
        format.vertical = vertical.unwrap_or(format.vertical);
        format.color = color.or(format.color);
        format.fill = fill.unwrap_or(format.fill);
        format.horizontal = align.unwrap_or(format.horizontal);
        if let Some(indent) = formatting.indent {
            format.set_indent(indent);
        }
        if let Some(code) = &formatting.number_format {
            format.number = NumberFormat::new(code);
        }
    });
    let key = CellKey::new(sheet, range.start);
    let before = scratch.model().shown(key, language).text;
    scratch.commit(transaction.map_err(|e| message(&e))?)?;
    Ok(vec![Change {
        at: at.clone(),
        before,
        after: formatting.summary(language),
        ..Change::default()
    }])
}
