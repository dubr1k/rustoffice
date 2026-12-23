use ro_calc::format::Color;
use ro_calc::{CalculationState, CellKey, Value};
use ro_i18n::Language;

use crate::{CellFormat, HorizontalAlign, Workbook};

/// Ячейка в том виде, в каком её видит пользователь.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownCell {
    pub text: String,
    pub color: Option<[u8; 3]>,
    pub align: HorizontalAlign,
    pub state: CalculationState,
    /// Число, которое не уместилось, заменяется решёткой, а текст обрезается.
    pub is_number: bool,
}

fn rgb(color: Color) -> [u8; 3] {
    match color {
        Color::Black => [0, 0, 0],
        Color::Blue => [0, 0, 255],
        Color::Cyan => [0, 255, 255],
        Color::Green => [0, 255, 0],
        Color::Magenta => [255, 0, 255],
        Color::Red => [255, 0, 0],
        Color::White => [255, 255, 255],
        Color::Yellow => [255, 255, 0],
        _ => [0, 0, 0],
    }
}

impl Workbook {
    pub fn shown(&self, key: CellKey, language: Language) -> ShownCell {
        self.shown_as(key, self.format(key), language)
    }

    /// То же с другим оформлением, например вместе с условным.
    pub fn shown_as(&self, key: CellKey, format: &CellFormat, language: Language) -> ShownCell {
        let view = self.book.view(key);
        let (calendar, platform) = (self.book.settings.date_1904, self.book.environment.platform);
        // Формат значения виден, пока у ячейки нет своего.
        let own = self.book.rich(key).and_then(|rich| rich.format());
        let rendered = match own.filter(|_| format.number.is_general()) {
            Some(own) => own
                .parsed
                .render_on(&view.value, language, calendar, platform),
            None => format
                .number
                .render_on(&view.value, language, calendar, platform),
        };
        let natural = match view.value {
            Value::Number(_) => HorizontalAlign::Right,
            Value::Bool(_) | Value::Error(_) => HorizontalAlign::Center,
            _ => HorizontalAlign::Left,
        };
        ShownCell {
            text: rendered.text,
            color: rendered.color.map(rgb).or(format.color),
            align: match format.horizontal {
                HorizontalAlign::General => natural,
                chosen => chosen,
            },
            state: view.state,
            is_number: matches!(view.value, Value::Number(_)),
        }
    }

    /// Формула, если её не прячет защита листа.
    pub fn visible_formula(&self, key: CellKey, language: Language) -> Option<String> {
        let formula = self.book.formula_text(key, language);
        formula.filter(|_| !self.hides_formula(key))
    }

    /// Текст для строки ввода: формула или значение без потери точности.
    pub fn edit_text(&self, key: CellKey, language: Language) -> String {
        if self.hides_formula(key) {
            return String::new();
        }
        if let Some(formula) = self.book.formula_text(key, language) {
            return formula;
        }
        let value = self.book.value(key);
        let format = self.format(key);
        match &value {
            Value::Number(number) if format.number.is_date() => {
                let code = match (*number >= 1.0, number.fract() != 0.0) {
                    (true, true) => crate::NumberFormat::DATE_TIME,
                    (true, false) => crate::NumberFormat::DATE,
                    (false, _) => crate::NumberFormat::TIME,
                };
                let format = crate::NumberFormat::new(code);
                format
                    .render_on(
                        &value,
                        language,
                        self.book.settings.date_1904,
                        self.book.environment.platform,
                    )
                    .text
            }
            Value::Number(number) if format.number.code().ends_with('%') => {
                let percent = Value::Number(ro_calc::numeric::round15(number * 100.0));
                let text = ro_calc::coerce::to_text(&percent, language);
                format!("{}%", text.unwrap_or_default())
            }
            // Текст, который иначе распознался бы как число, получает апостроф.
            Value::Text(text) => {
                let today = self.book.environment.now;
                match crate::parse_entry(text, language, today) {
                    crate::Entry::Value {
                        value: Value::Text(_),
                        ..
                    } if !text.starts_with('\'') => text.to_string(),
                    _ => format!("'{text}"),
                }
            }
            other => ro_calc::coerce::to_text(other, language)
                .map(|text| text.to_string())
                .unwrap_or_else(|kind| {
                    use ro_calc::syntax::FormulaLocale as _;
                    language.error(kind).to_owned()
                }),
        }
    }
}
