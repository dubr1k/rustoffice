use std::sync::Arc;

use ro_comments::CommentId;

/// Прямое оформление символов. `None` означает «взять из стиля».
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextFormat {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// Кегль в половинах пункта, как в OOXML.
    pub half_points: Option<u16>,
    pub color: Option<[u8; 3]>,
    /// Маркер или заливка под текстом.
    pub fill: Option<Fill>,
    pub font: Option<String>,
    /// Символьный стиль по идентификатору.
    pub style: Option<String>,
    /// Исправление, которому принадлежит текст.
    pub revision: Option<RevisionMark>,
    pub link: Option<Link>,
    /// Обсуждения этого текста по возрастанию номеров.
    pub comments: Vec<CommentId>,
    /// Закладки этого текста по алфавиту.
    pub bookmarks: Vec<Arc<str>>,
    /// Элемент управления, в котором стоит текст.
    pub control: Option<Arc<crate::Control>>,
}

impl TextFormat {
    /// Накладывает оформление на базовое: заданные здесь свойства важнее.
    pub fn over(&self, base: &TextFormat) -> TextFormat {
        TextFormat {
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            underline: self.underline.or(base.underline),
            strike: self.strike.or(base.strike),
            half_points: self.half_points.or(base.half_points),
            color: self.color.or(base.color),
            fill: self.fill.or(base.fill),
            font: self.font.clone().or_else(|| base.font.clone()),
            style: self.style.clone().or_else(|| base.style.clone()),
            revision: self.revision.clone().or_else(|| base.revision.clone()),
            link: self.link.clone().or_else(|| base.link.clone()),
            comments: self.comments.clone(),
            bookmarks: self.bookmarks.clone(),
            control: self.control.clone(),
        }
    }
}

/// Цвет под текстом. `None` отменяет цвет, который задаёт стиль.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Fill {
    None,
    Color([u8; 3]),
}

impl Fill {
    pub fn color(self) -> Option<[u8; 3]> {
        match self {
            Self::None => None,
            Self::Color(color) => Some(color),
        }
    }
}

/// Линии вокруг абзаца: сверху, слева, снизу и справа. Второе значение —
/// расстояние до текста в пунктах.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ParagraphEdges(pub [Option<(crate::BorderStyle, u8)>; 4]);

/// Гиперссылка. Открывается только по явному действию пользователя.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    /// Адрес или `#закладка`.
    pub target: String,
    /// Номер ссылки в исходном файле. У новых ссылок его нет.
    pub origin: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum RevisionKind {
    Inserted,
    Deleted,
}

/// Исправление рецензента.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RevisionMark {
    pub id: String,
    pub kind: RevisionKind,
    pub author: String,
    /// Время в записи `xsd:dateTime`. В чужом файле его может не быть.
    pub created: String,
    /// Чужая вставка, которую удалили этим исправлением.
    pub beneath: Option<Box<RevisionMark>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Alignment {
    #[default]
    Start,
    Center,
    End,
    Justify,
}

/// Интервал в долях одинарного (240) или в двадцатых долях пункта.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineSpacing {
    Multiple(i32),
    Exact(i32),
    AtLeast(i32),
}

/// Правило размещения абзаца на странице.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PageRule {
    KeepNext,
    KeepLines,
    BreakBefore,
    WidowControl,
}

impl PageRule {
    pub fn enabled(self, format: &ParagraphFormat) -> bool {
        match self {
            Self::KeepNext => format.keep_with_next.unwrap_or(false),
            Self::KeepLines => format.keep_lines.unwrap_or(false),
            Self::BreakBefore => format.page_break_before.unwrap_or(false),
            Self::WidowControl => format.widow_control.unwrap_or(true),
        }
    }

    pub(crate) fn slot(self, format: &mut ParagraphFormat) -> &mut Option<bool> {
        match self {
            Self::KeepNext => &mut format.keep_with_next,
            Self::KeepLines => &mut format.keep_lines,
            Self::BreakBefore => &mut format.page_break_before,
            Self::WidowControl => &mut format.widow_control,
        }
    }
}

/// Оформление абзаца. Расстояния в двадцатых долях пункта, как в OOXML.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ParagraphFormat {
    pub alignment: Option<Alignment>,
    pub space_before: Option<i32>,
    pub space_after: Option<i32>,
    pub indent_start: Option<i32>,
    /// Собственные позиции табуляции, в том числе отмены позиций стиля.
    pub tabs: Vec<crate::TabStop>,
    /// В файле есть позиции, которых модель не знает. Они защищены от замены.
    pub custom_tabs: bool,
    pub indent_end: Option<i32>,
    pub indent_first: Option<i32>,
    pub line: Option<LineSpacing>,
    pub page_break_before: Option<bool>,
    pub keep_with_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub widow_control: Option<bool>,
    pub fill: Option<Fill>,
    pub edges: Option<ParagraphEdges>,
    /// Между соседними абзацами одного стиля интервалов нет.
    pub contextual: Option<bool>,
    /// Без флага и числа сторона наследуется. Явное число, включая ноль,
    /// отключает «авто». DOCX может содержать и флаг, и запасное число.
    #[serde(default)]
    pub auto_before: Option<bool>,
    #[serde(default)]
    pub auto_after: Option<bool>,
}

impl ParagraphFormat {
    pub const MAX_TABS: usize = 32;

    pub fn over(&self, base: &ParagraphFormat) -> ParagraphFormat {
        ParagraphFormat {
            alignment: self.alignment.or(base.alignment),
            space_before: self.space_before.or(base.space_before),
            space_after: self.space_after.or(base.space_after),
            auto_before: self
                .auto_before
                .or(self.space_before.map(|_| false))
                .or(base.auto_before),
            auto_after: self
                .auto_after
                .or(self.space_after.map(|_| false))
                .or(base.auto_after),
            indent_start: self.indent_start.or(base.indent_start),
            tabs: crate::tabs::merge(&self.tabs, &base.tabs),
            custom_tabs: self.custom_tabs || base.custom_tabs,
            indent_end: self.indent_end.or(base.indent_end),
            indent_first: self.indent_first.or(base.indent_first),
            line: self.line.or(base.line),
            page_break_before: self.page_break_before.or(base.page_break_before),
            keep_with_next: self.keep_with_next.or(base.keep_with_next),
            keep_lines: self.keep_lines.or(base.keep_lines),
            widow_control: self.widow_control.or(base.widow_control),
            fill: self.fill.or(base.fill),
            edges: self.edges.or(base.edges),
            contextual: self.contextual.or(base.contextual),
        }
    }
}

#[test]
fn spacing_overrides_each_side_independently() {
    let base = ParagraphFormat {
        auto_before: Some(true),
        auto_after: Some(true),
        space_after: Some(90),
        ..Default::default()
    };
    let child = ParagraphFormat {
        space_before: Some(0),
        ..Default::default()
    };
    let look = child.over(&base);
    assert_eq!(
        (look.space_before, look.auto_before),
        (Some(0), Some(false))
    );
    assert_eq!(look.auto_after, Some(true));
    let own = ParagraphFormat {
        auto_after: Some(false),
        ..Default::default()
    };
    let look = own.over(&look);
    assert_eq!((look.space_after, look.auto_after), (Some(90), Some(false)));
}
