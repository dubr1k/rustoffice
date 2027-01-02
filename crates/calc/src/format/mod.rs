//! Числовые форматы ячеек: разбор кода и показ значения.

mod date;
mod number;
mod parse;

pub use parse::{Color, FormatCode};

use ro_i18n::Language;

use crate::TextPlatform;
use crate::syntax::FormulaLocale;
use crate::value::Value;
use parse::{Section, Token};

/// Готовый текст ячейки и цвет, заданный форматом.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rendered {
    pub text: String,
    pub color: Option<Color>,
}

impl FormatCode {
    /// Показывает значение. Дата, которую нельзя изобразить, заполняется `#`.
    pub fn render(&self, value: &Value, language: Language, date_1904: bool) -> Rendered {
        self.render_on(value, language, date_1904, TextPlatform::default())
    }

    /// Использует тот же профиль, что и текстовые функции книги.
    pub fn render_on(
        &self,
        value: &Value,
        language: Language,
        date_1904: bool,
        platform: TextPlatform,
    ) -> Rendered {
        match value {
            Value::Number(number) => self.render_number(*number, language, date_1904, platform),
            Value::Text(text) => self.render_text(text),
            Value::Bool(flag) => plain(language.boolean(*flag)),
            Value::Error(kind) => plain(language.error(*kind)),
            Value::Array(array) if !array.is_empty() => {
                self.render_on(array.get(0, 0), language, date_1904, platform)
            }
            _ => Rendered::default(),
        }
    }

    fn render_number(
        &self,
        value: f64,
        language: Language,
        date_1904: bool,
        platform: TextPlatform,
    ) -> Rendered {
        let (section, shown) = self.section_for(value);
        let Some(section) = section else {
            return plain(&"#".repeat(8));
        };
        let text = if section.is_date() {
            date::render(section, value, shown, language, date_1904, platform)
        } else {
            // Код языка, например в `[$₽-419]`, разделители чисел не меняет:
            // Excel берёт их из настроек системы.
            Some(number::render(
                section,
                shown,
                language,
                platform.group_mark(language),
            ))
        };
        Rendered {
            text: text.unwrap_or_else(|| "#".repeat(8)),
            color: section.color,
        }
    }

    fn render_text(&self, text: &str) -> Rendered {
        let Some(section) = self.text_section() else {
            return plain(text);
        };
        let mut output = String::new();
        for token in &section.tokens {
            match token {
                Token::Text | Token::General => output.push_str(text),
                Token::Literal(literal) => output.push_str(literal),
                Token::Skip(_) => output.push(' '),
                _ => {}
            }
        }
        Rendered {
            text: output,
            color: section.color,
        }
    }

    /// Есть ли в формате раздел для этого числа. У `[<10]0` его нет для 10.
    pub(crate) fn covers(&self, value: f64) -> bool {
        self.section_for(value).0.is_some()
    }

    /// Формат показывает дату или время.
    pub fn is_date(&self) -> bool {
        self.sections.first().is_some_and(Section::is_date)
    }
}

