//! Правка правил проверки. Каждая записывает полный набор правил листа.

use ro_calc::{MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_i18n::Phrase;

use super::{Criterion, Message, Validation};
use crate::conditional::without;
use crate::references::parse;
use crate::{EditError, Operation, SheetsTransaction, Workbook};

const LABEL: Phrase = Phrase::new("Проверка данных", "Data validation");
const MISSING: Phrase = Phrase::new(
    "на листе нет проверки данных с таким номером",
    "the sheet has no data validation with this number",
);
const KEPT: Phrase = Phrase::new(
    "условие проверки данных в этих ячейках программа не разбирает и сохраняет без изменений",
    "RustOffice does not understand the data validation of these cells and keeps it unchanged",
);
const BAD: Phrase = Phrase::new(
    "условие проверки заполнено не полностью или с ошибкой",
    "the validation condition is incomplete or invalid",
);
const LONG_LIST: Phrase = Phrase::new(
    "перечень длиннее 255 знаков. Запишите варианты в ячейки и укажите их диапазон",
    "the list is longer than 255 characters. Put the items in cells and give their range",
);
const LONG_TEXT: Phrase = Phrase::new(
    "заголовок сообщения не длиннее 32 знаков, подсказка — 255, сообщение об ошибке — 225",
    "a message title takes up to 32 characters, a prompt 255 and an error message 225",
);
const MANY: Phrase = Phrase::new(
    "на листе слишком много проверок данных или областей",
    "the sheet has too many data validations or areas",
);

/// Пределы файла Excel.
const MAX_VALIDATIONS: usize = 65_534;
const MAX_RANGES: usize = 8192;

impl Workbook {
    pub fn validations(&self, sheet: SheetId) -> &[Validation] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.validations.as_slice())
    }

    /// Ставит правило на его области вместо прежних.
    pub fn set_validation(
        &self,
        sheet: SheetId,
        validation: Validation,
    ) -> Result<SheetsTransaction, EditError> {
        check(&validation)?;
        let mut left = cut(self.validations(sheet), &validation.ranges)?;
        left.push(validation);
        self.set_validations(sheet, left)
    }

    /// Меняет правило с этим номером вместе с его областью.
    pub fn replace_validation(
        &self,
        sheet: SheetId,
        index: usize,
        validation: Validation,
    ) -> Result<SheetsTransaction, EditError> {
        check(&validation)?;
        let mut others = self.validations(sheet).to_vec();
        own(&others, index)?;
        others.remove(index);
        let mut left = cut(&others, &validation.ranges)?;
        left.insert(index.min(left.len()), validation);
        self.set_validations(sheet, left)
    }

    pub fn remove_validation(
        &self,
        sheet: SheetId,
        index: usize,
    ) -> Result<SheetsTransaction, EditError> {
        let mut left = self.validations(sheet).to_vec();
        own(&left, index)?;
        left.remove(index);
        self.set_validations(sheet, left)
    }

    /// Снимает проверку с области. На остальных ячейках она остаётся.
    pub fn clear_validations(
        &self,
        sheet: SheetId,
        area: Range,
    ) -> Result<SheetsTransaction, EditError> {
        self.set_validations(sheet, cut(self.validations(sheet), &[area])?)
    }

    fn set_validations(
        &self,
        sheet: SheetId,
        validations: Vec<Validation>,
    ) -> Result<SheetsTransaction, EditError> {
        let has_many = |known: &Validation| known.ranges.len() > MAX_RANGES;
        if validations.len() > MAX_VALIDATIONS || validations.iter().any(has_many) {
            return Err(EditError::Rule(MANY));
        }
        let mut operations = Vec::new();
        if self.validations(sheet) != validations {
            operations.push(Operation::SetValidations { sheet, validations });
        }
        Ok(SheetsTransaction::new(LABEL, operations))
    }

    pub(crate) fn apply_validations(
        &mut self,
        sheet: SheetId,
        validations: &[Validation],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.validations;
        Ok(Operation::SetValidations {
            sheet,
            validations: std::mem::replace(known, validations.to_vec()),
        })
    }
}

fn own(known: &[Validation], index: usize) -> Result<(), EditError> {
    match known.get(index) {
        None => Err(EditError::Rule(MISSING)),
        Some(known) if known.is_foreign() => Err(EditError::Rule(KEPT)),
        Some(_) => Ok(()),
    }
}

/// Правила на ячейках вне этих областей.
fn cut(known: &[Validation], areas: &[Range]) -> Result<Vec<Validation>, EditError> {
    let mut output = Vec::with_capacity(known.len());
    for validation in known {
        if !areas.iter().any(|area| validation.touches(*area)) {
            output.push(validation.clone());
            continue;
        }
        if validation.is_foreign() {
            return Err(EditError::Rule(KEPT));
        }
        let mut left = validation.ranges.clone();
        for area in areas {
            left = left.iter().flat_map(|part| without(*part, *area)).collect();
        }
        if !left.is_empty() {
            output.push(validation.clone().on(left));
        }
    }
    Ok(output)
}

fn check(validation: &Validation) -> Result<(), EditError> {
    let is_inside = |range: &Range| range.end.row < MAX_ROWS && range.end.column < MAX_COLUMNS;
    if validation.ranges.is_empty() || !validation.ranges.iter().all(is_inside) {
        return Err(EditError::Book(ro_calc::BookError::OutOfSheet));
    }
    match &validation.criterion {
        Criterion::Foreign(_) => return Err(EditError::Rule(KEPT)),
        Criterion::Limits {
            comparison, second, ..
        } if comparison.is_pair() != second.is_some() => return Err(EditError::Rule(BAD)),
        // Кавычки по краям в предел не входят.
        Criterion::List { source, .. }
            if source.starts_with('"') && source.encode_utf16().count() > 257 =>
        {
            return Err(EditError::Rule(LONG_LIST));
        }
        _ => {}
    }
    let is_readable = |text: &String| !text.is_empty() && parse(text).is_some();
    if !validation.criterion.formulas().into_iter().all(is_readable) {
        return Err(EditError::Rule(BAD));
    }
    let fits = |message: &Message, limit: usize| {
        let is_plain = |text: &str| !text.chars().any(|c| c.is_control() && c != '\n');
        message.title.encode_utf16().count() <= 32
            && message.text.encode_utf16().count() <= limit
            && is_plain(&message.title)
            && is_plain(&message.text)
    };
    if !fits(&validation.prompt, 255) || !fits(&validation.alert, 225) {
        return Err(EditError::Rule(LONG_TEXT));
    }
    Ok(())
}
