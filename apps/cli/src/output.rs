//! Вывод ответа: JSON для программ, текст для людей.

mod text;

use std::io::Write;

use ro_agent_access::contract::{ErrorReport, ItemResult};
use ro_agent_access::{Failure, Response};
use ro_arguments::Arguments;
use ro_i18n::Language;
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    /// Каждая запись в своей строке.
    Lines,
}

impl Format {
    pub fn of(arguments: &Arguments) -> Self {
        if arguments.has("jsonl") {
            Self::Lines
        } else if arguments.has("json") {
            Self::Json
        } else {
            Self::Text
        }
    }
}

pub struct Output {
    format: Format,
    pub language: Language,
    quiet: bool,
}

impl Output {
    pub fn new(format: Format, language: Language, quiet: bool) -> Self {
        Self {
            format,
            language,
            quiet,
        }
    }

    pub fn progress(&self, done: usize, total: usize, name: &str) {
        if !self.quiet && total > 1 {
            let _ = writeln!(std::io::stderr(), "[{}/{total}] {name}", done + 1);
        }
    }

    /// Закрытый приёмник, например `head`, не считается ошибкой.
    pub fn text(&self, text: &str) {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush());
    }

    fn json(&self, value: &impl serde::Serialize) {
        let text = match self.format {
            Format::Lines => serde_json::to_string(value),
            _ => serde_json::to_string_pretty(value),
        };
        self.text(&(text.unwrap_or_default() + "\n"));
    }

    /// Задание пакета печатается сразу, как только закончено.
    pub fn item(&self, item: &ItemResult) {
        if self.format == Format::Lines {
            self.json(item);
        }
    }

    pub fn response(&self, response: &Response) {
        match (self.format, response) {
            (Format::Lines, Response::Batch(_)) => {}
            // Предел read и search учитывает компактный JSON и перевод строки.
            (Format::Json, Response::Read(_) | Response::Search(_)) => {
                self.text(&(serde_json::to_string(response).unwrap_or_default() + "\n"));
            }
            (Format::Json | Format::Lines, _) => self.json(response),
            (Format::Text, _) => self.text(&text::render(response, self.language)),
        }
    }

    /// При объединении потоков достаточно ошибки внутри JSON.
    /// В текстовом режиме stderr остаётся единственным сообщением об ошибке.
    pub fn failure(&self, failure: &Failure) {
        let report = ErrorReport::new(failure, self.language);
        if !self.quiet || self.format == Format::Text {
            let _ = writeln!(std::io::stderr(), "rustoffice: {}", report.message);
        }
        if self.format != Format::Text {
            self.json(&json!({"error": report}));
        }
    }
}
