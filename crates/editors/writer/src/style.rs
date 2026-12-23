//! Стили документа. Каждый помнит собственные свойства и образец, а итоговый
//! вид модель считает сама, поэтому правка образца меняет все производные.

mod edit;

use std::borrow::Cow;
use std::collections::HashMap;

pub use edit::{StyleChange, StyleEdit};
use ro_i18n::Language;

use crate::{Document, EditError, Operation, ParagraphFormat, TextFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum StyleKind {
    #[default]
    Paragraph,
    Character,
}

/// Свойства, которые стиль задаёт сам или получает от образца.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StyleLook {
    pub text: TextFormat,
    pub paragraph: ParagraphFormat,
    pub heading: Option<u8>,
    /// Список `0` отменяет список образца.
    pub list: Option<(String, u8)>,
}

impl StyleLook {
    fn over(&self, base: &Self) -> Self {
        Self {
            text: self.text.over(&base.text),
            paragraph: self.paragraph.over(&base.paragraph),
            heading: self.heading.or(base.heading),
            list: self.list.clone().or_else(|| base.list.clone()),
        }
    }
}

/// Стиль с уже разрешённым наследованием.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Style {
    pub id: String,
    /// Имя из файла. Встроенные стили Word записывает по-английски.
    pub name: String,
    pub kind: StyleKind,
    /// Уровень заголовка от 1 до 9.
    pub heading: Option<u8>,
    pub text: TextFormat,
    pub paragraph: ParagraphFormat,
    /// Список и уровень, которые стиль назначает абзацу.
    pub list: Option<(String, u8)>,
    /// То, что записано в самом стиле, без образца и общих умолчаний.
    pub own: StyleLook,
    /// Образец, на котором основан стиль.
    pub parent: Option<String>,
    /// Стиль абзаца, который появится после Enter в конце этого.
    pub next: Option<String>,
    /// Стиль создал автор документа. Встроенные не переименовываются.
    pub is_custom: bool,
    /// Стиль нужен частям файла, которых модель не показывает.
    pub is_shared: bool,
    /// Стиля ещё нет в исходном файле.
    pub is_new: bool,
}

const BUILT_IN: &[(&str, &str, &str)] = &[
    ("normal", "Обычный", "Normal"),
    ("title", "Название", "Title"),
    ("subtitle", "Подзаголовок", "Subtitle"),
    ("list paragraph", "Абзац списка", "List Paragraph"),
    ("caption", "Название объекта", "Caption"),
    ("quote", "Цитата", "Quote"),
    ("header", "Верхний колонтитул", "Header"),
    ("footer", "Нижний колонтитул", "Footer"),
    ("footnote text", "Текст сноски", "Footnote Text"),
    ("footnote reference", "Знак сноски", "Footnote Reference"),
    ("hyperlink", "Гиперссылка", "Hyperlink"),
    ("body text", "Основной текст", "Body Text"),
    ("list", "Список", "List"),
    ("list bullet", "Маркированный список", "List Bullet"),
    ("list number", "Нумерованный список", "List Number"),
    ("toc heading", "Заголовок оглавления", "TOC Heading"),
    ("intense quote", "Выделенная цитата", "Intense Quote"),
    ("annotation text", "Текст примечания", "Comment Text"),
    ("balloon text", "Текст выноски", "Balloon Text"),
    ("plain text", "Текст", "Plain Text"),
    ("index heading", "Указатель", "Index Heading"),
    ("strong", "Строгий", "Strong"),
    ("emphasis", "Выделение", "Emphasis"),
    ("no spacing", "Без интервала", "No Spacing"),
    ("table grid", "Сетка таблицы", "Table Grid"),
];

const HEADING: (&str, &str) = ("Заголовок", "Heading");
const CONTENTS: (&str, &str) = ("Оглавление", "TOC");

impl Style {
    /// Имя для пользователя. Встроенные стили переводятся, собственные нет.
    pub fn display_name(&self, language: Language) -> Cow<'_, str> {
        let lower = self.name.to_lowercase();
        let numbered = [("heading ", HEADING), ("toc ", CONTENTS)];
        for (prefix, (russian, english)) in numbered {
            let level = lower.strip_prefix(prefix).filter(|rest| *rest != "heading");
            if let Some(level) = level {
                return Cow::Owned(format!("{} {level}", language.pick(russian, english)));
            }
        }
        match BUILT_IN.iter().find(|(name, ..)| *name == lower) {
            Some((_, russian, english)) => Cow::Borrowed(language.pick(russian, english)),
            None => Cow::Borrowed(&self.name),
        }
    }

    /// Уровень заголовка по имени встроенного стиля.
    pub fn heading_of_name(name: &str) -> Option<u8> {
        let lower = name.to_lowercase();
        let level = lower.strip_prefix("heading ")?.parse::<u8>().ok();
        level.filter(|level| (1..=9).contains(level))
    }

    /// Уровень по имени, как его видит человек или пишет Word: «Заголовок 1»,
    /// `Heading 1`, `Heading1`.
    pub fn heading_of_any_name(name: &str) -> Option<u8> {
        let lower = name.to_lowercase();
        let rest = [HEADING.0, HEADING.1]
            .iter()
            .find_map(|prefix| lower.strip_prefix(&prefix.to_lowercase()))?;
        let level = rest.trim().parse::<u8>().ok();
        level.filter(|level| (1..=9).contains(level))
    }

    /// Имя заголовка для пользователя.
    pub fn heading_name(level: u8, language: Language) -> String {
        format!("{} {level}", language.pick(HEADING.0, HEADING.1))
    }

    /// Занято ли имя встроенным стилем на любом из языков.
    fn is_built_in(name: &str) -> bool {
        let lower = name.to_lowercase();
        let same = |other: &str| other.to_lowercase() == lower;
        let is_numbered = |(russian, english): (&str, &str)| {
            [russian, english].into_iter().any(|prefix| {
                let rest = lower.strip_prefix(&prefix.to_lowercase());
                rest.is_some_and(|rest| rest.trim().parse::<u8>().is_ok())
            })
        };
        is_numbered(HEADING)
            || is_numbered(CONTENTS)
            || BUILT_IN
                .iter()
                .any(|(name, russian, english)| same(name) || same(russian) || same(english))
    }
}

