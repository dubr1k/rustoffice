//! Листы книги таблицами в тексте, по файлу на лист.

use ro_calc::SheetId;
use ro_i18n::{Language, Phrase};
use ro_sheets::{SheetVisibility, Workbook};

use crate::{ExportError, Exported, Outcome, PageChoice};

const FORMULAS: Phrase = Phrase::new(
    "Вместо формул записаны их значения",
    "Formulas are written as their values",
);
const PLAIN: Phrase = Phrase::new(
    "Записаны только значения ячеек: оформления, рисунков и диаграмм в таком файле нет",
    "Only cell values are written: such a file has no formatting, pictures or charts",
);

/// Без выбора берутся видимые листы с данными. Номера — по порядку листов.
fn sheets(
    workbook: &Workbook,
    choice: Option<&PageChoice>,
) -> Result<Vec<(usize, SheetId)>, ExportError> {
    let layouts = &workbook.layouts;
    if let Some(choice) = choice {
        let numbers = choice.of(layouts.len())?.into_iter();
        return Ok(numbers
            .map(|index| (index + 1, layouts[index].id))
            .collect());
    }
    let has_data = |id: SheetId| {
        let sheet = workbook.book.sheet(id);
        sheet.is_some_and(|sheet| !sheet.is_empty())
    };
    let known = layouts.iter().enumerate();
    let known: Vec<_> = known
        .filter(|(_, layout)| layout.visibility == SheetVisibility::Visible && has_data(layout.id))
        .map(|(index, layout)| (index + 1, layout.id))
        .collect();
    match (known.is_empty(), workbook.first_sheet()) {
        (true, Some(first)) => Ok(vec![(1, first)]),
        (true, None) => Err(ExportError::Empty),
        (false, _) => Ok(known),
    }
}

pub(crate) fn files(
    workbook: &Workbook,
    delimiter: char,
    choice: Option<&PageChoice>,
    language: Language,
) -> Result<Outcome, ExportError> {
    let mut outcome = Outcome {
        notes: vec![PLAIN],
        ..Outcome::default()
    };
    for (number, sheet) in sheets(workbook, choice)? {
        let written = ro_delimited::write(workbook, sheet, delimiter, language)
            .map_err(ExportError::Table)?;
        if written.has_formulas && !outcome.notes.contains(&FORMULAS) {
            outcome.notes.push(FORMULAS);
        }
        outcome.files.push(Exported {
            page: Some(number),
            bytes: written.bytes,
        });
    }
    Ok(outcome)
}

/// Разделитель, который ждёт Excel: в русской записи запятая занята дробной
/// частью числа.
pub(crate) fn delimiter(language: Language) -> char {
    match language {
        Language::Russian => ';',
        Language::English => ',',
    }
}
