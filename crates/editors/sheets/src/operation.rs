use std::sync::Arc;

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, Formula, MAX_COLUMNS, MAX_ROWS, Range, SheetId, StoredCell, Value};
use ro_session::Model;

use crate::structure::{Removed, Renamed};
use crate::{CellFormat, EditError, Selection, Sorted, StyleId, Workbook};

/// Новое содержимое ячейки.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Content {
    Value(Value),
    Formula(Arc<Formula>),
    /// Прежнее состояние вместе с сохранённым значением.
    Stored(StoredCell),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    SetCell {
        key: CellKey,
        content: Content,
    },
    /// `None` возвращает ячейке формат строки или столбца.
    SetStyle {
        key: CellKey,
        style: Option<StyleId>,
    },
    /// Добавляет формат в таблицу. Номер следующий по порядку.
    AddFormat {
        at: StyleId,
        format: Box<CellFormat>,
    },
    /// Удаляет последний формат. Нужна для отмены.
    DropFormat {
        at: StyleId,
    },
    /// Ширина в пунктах. `None` возвращает ширину по умолчанию.
    SetWidth {
        sheet: SheetId,
        column: u32,
        width: Option<f64>,
    },
    SetHeight {
        sheet: SheetId,
        row: u32,
        height: Option<f64>,
    },
    /// Полный набор объединённых областей листа.
    SetMerged {
        sheet: SheetId,
        merged: Vec<Range>,
    },
    /// Полный набор правил условного форматирования листа.
    SetRules {
        sheet: SheetId,
        rules: Vec<crate::ConditionalRule>,
    },
    /// Полный набор проверок данных листа.
    SetValidations {
        sheet: SheetId,
        validations: Vec<crate::Validation>,
    },
    /// Полный набор гиперссылок листа.
    SetLinks {
        sheet: SheetId,
        links: Vec<crate::Hyperlink>,
    },
    /// Все примечания листа.
    SetComments {
        sheet: SheetId,
        comments: Vec<crate::SheetComment>,
    },
    /// Сведения о файле целиком.
    SetProperties(Box<ro_properties::Properties>),
    /// Проект VBA целиком. `None` — макросов нет.
    SetMacros(Option<std::sync::Arc<ro_macros::Project>>),
    /// Запросы, подключения и модель данных целиком.
    SetSources(std::sync::Arc<crate::DataSources>),
    /// Все рисунки листа.
    SetPictures {
        sheet: SheetId,
        pictures: Vec<crate::SheetPicture>,
    },
    /// Все фигуры и надписи листа.
    SetFigures {
        sheet: SheetId,
        figures: Vec<crate::SheetFigure>,
    },
    /// Все диаграммы листа.
    SetCharts {
        sheet: SheetId,
        charts: Vec<crate::ChartObject>,
    },
    /// Таблица вместо прежней с именем `name`. Без `table` прежняя становится
    /// обычным диапазоном, без `name` добавляется новая. `undo` есть только у
    /// обратной правки.
    SetTable {
        name: Option<String>,
        table: Option<Box<crate::SheetTable>>,
        undo: Option<Box<crate::OldTable>>,
    },
    /// Все сводные таблицы листа.
    SetPivots {
        sheet: SheetId,
        pivots: Vec<crate::PivotTable>,
    },
    /// Все срезы листа.
    SetSlicers {
        sheet: SheetId,
        slicers: Vec<crate::Slicer>,
    },
    /// Имя книги или листа. Выражение в английской записи без знака
    /// равенства, `None` удаляет имя.
    SetName {
        name: String,
        scope: Option<SheetId>,
        formula: Option<String>,
    },
    /// Вставка или удаление строк и столбцов. `undo` есть только у обратной
    /// правки и возвращает то, что пропало при прямой.
    Restructure {
        sheet: SheetId,
        edit: StructureEdit,
        undo: Option<Box<Removed>>,
    },
    /// Перестановка строк диапазона: на место `i` встаёт прежняя `order[i]`.
    /// `undo` есть только у обратной правки.
    SortRows {
        sheet: SheetId,
        range: Range,
        order: Arc<[u32]>,
        undo: Option<Box<Sorted>>,
    },
    Filter(crate::FilterChange),
    RenameSheet {
        sheet: SheetId,
        name: String,
        undo: Option<Box<Renamed>>,
    },
    /// Ставит в книгу новый, скопированный или прежде удалённый лист.
    AttachSheet(Box<crate::SheetContent>),
    /// Убирает лист. `is_undo` есть только у отмены добавления: ссылки на лист
    /// тогда остаются прежними.
    DetachSheet {
        sheet: SheetId,
        is_undo: bool,
    },
    MoveSheet {
        sheet: SheetId,
        to: usize,
        is_undo: bool,
    },
    SetVisibility {
        sheet: SheetId,
        visibility: crate::SheetVisibility,
    },
    /// Сколько первых строк и столбцов закреплено.
    SetFrozen {
        sheet: SheetId,
        frozen: Cell,
    },
    /// Параметры печати листа целиком.
    SetPrint {
        sheet: SheetId,
        print: Box<crate::PrintSetup>,
    },
    /// Защита листа целиком. `None` снимает её.
    ProtectSheet {
        sheet: SheetId,
        protection: Option<Box<crate::SheetProtection>>,
    },
    /// Все сценарии листа.
    SetScenarios {
        sheet: SheetId,
        scenarios: Vec<crate::Scenario>,
    },
    /// Связи с другими книгами целиком, вместе с сохранёнными значениями.
    SetBookLinks(Vec<Arc<ro_calc::BookLink>>),
    /// Защита состава и имён листов.
    ProtectStructure(Option<Box<crate::BookProtection>>),
    /// Полный набор скрытых вручную строк или столбцов листа.
    SetHiddenLines {
        sheet: SheetId,
        line: crate::SheetLine,
        hidden: std::collections::BTreeSet<u32>,
    },
    /// Пересчёт независимо от режима. `all` не доверяет сохранённым значениям.
    /// `now` обновляет текущее время и случайные числа, без него они прежние.
    Calculate {
        all: bool,
        now: Option<f64>,
    },
    /// Возвращает ячейкам значения, а книге время до пересчёта. Нужна для отмены.
    RestoreCells {
        cells: Vec<(CellKey, StoredCell)>,
        now: f64,
        seed: u64,
    },
    /// Снимок модели данных для функций CUBE. Ячейки с ними пересчитываются.
    SetCube(crate::CubeLink),
}

