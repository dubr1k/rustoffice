//! Заполнение формы.

use ro_i18n::Phrase;

use crate::{Document, EditError, FieldId, Operation, PdfTransaction};

impl Document {
    /// Записывает значение поля. Пустой список очищает его.
    pub fn fill_field(&self, id: FieldId, value: Vec<String>) -> Result<PdfTransaction, EditError> {
        let field = self.field(id).ok_or(EditError::UnknownField(id))?;
        let value = field.accept(value)?;
        let steps = match value == field.value {
            true => Vec::new(),
            false => vec![Operation::SetField { id, value }],
        };
        let label = Phrase::new("Заполнение формы", "Fill in form");
        Ok(PdfTransaction::new(label, steps))
    }
}