/// Считает итоговый вид стилей. `base` — общие умолчания документа.
pub fn resolve_styles(styles: &mut [Style], base: &StyleLook) {
    let index: HashMap<&str, usize> = styles
        .iter()
        .enumerate()
        .rev()
        .map(|(at, style)| (style.id.as_str(), at))
        .collect();
    let looks: Vec<StyleLook> = styles
        .iter()
        .map(|style| {
            let mut look = style.own.clone();
            let mut parent = style.parent.as_deref();
            // Ограничение защищает от стилей, которые ссылаются друг на друга
            // по кругу.
            for _ in 0..32 {
                let Some(next) = parent.and_then(|id| index.get(id)) else {
                    break;
                };
                look = look.over(&styles[*next].own);
                parent = styles[*next].parent.as_deref();
            }
            if style.kind == StyleKind::Paragraph {
                look.text = look.text.over(&base.text);
                look.paragraph = look.paragraph.over(&base.paragraph);
            }
            look.list = look.list.filter(|(list, _)| list != "0");
            look
        })
        .collect();
    for (style, look) in styles.iter_mut().zip(looks) {
        style.heading = look.heading;
        style.text = look.text;
        style.paragraph = look.paragraph;
        style.list = look.list;
    }
}

impl Document {
    /// Заменяет, добавляет или убирает стиль и пересчитывает производные.
    pub(crate) fn put_style(
        &mut self,
        index: usize,
        id: &str,
        style: Option<&Style>,
    ) -> Result<Operation, EditError> {
        let known = self.styles.iter().position(|style| style.id == id);
        if let Some((list, level)) = style.and_then(|style| style.own.list.as_ref())
            && list != "0"
            && self.numbering.level(list, *level).is_none()
        {
            return Err(EditError::NoList);
        }
        let (index, previous) = match (known, style) {
            (Some(at), Some(style)) => {
                let previous = std::mem::replace(&mut self.styles[at], style.clone());
                (at, Some(previous))
            }
            (Some(_), None) if self.uses_style(id) => {
                return Err(EditError::Structure(edit::IN_USE));
            }
            (Some(at), None) => (at, Some(self.styles.remove(at))),
            (None, Some(style)) => {
                let at = index.min(self.styles.len());
                self.styles.insert(at, style.clone());
                (at, None)
            }
            (None, None) => return Err(EditError::UnknownStyle(id.to_owned())),
        };
        resolve_styles(&mut self.styles, &self.style_base);
        Ok(Operation::PutStyle {
            index,
            id: id.to_owned(),
            style: previous.map(Box::new),
        })
    }

    fn uses_style(&self, id: &str) -> bool {
        let is_same = |other: &Option<String>| other.as_deref() == Some(id);
        is_same(&self.default_style)
            || self.styles.iter().any(|style| is_same(&style.parent))
            || self
                .paragraphs()
                .iter()
                .chain(self.hidden_paragraphs())
                .any(|paragraph| {
                    is_same(&paragraph.style)
                        || paragraph
                            .content
                            .runs()
                            .iter()
                            .any(|run| is_same(&run.format.style))
                })
    }

    /// Стиль абзаца, который продолжит указанный после Enter.
    pub(crate) fn style_after(&self, style: Option<&str>) -> Option<String> {
        let known = style
            .or(self.default_style.as_deref())
            .and_then(|id| self.style(id));
        let next = known.and_then(|style| style.next.as_deref());
        let next = next.filter(|next| self.style(next).is_some());
        match (next, known.and_then(|style| style.heading)) {
            (Some(next), _) if Some(next) == self.default_style.as_deref() => None,
            (Some(next), _) => Some(next.to_owned()),
            // Абзац после заголовка продолжается обычным текстом.
            (None, Some(_)) => None,
            (None, None) => style.map(str::to_owned),
        }
    }
}

/// Вид заголовка, которого в документе ещё нет.
pub(crate) fn heading_look(level: u8) -> StyleLook {
    let half_points = match level {
        1 => 36,
        2 => 30,
        3 => 26,
        _ => 24,
    };
    StyleLook {
        heading: Some(level),
        text: TextFormat {
            bold: Some(true),
            half_points: Some(half_points),
            ..TextFormat::default()
        },
        paragraph: ParagraphFormat {
            space_before: Some(240),
            space_after: Some(120),
            keep_with_next: Some(true),
            ..ParagraphFormat::default()
        },
        list: None,
    }
}

pub(crate) fn default_styles() -> Vec<Style> {
    let heading = |level: u8| Style {
        id: format!("Heading{level}"),
        name: format!("heading {level}"),
        own: heading_look(level),
        ..Style::default()
    };
    let normal = Style {
        id: "Normal".into(),
        name: "Normal".into(),
        own: StyleLook {
            text: TextFormat {
                half_points: Some(24),
                ..TextFormat::default()
            },
            paragraph: ParagraphFormat {
                space_after: Some(160),
                line: Some(crate::LineSpacing::Multiple(259)),
                ..ParagraphFormat::default()
            },
            ..StyleLook::default()
        },
        ..Style::default()
    };
    let mut styles = vec![normal, heading(1), heading(2), heading(3)];
    resolve_styles(&mut styles, &StyleLook::default());
    styles
}