impl Model for Workbook {
    type Operation = Operation;
    type Selection = Selection;
    type Error = EditError;

    fn apply(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        match operation {
            Operation::Filter(change) => self.apply_filter(change),
            Operation::SetCell { key, content } => {
                self.check_filter_key(*key)?;
                let previous = self.book.store_cell(*key);
                match content {
                    Content::Value(value) => self.book.set_value(*key, value.clone())?,
                    Content::Formula(formula) => {
                        self.book.set_formula(*key, Arc::clone(formula))?
                    }
                    Content::Stored(stored) => self.book.restore_cell(*key, stored.clone())?,
                }
                Ok(Operation::SetCell {
                    key: *key,
                    content: Content::Stored(previous),
                })
            }
            Operation::SetStyle { key, style } => {
                if let Some(style) = style
                    && style.0 as usize >= self.formats.len()
                {
                    return Err(EditError::UnknownStyle(style.0));
                }
                check(key.cell)?;
                let layout = self
                    .layout(key.sheet)
                    .ok_or(ro_calc::BookError::UnknownSheet)?;
                let next = style.unwrap_or_else(|| layout.inherited(key.cell));
                if self
                    .formats
                    .get(next.0 as usize)
                    .is_some_and(|format| format.number != self.format(*key).number)
                {
                    self.check_filter_key(*key)?;
                }
                let styles = &mut self.sheet_layout(key.sheet)?.styles;
                let previous = match style {
                    Some(style) => styles.insert(key.cell, *style),
                    None => styles.remove(&key.cell),
                };
                Ok(Operation::SetStyle {
                    key: *key,
                    style: previous,
                })
            }
            Operation::AddFormat { at, format } => {
                if at.0 as usize != self.formats.len() {
                    return Err(EditError::UnknownStyle(at.0));
                }
                self.formats.push((**format).clone());
                Ok(Operation::DropFormat { at: *at })
            }
            Operation::DropFormat { at } => {
                // Формат по умолчанию удалить нельзя.
                if self.formats.len() < 2 || at.0 as usize + 1 != self.formats.len() {
                    return Err(EditError::UnknownStyle(at.0));
                }
                let format = self.formats.pop().unwrap_or_default();
                Ok(Operation::AddFormat {
                    at: *at,
                    format: Box::new(format),
                })
            }
            Operation::SetWidth {
                sheet,
                column,
                width,
            } => {
                check(Cell::new(0, *column))?;
                let widths = &mut self.sheet_layout(*sheet)?.widths;
                Ok(Operation::SetWidth {
                    sheet: *sheet,
                    column: *column,
                    width: replace(widths, *column, *width, 1800.0)?,
                })
            }
            Operation::SetHeight { sheet, row, height } => {
                check(Cell::new(*row, 0))?;
                let heights = &mut self.sheet_layout(*sheet)?.heights;
                Ok(Operation::SetHeight {
                    sheet: *sheet,
                    row: *row,
                    height: replace(heights, *row, *height, 409.0)?,
                })
            }
            Operation::SetMerged { sheet, merged } => {
                for range in merged {
                    check(range.end)?;
                }
                let known = &mut self.sheet_layout(*sheet)?.merged;
                Ok(Operation::SetMerged {
                    sheet: *sheet,
                    merged: std::mem::replace(known, merged.clone()),
                })
            }
            Operation::SetRules { sheet, rules } => self.apply_rules(*sheet, rules),
            Operation::SetValidations { sheet, validations } => {
                self.apply_validations(*sheet, validations)
            }
            Operation::SetLinks { sheet, links } => self.apply_links(*sheet, links),
            Operation::SetComments { sheet, comments } => self.apply_comments(*sheet, comments),
            Operation::SetMacros(macros) => {
                let before = std::mem::replace(&mut self.macros, macros.clone());
                Ok(Operation::SetMacros(before))
            }
            Operation::SetCube(cube) => Ok(Operation::SetCube(cube.apply(&mut self.book))),
            Operation::SetSources(sources) => {
                let mut sources = Arc::clone(sources);
                // Чужая правка приходит без данных Power Pivot.
                if sources.stored.is_none() && self.sources.stored.is_some() {
                    Arc::make_mut(&mut sources)
                        .stored
                        .clone_from(&self.sources.stored);
                }
                let before = std::mem::replace(&mut self.sources, sources);
                // Меры изменились: ответы прежнего снимка уже не про эту модель.
                if self.book.cube().is_some()
                    && !self.sources.definition.counts_as(&before.definition)
                {
                    self.book.set_cube(None);
                }
                Ok(Operation::SetSources(before))
            }
            Operation::SetProperties(properties) => {
                let before = std::mem::replace(&mut self.properties, (**properties).clone());
                Ok(Operation::SetProperties(Box::new(before)))
            }
            Operation::SetPictures { sheet, pictures } => self.apply_pictures(*sheet, pictures),
            Operation::SetFigures { sheet, figures } => self.apply_figures(*sheet, figures),
            Operation::SetCharts { sheet, charts } => self.apply_charts(*sheet, charts),
            Operation::SetTable { name, table, undo } => {
                self.apply_table(name.as_deref(), table.as_deref(), undo.as_deref())
            }
            Operation::SetPivots { sheet, pivots } => self.apply_pivots(*sheet, pivots),
            Operation::SetSlicers { sheet, slicers } => self.apply_slicers(*sheet, slicers),
            Operation::SetName {
                name,
                scope,
                formula,
            } => {
                let known = |defined: &&ro_calc::DefinedName| {
                    defined.scope == *scope && defined.name.eq_ignore_ascii_case(name)
                };
                let previous = self.book.names().iter().find(known);
                let previous = previous.map(|defined| defined.source.clone());
                match formula {
                    Some(text) => self.book.define_name_in(
                        name,
                        *scope,
                        &format!("={text}"),
                        ro_i18n::Language::English,
                    )?,
                    None => {
                        self.book.remove_name(name, *scope);
                    }
                }
                Ok(Operation::SetName {
                    name: name.clone(),
                    scope: *scope,
                    formula: previous,
                })
            }
            Operation::Restructure { sheet, edit, undo } => {
                self.apply_structure(*sheet, *edit, undo.as_deref())
            }
            Operation::SortRows {
                sheet,
                range,
                order,
                undo,
            } => self.apply_sort(*sheet, *range, order, undo.as_deref()),
            Operation::RenameSheet { sheet, name, undo } => {
                self.apply_name(*sheet, name, undo.as_deref())
            }
            Operation::AttachSheet(content) => self.apply_attach(content),
            Operation::DetachSheet { sheet, is_undo } => self.apply_detach(*sheet, *is_undo),
            Operation::MoveSheet { sheet, to, is_undo } => self.apply_move(*sheet, *to, *is_undo),
            Operation::SetVisibility { sheet, visibility } => {
                self.apply_visibility(*sheet, *visibility)
            }
            Operation::SetFrozen { sheet, frozen } => self.apply_frozen(*sheet, *frozen),
            Operation::SetPrint { sheet, print } => self.apply_print(*sheet, print),
            Operation::ProtectSheet { sheet, protection } => {
                self.apply_protection(*sheet, protection.as_deref())
            }
            Operation::SetScenarios { sheet, scenarios } => self.apply_scenarios(*sheet, scenarios),
            Operation::SetBookLinks(links) => {
                Ok(Operation::SetBookLinks(self.book.set_links(links.clone())))
            }
            Operation::ProtectStructure(protection) => {
                Ok(self.apply_book_protection(protection.as_deref()))
            }
            Operation::SetHiddenLines {
                sheet,
                line,
                hidden,
            } => self.apply_hidden(*sheet, *line, hidden),
            Operation::Calculate { all, now } => {
                let environment = &mut self.book.environment;
                let previous = (environment.now, environment.seed);
                if let Some(now) = now.filter(|now| now.is_finite()) {
                    environment.now = now;
                    environment.seed = now.to_bits();
                }
                let keys = self.formula_keys();
                let before: Vec<StoredCell> =
                    keys.iter().map(|key| self.book.store_cell(*key)).collect();
                if *all {
                    self.book.calculate_all();
                } else {
                    self.book.calculate_now();
                }
                let changed = keys.into_iter().zip(before);
                Ok(Operation::RestoreCells {
                    cells: changed
                        .filter(|(key, stored)| self.book.store_cell(*key) != *stored)
                        .collect(),
                    now: previous.0,
                    seed: previous.1,
                })
            }
            Operation::RestoreCells { cells, now, seed } => {
                // Повтор пересчёта берёт то же время, что и первый раз.
                let environment = &mut self.book.environment;
                let moment = (environment.seed != *seed).then_some(environment.now);
                environment.now = *now;
                environment.seed = *seed;
                for (key, stored) in cells {
                    self.book.restore_cell(*key, stored.clone())?;
                }
                Ok(Operation::Calculate {
                    all: true,
                    now: moment,
                })
            }
        }
    }

