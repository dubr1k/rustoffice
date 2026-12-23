//! Поля значения: данные акций, географии и сущностей из формулы ENTITY.

use egui::Ui;
use ro_calc::{Rich, Value, coerce};
use ro_i18n::{Language, tr};

use super::shorten;
use crate::inspector::{grid, heading, row};

/// Длинный список полей не помещается в панель.
const LIMIT: usize = 50;

pub(super) fn show(ui: &mut Ui, language: Language, rich: &Rich) {
    let fields = rich.fields();
    if fields.is_empty() {
        return;
    }
    heading(ui, language.pick("Поля значения", "Value fields"));
    grid(ui, "value-fields", |ui| {
        for (name, value) in fields.iter().take(LIMIT) {
            row(ui, &shorten(name), &shorten(&text(value, language)));
        }
    });
    if fields.len() > LIMIT {
        let (shown, total) = (LIMIT, fields.len());
        ui.label(tr!(
            language,
            "Показано {shown} из {total}.",
            "Showing {shown} of {total}."
        ));
    }
}

fn text(value: &Value, language: Language) -> String {
    match value {
        Value::Rich(rich) => match (rich.format(), rich.plain()) {
            (Some(format), plain) => format.parsed.render(plain, language, false).text,
            (None, plain) => text(plain, language),
        },
        Value::Array(array) => {
            let (rows, columns) = (array.rows(), array.columns());
            tr!(
                language,
                "таблица {rows}×{columns}",
                "table {rows}×{columns}"
            )
        }
        other => match coerce::to_text(other, language) {
            Ok(text) => text.to_string(),
            Err(kind) => kind.code().to_owned(),
        },
    }
}