fn plain(text: &str) -> Rendered {
    Rendered {
        text: text.to_owned(),
        color: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(code: &str, value: f64, language: Language) -> String {
        FormatCode::parse(code, Language::English)
            .render(&Value::Number(value), language, false)
            .text
    }

    fn en(code: &str, value: f64) -> String {
        show(code, value, Language::English)
    }

    #[test]
    fn numbers() {
        for (code, value, text) in [
            ("General", 1234.5, "1234.5"),
            ("General", 1.0 / 3.0, "0.333333333"),
            ("General", 1234567.891, "1234567.891"),
            ("General", 123456789012.0, "1.23457E+11"),
            ("General", 0.00001234, "0.00001234"),
            ("General", 0.0000001234, "1.234E-07"),
            ("0", 2.5, "3"),
            ("0.00", 1234.567, "1234.57"),
            ("#,##0.00", 1234567.891, "1,234,567.89"),
            ("#,##0", -1234.0, "-1,234"),
            ("0%", 0.285, "29%"),
            ("0.0%", 0.2855, "28.6%"),
            ("0.00E+00", 12200000.0, "1.22E+07"),
            ("##0.0E+0", 12345.0, "12.3E+3"),
            ("# ?/?", 1.25, "1 1/4"),
            ("# ??/??", 0.333, "  1/3 "),
            ("# ?/?", 0.0, "0    "),
            ("# ?/?", 0.0001, "0    "),
            ("?/8", 0.5, "4/8"),
            ("00000", 42.0, "00042"),
            ("000-00-0000", 123456789.0, "123-45-6789"),
            ("(###) ###-####", 4255550123.0, "(425) 555-0123"),
            ("0.0,", 12345.0, "12.3"),
            ("#,##0,,\" M\"", 12345678.0, "12 M"),
            ("#.##", 0.5, ".5"),
            ("#", 0.0, ""),
            ("0.###", 2.0, "2."),
            ("\"$\"#,##0.00", 9.5, "$9.50"),
            ("$#,##0.00;($#,##0.00)", -9.5, "($9.50)"),
            ("0;-0;\"zero\"", 0.0, "zero"),
            ("[<100]0;[>=100]\"big\"", 250.0, "big"),
            ("0\" шт.\"", 3.0, "3 шт."),
            ("-0", -5.0, "--5"),
        ] {
            assert_eq!(en(code, value), text, "{code} {value}");
        }
        assert_eq!(show("#,##0.00", 1234.5, Language::Russian), "1\u{A0}234,50");
        assert_eq!(show("General", 0.5, Language::Russian), "0,5");
        assert_eq!(en("#,##0.00 [$₽-419]", 1234.5), "1,234.50 ₽");
        assert_eq!(
            show("[$$-409]#,##0.00", 1234.5, Language::Russian),
            "$1\u{A0}234,50"
        );
    }

    #[test]
    fn dates() {
        let moment = 46375.0 + 13.0 / 24.0 + 5.0 / 1440.0 + 7.25 / 86400.0;
        for (code, text) in [
            ("m/d/yy", "12/19/26"),
            ("yyyy-mm-dd hh:mm:ss", "2026-12-19 13:05:07"),
            ("h:mm AM/PM", "1:05 PM"),
            ("dddd, mmmm d", "Saturday, December 19"),
            ("ddd mmm", "Sat Dec"),
            ("mm:ss.00", "05:07.25"),
            ("[h]:mm", "1113013:05"),
            ("mmmmm", "D"),
        ] {
            assert_eq!(en(code, moment), text, "{code}");
        }
        assert_eq!(
            show("dddd, d mmmm yyyy", moment, Language::Russian),
            "суббота, 19 Декабрь 2026"
        );
        assert_eq!(
            show("[$-FC19]d mmmm yyyy \"г.\"", moment, Language::English),
            "19 декабря 2026 г."
        );
        assert_eq!(en("yyyy", -1.0), "########");
    }

    #[test]
    fn localized_codes() {
        let code = FormatCode::parse("ДД.ММ.ГГГГ чч:мм", Language::Russian);
        let value = Value::Number(46375.5);
        assert_eq!(
            code.render(&value, Language::Russian, false).text,
            "19.12.2026 12:00"
        );
        let code = FormatCode::parse("# ##0,00 ₽", Language::Russian);
        let value = Value::Number(1234.5);
        assert_eq!(
            code.render(&value, Language::Russian, false).text,
            "1\u{A0}234,50 ₽"
        );
        let code = FormatCode::parse("[Красный]0", Language::Russian);
        assert_eq!(
            code.render(&value, Language::Russian, false).color,
            Some(Color::Red)
        );
    }

    #[test]
    fn text_section() {
        let code = FormatCode::parse("0;0;0;\"<\"@\">\"", Language::English);
        assert_eq!(
            code.render(&Value::from("a"), Language::English, false)
                .text,
            "<a>"
        );
        let code = FormatCode::parse("0.00", Language::English);
        assert_eq!(
            code.render(&Value::from("a"), Language::English, false)
                .text,
            "a"
        );
    }
}
