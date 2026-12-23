//! Оформление символов и абзацев.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    None,
    Single,
    /// Только слова, без пробелов.
    Words,
    Double,
    Thick,
    Dotted,
    Dashed,
    Wave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Normal,
    Above,
    Below,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionKind {
    Inserted,
    Deleted,
}

/// Исправление рецензента.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub kind: RevisionKind,
    pub author: String,
    /// ISO 8601 или пустая строка.
    pub date: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextLook {
    /// Стиль символов.
    pub style: Option<String>,
    pub font: Option<String>,
    /// Кегль в половинах пункта.
    pub half_points: Option<u16>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<Underline>,
    pub strike: Option<bool>,
    pub double_strike: Option<bool>,
    pub caps: Option<bool>,
    pub small_caps: Option<bool>,
    pub hidden: Option<bool>,
    pub script: Option<Script>,
    pub color: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    /// Разрядка.
    pub spacing: Option<i32>,
    /// Сдвиг над строкой в половинах пункта, вниз — отрицательный.
    pub raise: Option<i32>,
    /// Язык по BCP 47, например `ru-RU`.
    pub language: Option<String>,
    pub revision: Option<Revision>,
}

/// Свои значения поверх основы.
macro_rules! over {
    ($own:ident, $base:ident, { $($field:ident),* $(,)? }, { $($rest:ident: $value:expr),* $(,)? }) => {
        Self {
            $($field: $own.$field.clone().or_else(|| $base.$field.clone()),)*
            $($rest: $value,)*
        }
    };
}

impl TextLook {
    /// Заданные здесь свойства важнее основы.
    pub fn over(&self, base: &Self) -> Self {
        over!(self, base, {
                style,
                font,
                half_points,
                bold,
                italic,
                underline,
                strike,
                double_strike,
                caps,
                small_caps,
                hidden,
                script,
                color,
                background,
                spacing,
                raise,
                language,
                revision,
            }, {})
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn is_deleted(&self) -> bool {
        let revision = self.revision.as_ref();
        revision.is_some_and(|revision| revision.kind == RevisionKind::Deleted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leading {
    /// Число строк в двухсотсороковых долях.
    Lines(i32),
    AtLeast(i32),
    Exactly(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabAlign {
    #[default]
    Start,
    Center,
    End,
    Decimal,
}

/// Чем заполнено место перед табуляцией.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Line {
    #[default]
    None,
    Dots,
    Dashes,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tab {
    pub place: i32,
    pub align: TabAlign,
    pub leader: Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stroke {
    #[default]
    Single,
    Thick,
    Double,
    Dotted,
    Dashed,
}

/// Линия рамки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edge {
    pub stroke: Stroke,
    /// Толщина в восьмых долях пункта.
    pub width: u16,
    pub color: Option<[u8; 3]>,
    /// До текста, в пунктах.
    pub space: u16,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParagraphLook {
    pub align: Option<Align>,
    pub before: Option<i32>,
    pub after: Option<i32>,
    pub start: Option<i32>,
    pub end: Option<i32>,
    /// Первая строка относительно остальных, выступ отрицательный.
    pub first: Option<i32>,
    pub leading: Option<Leading>,
    pub tabs: Vec<Tab>,
    pub page_break: Option<bool>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub widow_control: Option<bool>,
    /// Не добавлять промежутки между абзацами одного стиля.
    pub contextual: Option<bool>,
    /// Рамка: сверху, справа, снизу, слева.
    pub edges: [Option<Edge>; 4],
    pub fill: Option<[u8; 3]>,
    /// Уровень структуры с нуля, 9 — обычный текст.
    pub outline: Option<u8>,
    /// Список документа и уровень с нуля.
    pub list: Option<(usize, u8)>,
}

impl ParagraphLook {
    pub fn over(&self, base: &Self) -> Self {
        let mut tabs = self.tabs.clone();
        let is_new = |tab: &&Tab| self.tabs.iter().all(|own| own.place != tab.place);
        tabs.extend(base.tabs.iter().filter(is_new));
        tabs.sort_by_key(|tab| tab.place);
        over!(
            self,
            base,
            {
                align, before, after, start, end, first, leading, page_break, keep_next,
                keep_lines, widow_control, contextual, fill, outline, list,
            },
            {
                tabs: tabs,
                edges: std::array::from_fn(|side| self.edges[side].or(base.edges[side])),
            }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StyleKind {
    #[default]
    Paragraph,
    Character,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    /// Имя внутри документа: латинские буквы и цифры, без повторов.
    pub id: String,
    /// Название для пользователя. У встроенных стилей — английское, как в Word:
    /// `heading 1`, `Normal`.
    pub name: String,
    pub kind: StyleKind,
    pub parent: Option<String>,
    /// Стиль следующего абзаца.
    pub next: Option<String>,
    pub text: TextLook,
    pub paragraph: ParagraphLook,
    pub is_default: bool,
}