    fn complete(&self, operations: Vec<Operation>) -> Result<Vec<Operation>, EditError> {
        self.check_pivot_cells(&operations)?;
        self.check_protection(&operations)?;
        self.follow_headers(self.follow_pivots(operations))
    }

    fn settle(&mut self) {
        self.last_calculation = self.book.recalculate();
        self.refresh_charts();
    }
}

impl Workbook {
    fn formula_keys(&self) -> Vec<CellKey> {
        let sheets = self.book.sheets().iter();
        sheets
            .flat_map(|sheet| {
                let cells = sheet.formulas();
                cells.map(|(cell, _)| CellKey::new(sheet.id, cell))
            })
            .collect()
    }

    pub(crate) fn sheet_layout(
        &mut self,
        sheet: SheetId,
    ) -> Result<&mut crate::SheetLayout, EditError> {
        self.layout_mut(sheet)
            .ok_or(EditError::Book(ro_calc::BookError::UnknownSheet))
    }
}

fn check(cell: Cell) -> Result<(), EditError> {
    if cell.row < MAX_ROWS && cell.column < MAX_COLUMNS {
        Ok(())
    } else {
        Err(EditError::Book(ro_calc::BookError::OutOfSheet))
    }
}

fn replace(
    sizes: &mut std::collections::BTreeMap<u32, f64>,
    index: u32,
    size: Option<f64>,
    limit: f64,
) -> Result<Option<f64>, EditError> {
    match size {
        Some(size) if !(0.0..=limit).contains(&size) => Err(EditError::InvalidSize),
        Some(size) => Ok(sizes.insert(index, size)),
        None => Ok(sizes.remove(&index)),
    }
}
