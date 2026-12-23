//! Места документа, на которые ссылается ответ. Модель пишет адреса в
//! квадратных скобках, а окно превращает известные в ссылки.

use ro_ai_context::Context;
use ro_documents::DocumentKind;
use ro_i18n::{Language, tr};

/// Кусок ответа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mention {
    Text(String),
    /// Адрес из фрагмента и его имя для человека.
    Place {
        at: String,
        label: String,
    },
}

/// Ответ со ссылками.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// Строки ответа.
    pub lines: Vec<Vec<Mention>>,
    /// Адреса, которых во фрагменте нет: модель их выдумала.
    pub unknown: Vec<String>,
}

impl Answer {
    pub fn read(context: &Context, text: &str, language: Language) -> Self {
        let mut output = Self::default();
        for line in text.lines() {
            let line = output.line(context, line, language);
            output.lines.push(line);
        }
        output
    }

    pub fn has_places(&self) -> bool {
        let mut pieces = self.lines.iter().flatten();
        pieces.any(|piece| matches!(piece, Mention::Place { .. }))
    }

    fn line(&mut self, context: &Context, line: &str, language: Language) -> Vec<Mention> {
        let mut output = Vec::new();
        let mut text = String::new();
        let mut rest = line;
        while let Some(start) = rest.find('[') {
            let Some(length) = rest[start..].find(']') else {
                break;
            };
            let inner = &rest[start + 1..start + length];
            let known = inner.split([',', ';']).map(str::trim);
            let known: Vec<&str> = known.filter(|at| !at.is_empty()).collect();
            let is_place = |at: &&str| is_known(context, at);
            text.push_str(&rest[..start]);
            rest = &rest[start + length + 1..];
            if known.is_empty() || !known.iter().all(is_place) {
                let lost = known.iter().filter(|at| !is_place(at));
                let lost = lost.filter(|at| is_address(context.kind, at));
                self.unknown.extend(lost.map(|at| (*at).to_owned()));
                text.push('[');
                text.push_str(inner);
                text.push(']');
                continue;
            }
            for at in known {
                if !text.is_empty() {
                    output.push(Mention::Text(std::mem::take(&mut text)));
                }
                output.push(Mention::Place {
                    at: at.to_owned(),
                    label: label(context, at, language),
                });
            }
        }
        text.push_str(rest);
        if !text.is_empty() {
            output.push(Mention::Text(text));
        }
        output
    }
}

fn is_known(context: &Context, at: &str) -> bool {
    let on_page = |known: &str| {
        let page = known.split_once('/').map_or(known, |(page, _)| page);
        context.kind == DocumentKind::Pdf && page == at
    };
    context.scope.iter().any(|known| known == at)
        || context
            .parts
            .iter()
            .any(|part| part.at == at || on_page(&part.at))
}

/// Похоже ли это на адрес, а не на обычный текст в скобках.
fn is_address(kind: DocumentKind, text: &str) -> bool {
    match kind {
        DocumentKind::Pdf => {
            let (page, part) = text.split_once('/').unwrap_or((text, "1"));
            let part = part.trim_start_matches(['w', 'i', 'l']);
            [page, part].iter().all(|own| own.parse::<u32>().is_ok())
        }
        DocumentKind::Sheets => {
            text.contains('!') && text.ends_with(|last: char| last.is_ascii_digit())
        }
        _ => false,
    }
}

/// Имя места: страница, ячейка, номер строки или начало текста.
fn label(context: &Context, at: &str, language: Language) -> String {
    const LONGEST: usize = 24;
    match context.kind {
        DocumentKind::Pdf => {
            let page = at.split_once('/').map_or(at, |(page, _)| page);
            tr!(language, "с. {page}", "p. {page}")
        }
        DocumentKind::Markdown | DocumentKind::Latex => tr!(language, "строка {at}", "line {at}"),
        DocumentKind::Sheets => at.to_owned(),
        DocumentKind::Writer | DocumentKind::Slides => {
            let part = context.parts.iter().find(|part| part.at == at);
            let text = part.map(|part| part.text.trim()).unwrap_or_default();
            let mut start: String = text.chars().take(LONGEST).collect();
            if start.len() < text.len() {
                start.push('…');
            }
            match start.is_empty() {
                true => language.pick("здесь", "here").to_owned(),
                false => tr!(language, "«{start}»", "“{start}”"),
            }
        }
    }
}
