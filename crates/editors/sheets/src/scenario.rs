//! Сценарии: именованные наборы значений одних и тех же ячеек и отчёт о том,
//! что даёт каждый набор.

use ro_calc::syntax::StructureEdit;
use ro_calc::{CalculationMode, Cell, CellKey, Range, SheetId, Value};
use ro_i18n::Phrase;

use crate::{
    CellFormat, Content, EditError, HorizontalAlign, Operation, SheetRight, SheetsTransaction,
    Workbook,
};

/// Больше изменяемых ячеек Excel в одном сценарии не хранит.
const MAX_CELLS: usize = 32;
/// Больше сценариев лист не принимает: отчёт пересчитывает книгу для каждого.
const MAX_SCENARIOS: usize = 250;

const UNKNOWN: Phrase = Phrase::new("такого сценария нет", "no such scenario");
const NAMELESS: Phrase = Phrase::new(
    "имя сценария — от 1 до 255 знаков",
    "a scenario name has 1 to 255 characters",
);
const SIZE: Phrase = Phrase::new(
    "в сценарии от 1 до 32 изменяемых ячеек",
    "a scenario changes 1 to 32 cells",
);
const MANY: Phrase = Phrase::new(
    "на листе не больше 250 сценариев",
    "a sheet has at most 250 scenarios",
);
const FORMULA: Phrase = Phrase::new(
    "сценарий меняет только ячейки без формул",
    "a scenario changes only cells without formulas",
);
const NO_RESULTS: Phrase = Phrase::new(
    "для отчёта нужны от 1 до 32 ячеек результата с формулами",
    "the report needs 1 to 32 result cells with formulas",
);
const EMPTY: Phrase = Phrase::new("на листе нет сценариев", "the sheet has no scenarios");

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Scenario {
    pub name: String,
    pub comment: String,
    pub user: String,
    pub cells: Vec<(Cell, Value)>,
    /// Закрыт от правки, пока лист защищён.
    pub is_locked: bool,
    /// Не показывается, пока лист защищён.
    pub is_hidden: bool,
}

fn is_named(own: &Scenario, name: &str) -> bool {
    own.name.to_lowercase() == name.trim().to_lowercase()
}

/// Сценарии листа после вставки или удаления строк и столбцов.
pub(crate) fn shift(scenarios: &mut Vec<Scenario>, edit: StructureEdit) {
    scenarios.retain_mut(|own| {
        own.cells.retain_mut(|(cell, _)| match edit.cell(*cell) {
            Some(moved) => {
                *cell = moved;
                true
            }
            None => false,
        });
        !own.cells.is_empty()
    });
}

impl Workbook {
    pub fn scenarios(&self, sheet: SheetId) -> &[Scenario] {
        let layout = self.layout(sheet);
        layout.map_or(&[], |layout| layout.scenarios.as_slice())
    }

    pub fn scenario(&self, sheet: SheetId, name: &str) -> Option<&Scenario> {
        self.scenarios(sheet).iter().find(|own| is_named(own, name))
    }

    fn known_scenario(&self, sheet: SheetId, name: &str) -> Result<&Scenario, EditError> {
        let known = self.scenario(sheet, name);
        known.ok_or(EditError::Rule(UNKNOWN))
    }

    fn put_scenarios(label: Phrase, sheet: SheetId, scenarios: Vec<Scenario>) -> SheetsTransaction {
        SheetsTransaction::single(label, Operation::SetScenarios { sheet, scenarios })
    }

