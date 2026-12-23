//! Состояние группы. Закрывающая скобка возвращает прежнее.

use ro_manuscript::{NoteKind, ParagraphLook, TextLook};
use ro_properties::Property;

/// Куда попадает текст.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Dest {
    #[default]
    Body,
    /// Группа пропускается целиком.
    Skip,
    /// Текст не нужен, но внутри бывают известные группы.
    Quiet,
    Fonts,
    Colors,
    Authors,
    Picture,
    /// Код поля.
    Code,
    /// Короткая служебная строка.
    Capture,
    LevelText,
}

/// Какой колонтитул читается.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Band {
    Every,
    First,
    Even,
}

/// Что сделать, когда группа закроется.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closing {
    Style,
    Level,
    LevelText,
    List,
    Override,
    Info(Property),
    Created,
    Field,
    Code,
    Note(NoteKind),
    /// Колонтитул. Второе поле — верхний ли он.
    Band(Band, bool),
    Remark,
    Aside,
    BookmarkStart,
    BookmarkEnd,
    RangeStart,
    RangeEnd,
    Initials,
    Author,
    RemarkName,
    RemarkDate,
    Picture,
    ShapeProperty,
    /// Имя свойства, добавленного к файлу, и его значение.
    CustomName,
    CustomValue,
    Shape,
    /// Список старого вида, нумерованный или нет.
    Bullet(bool),
}

#[derive(Debug, Clone)]
pub(super) struct State {
    pub dest: Dest,
    pub text: TextLook,
    pub look: ParagraphLook,
    pub style: Option<i32>,
    pub font: Option<i32>,
    /// Сколько знаков замены стоит после `\u`.
    pub skip: usize,
    pub is_table: bool,
    /// Вложенность таблицы.
    pub level: usize,
    /// Читаются свойства строки вложенной таблицы.
    pub is_nested: bool,
    pub is_info: bool,
    /// Читается таблица стилей.
    pub is_sheet: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dest: Dest::Body,
            text: TextLook::default(),
            look: ParagraphLook::default(),
            style: None,
            font: None,
            skip: 1,
            is_table: false,
            level: 1,
            is_nested: false,
            is_info: false,
            is_sheet: false,
        }
    }
}

pub(super) struct Group {
    /// Состояние снаружи группы.
    pub state: State,
    pub closing: Option<Closing>,
}
