//! Стили документа: заголовки шаблона, цитата и код.

use ro_i18n::Language;
use ro_writer::{
    Document, LineSpacing, Operation, ParagraphFormat, Style, StyleKind, StyleLook, TextFormat,
};

/// Шрифт кода. Он есть вместе с Word на всех системах.
pub(super) const MONO: &str = "Consolas";

pub(super) struct Looks {
    headings: Vec<Option<String>>,
    parent: Option<String>,
    code: Style,
    has_code: bool,
    has_quote: bool,
    /// Место новых стилей.
    index: usize,
}

impl Looks {
    pub fn new(document: &Document, language: Language) -> Self {
        let heading = |level: u8| {
            let mut styles = document.styles.iter();
            let style = styles.find(|style| style.heading == Some(level));
            style.map(|style| style.id.clone())
        };
        let name = language.pick("Код", "Code");
        let code = document.new_style(name, StyleKind::Paragraph, None);
        Self {
            headings: (1..=6).map(heading).collect(),
            parent: document.default_style.clone(),
            code: code.unwrap_or_default(),
            has_code: false,
            has_quote: false,
            index: document.styles.len(),
        }
    }

    pub fn heading(&self, level: u8) -> Option<String> {
        let index = usize::from(level.clamp(1, 6)) - 1;
        self.headings.get(index).cloned().flatten()
    }

    /// Стиль блока кода. В документ он попадает, когда понадобился.
    pub fn code(&mut self, operations: &mut Vec<Operation>) -> String {
        if !self.has_code {
            self.has_code = true;
            self.code.own = StyleLook {
                text: TextFormat {
                    font: Some(MONO.to_owned()),
                    half_points: Some(20),
                    ..TextFormat::default()
                },
                paragraph: ParagraphFormat {
                    line: Some(LineSpacing::Multiple(240)),
                    ..ParagraphFormat::default()
                },
                ..StyleLook::default()
            };
            self.put(self.code.clone(), operations);
        }
        self.code.id.clone()
    }

    /// Встроенный стиль Word, поэтому его имя английское.
    pub fn quote(&mut self, operations: &mut Vec<Operation>) -> String {
        const NAME: &str = "Quote";
        if !self.has_quote {
            self.has_quote = true;
            let style = Style {
                id: NAME.to_owned(),
                name: NAME.to_owned(),
                parent: self.parent.clone(),
                own: StyleLook {
                    text: TextFormat {
                        italic: Some(true),
                        color: Some([0x40; 3]),
                        ..TextFormat::default()
                    },
                    ..StyleLook::default()
                },
                is_new: true,
                ..Style::default()
            };
            self.put(style, operations);
        }
        NAME.to_owned()
    }

    fn put(&mut self, style: Style, operations: &mut Vec<Operation>) {
        operations.push(Operation::PutStyle {
            index: self.index,
            id: style.id.clone(),
            style: Some(Box::new(style)),
        });
        self.index += 1;
    }
}