    /// Создаёт сценарий или дополняет известный. Без `values` берутся текущие
    /// значения ячеек.
    pub fn set_scenario(
        &self,
        (sheet, range): (SheetId, Range),
        name: &str,
        values: Option<Vec<Value>>,
        comment: Option<&str>,
    ) -> Result<SheetsTransaction, EditError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 255 {
            return Err(EditError::Rule(NAMELESS));
        }
        let count = u64::from(range.end.row - range.start.row + 1)
            * u64::from(range.end.column - range.start.column + 1);
        if count > MAX_CELLS as u64 {
            return Err(EditError::Rule(SIZE));
        }
        let cells: Vec<Cell> = range.cells().collect();
        let key = |cell: &Cell| CellKey::new(sheet, *cell);
        if cells
            .iter()
            .any(|cell| self.book.formula(key(cell)).is_some())
        {
            return Err(EditError::Rule(FORMULA));
        }
        let values = match values {
            Some(values) if values.len() == cells.len() => values,
            Some(_) => return Err(EditError::Rule(SIZE)),
            None => cells
                .iter()
                .map(|cell| self.book.value(key(cell)))
                .collect(),
        };
        let mut scenarios = self.scenarios(sheet).to_vec();
        let at = match scenarios.iter().position(|own| is_named(own, name)) {
            Some(at) => at,
            None if scenarios.len() >= MAX_SCENARIOS => return Err(EditError::Rule(MANY)),
            None => {
                scenarios.push(Scenario {
                    name: name.to_owned(),
                    is_locked: true,
                    ..Scenario::default()
                });
                scenarios.len() - 1
            }
        };
        let own = &mut scenarios[at];
        own.cells.retain(|(cell, _)| !range.contains(*cell));
        own.cells.extend(cells.into_iter().zip(values));
        own.cells.sort_by_key(|(cell, _)| (cell.row, cell.column));
        if own.cells.len() > MAX_CELLS {
            return Err(EditError::Rule(SIZE));
        }
        if let Some(comment) = comment {
            own.comment = comment.trim().chars().take(255).collect();
        }
        let label = Phrase::new("Сценарий", "Scenario");
        Ok(Self::put_scenarios(label, sheet, scenarios))
    }

    pub fn remove_scenario(
        &self,
        sheet: SheetId,
        name: &str,
    ) -> Result<SheetsTransaction, EditError> {
        self.known_scenario(sheet, name)?;
        let mut scenarios = self.scenarios(sheet).to_vec();
        scenarios.retain(|own| !is_named(own, name));
        let label = Phrase::new("Удаление сценария", "Delete scenario");
        Ok(Self::put_scenarios(label, sheet, scenarios))
    }

    /// Записывает значения сценария в его ячейки.
    pub fn show_scenario(
        &self,
        sheet: SheetId,
        name: &str,
    ) -> Result<SheetsTransaction, EditError> {
        let own = self.known_scenario(sheet, name)?;
        let mut operations = Vec::new();
        for (cell, value) in &own.cells {
            let key = CellKey::new(sheet, *cell);
            if self.book.formula(key).is_some() {
                return Err(EditError::Rule(FORMULA));
            }
            if self.book.value(key) != *value {
                let content = Content::Value(value.clone());
                operations.push(Operation::SetCell { key, content });
            }
        }
        let label = Phrase::new("Показ сценария", "Show scenario");
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Новый лист: значения ячеек и результаты сейчас и при каждом сценарии.
    pub fn scenario_report(
        &self,
        sheet: SheetId,
        results: &[CellKey],
    ) -> Result<SheetsTransaction, EditError> {
        let scenarios: Vec<&Scenario> = self.shown_scenarios(sheet).collect();
        if scenarios.is_empty() {
            return Err(EditError::Rule(EMPTY));
        }
        let has_formula = |key: &CellKey| self.book.formula(*key).is_some();
        if results.is_empty() || results.len() > MAX_CELLS || !results.iter().all(has_formula) {
            return Err(EditError::Rule(NO_RESULTS));
        }
        let mut inputs: Vec<Cell> = Vec::new();
        for (cell, _) in scenarios.iter().flat_map(|own| &own.cells) {
            if !inputs.contains(cell) {
                inputs.push(*cell);
            }
        }
        inputs.sort_by_key(|cell| (cell.row, cell.column));
        let inputs: Vec<CellKey> = inputs.iter().map(|c| CellKey::new(sheet, *c)).collect();
        let mut columns = vec![self.outcome(&[], &inputs, results)?];
        for own in &scenarios {
            columns.push(self.outcome(&own.cells, &inputs, results)?);
        }
        let language = self.book.environment.language;
        let after = Some(sheet);
        let name = self.report_name(language.pick("Сценарии", "Scenarios"));
        let added = self.add_sheet(Some(&name), after)?;
        let home = added.selection.map(|selection| selection.sheet);
        let home = home.ok_or(ro_calc::BookError::UnknownSheet)?;
        let mut rows: Vec<Vec<Value>> = Vec::new();
        let text = |text: &str| Value::from(text);
        let mut header = vec![text(""), text(language.pick("Сейчас", "Current"))];
        header.extend(scenarios.iter().map(|own| text(&own.name)));
        rows.push(header);
        let is_here = |key: &CellKey| key.sheet == sheet;
        let title = |key: &CellKey| match is_here(key) {
            true => text(&key.cell.to_string()),
            false => text(&self.address(*key)),
        };
        let sections = [
            (
                language.pick("Изменяемые ячейки", "Changing cells"),
                &inputs[..],
                0,
            ),
            (
                language.pick("Результаты", "Results"),
                results,
                inputs.len(),
            ),
        ];
        let mut bold = vec![0];
        let mut origins: Vec<(u32, CellKey)> = Vec::new();
        for (name, keys, from) in sections {
            bold.push(rows.len() as u32);
            rows.push(vec![text(name)]);
            for (index, key) in keys.iter().enumerate() {
                origins.push((rows.len() as u32, *key));
                let own = columns.iter().map(|column| column[from + index].clone());
                rows.push(std::iter::once(title(key)).chain(own).collect());
            }
        }
        let mut operations = added.operations;
        for (row, values) in rows.into_iter().enumerate() {
            for (column, value) in values.into_iter().enumerate() {
                let key = CellKey::new(home, Cell::new(row as u32, column as u32));
                if value != text("") {
                    let content = Content::Value(value);
                    operations.push(Operation::SetCell { key, content });
                }
            }
        }
        self.dress_report(home, columns.len() as u32, &bold, &origins, &mut operations);
        let label = Phrase::new("Отчёт по сценариям", "Scenario report");
        let transaction = SheetsTransaction::new(label, operations);
        Ok(match added.selection {
            Some(selection) => transaction.select(selection),
            None => transaction,
        })
    }

    fn report_name(&self, base: &str) -> String {
        std::iter::once(base.to_owned())
            .chain((2..).map(|number: u32| format!("{base} {number}")))
            .find(|name| self.book.sheet_by_name(name).is_none())
            .unwrap_or_default()
    }

    /// Значения ячеек после подстановки. Книга при этом не меняется.
    fn outcome(
        &self,
        cells: &[(Cell, Value)],
        inputs: &[CellKey],
        results: &[CellKey],
    ) -> Result<Vec<Value>, EditError> {
        let shown = inputs.iter().chain(results);
        if cells.is_empty() {
            return Ok(shown.map(|key| self.book.value(*key)).collect());
        }
        let Some(home) = inputs.first().map(|key| key.sheet) else {
            return Ok(Vec::new());
        };
        let mut book = self.book.clone();
        book.settings.mode = CalculationMode::Automatic;
        for (cell, value) in cells {
            book.set_value(CellKey::new(home, *cell), value.clone())?;
        }
        book.recalculate();
        Ok(shown.map(|key| book.value(*key)).collect())
    }

    /// Жирные заголовки и числовой вид исходных ячеек.
    fn dress_report(
        &self,
        home: SheetId,
        columns: u32,
        bold: &[u32],
        origins: &[(u32, CellKey)],
        operations: &mut Vec<Operation>,
    ) {
        let mut paint = |row: u32, column: u32, format: CellFormat| {
            let key = CellKey::new(home, Cell::new(row, column));
            let style = self.intern(format, key, operations);
            operations.push(Operation::SetStyle {
                key,
                style: Some(style),
            });
        };
        for row in bold {
            for column in 0..=columns {
                let is_title = column == 0 || *row > 0;
                paint(
                    *row,
                    column,
                    CellFormat {
                        bold: true,
                        horizontal: match is_title {
                            true => HorizontalAlign::General,
                            false => HorizontalAlign::Right,
                        },
                        ..self.formats[0].clone()
                    },
                );
            }
        }
        for (row, key) in origins {
            let number = self.format(*key).number.clone();
            if number.is_general() {
                continue;
            }
            for column in 1..=columns {
                paint(
                    *row,
                    column,
                    CellFormat {
                        number: number.clone(),
                        ..self.formats[0].clone()
                    },
                );
            }
        }
    }

    pub(crate) fn apply_scenarios(
        &mut self,
        sheet: SheetId,
        scenarios: &[Scenario],
    ) -> Result<Operation, EditError> {
        let known = &mut self.sheet_layout(sheet)?.scenarios;
        Ok(Operation::SetScenarios {
            sheet,
            scenarios: std::mem::replace(known, scenarios.to_vec()),
        })
    }

    /// Сценарии, которые можно назвать пользователю.
    pub fn shown_scenarios(&self, sheet: SheetId) -> impl Iterator<Item = &Scenario> {
        let hides = !self.is_allowed(sheet, SheetRight::Scenarios);
        let all = self.scenarios(sheet).iter();
        all.filter(move |own| !(hides && own.is_hidden))
    }
}
