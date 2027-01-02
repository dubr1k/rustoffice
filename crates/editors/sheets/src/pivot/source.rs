//! Где лежат данные сводной: таблица Excel, диапазон, имя книги.

use ro_calc::{Cell, CellKey, Formula, FormulaKind, Range, SheetId, Value};
use ro_i18n::Language;

use super::PivotSource;
use crate::Workbook;

impl Workbook {
    /// Где лежат данные источника вместе с заголовками.
    pub fn pivot_source(&self, source: &PivotSource) -> Option<(SheetId, Range)> {
        match source {
            PivotSource::Cells { sheet, range } => {
                self.book.sheet(*sheet).map(|_| (*sheet, *range))
            }
            PivotSource::Table(name) => {
                let Some(table) = self.book.table(name) else {
                    return self.named_area(name);
                };
                let mut range = table.range;
                range.end.row -= u32::from(table.has_totals);
                Some((table.sheet, range))
            }
            PivotSource::Model | PivotSource::Outside => None,
        }
    }

    /// Область, на которую указывает имя книги. Формула вроде СМЕЩ считается
    /// заново, поэтому источник растёт вместе с данными.
    pub fn named_area(&self, name: &str) -> Option<(SheetId, Range)> {
        let wanted = name.trim().to_lowercase();
        let mut names = self.book.names().iter();
        let own = names.find(|own| own.scope.is_none() && own.name.to_lowercase() == wanted)?;
        let name = own.name.as_str();
        let home = CellKey::new(self.first_sheet()?, Cell::new(0, 0));
        let number = |text: String| -> Option<u32> {
            let kind = FormulaKind::Dynamic;
            let formula = Formula::parse(&text, Language::English, kind, home.cell).ok()?;
            match self.book.calculate(&formula, home) {
                Value::Number(number) if number >= 1.0 => Some(number as u32),
                _ => None,
            }
        };
        let row = number(format!("=MIN(ROW(INDEX({name},1,1)))"))? - 1;
        let column = number(format!("=MIN(COLUMN(INDEX({name},1,1)))"))? - 1;
        let (rows, columns) = (
            number(format!("=ROWS({name})"))?,
            number(format!("=COLUMNS({name})"))?,
        );
        let sheet = number(format!("=SHEET({name})"))? as usize - 1;
        let sheet = self.book.sheets().get(sheet)?.id;
        let end = Cell::new(row + rows - 1, column + columns - 1);
        Some((sheet, Range::new(Cell::new(row, column), end)))
    }
}
