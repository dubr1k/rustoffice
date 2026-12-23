//! Текстовый документ целиком: стили, списки, разделы, таблицы, сноски и
//! рисунки. Через него RTF, HTML, ODT, DOC и Pages переходят в DOCX и обратно.
//!
//! Размеры — в двадцатых долях пункта, как в Word. Пустое свойство означает
//! «как в стиле».

mod block;
pub mod date;
pub mod field;
mod flatten;
mod flow;
pub mod language;
mod line;
mod list;
mod look;
mod review;
mod rows;
mod section;
mod standard;
mod table;
mod texts;

pub use block::{Block, Break, Paragraph, Picture, Piece, Place, Wrap, drop_leading_space, push};
pub use flow::Flow;
pub use line::Line as LineBuilder;
pub use list::{Level, List, Marker};
pub use look::{
    Align, Edge, Leading, Line, ParagraphLook, Revision, RevisionKind, Script, Stroke, Style,
    StyleKind, Tab, TabAlign, TextLook, Underline,
};
pub use rows::{CellPlan, Grid, RowPlan};
pub use section::{Bands, PageSetup, Section, Start};
pub use table::{Cell, Merge, Row, Table, VerticalAlign};

use ro_properties::Properties;

/// Номер списка у абзаца, который отменяет список своего стиля.
pub const NO_LIST: usize = usize::MAX;

/// Больше уровней вложенности таблиц и полей не читается: дальше начинается
/// повреждённый или враждебный файл.
pub const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    Footnote,
    Endnote,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub kind: NoteKind,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comment {
    pub author: String,
    pub initials: String,
    /// ISO 8601. Пустая строка — время неизвестно.
    pub date: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manuscript {
    /// Общие умолчания, поверх которых ложатся стили.
    pub text: TextLook,
    pub paragraph: ParagraphLook,
    pub styles: Vec<Style>,
    pub lists: Vec<List>,
    pub blocks: Vec<Block>,
    /// Разделы по порядку. Последний продолжается до конца текста.
    pub sections: Vec<Section>,
    pub notes: Vec<Note>,
    pub comments: Vec<Comment>,
    /// У чётных страниц свои колонтитулы.
    pub has_even: bool,
    /// Шаг табуляции после заданных позиций.
    pub tab_step: Option<i32>,
    pub properties: Properties,
}

impl Manuscript {
    pub fn style(&self, id: &str) -> Option<&Style> {
        self.styles.iter().find(|style| style.id == id)
    }

    /// Уровень заголовка с единицы: из стиля абзаца или его предков.
    pub fn heading(&self, paragraph: &Paragraph) -> Option<u8> {
        let mut known = paragraph.look.outline;
        for style in self.paragraph_styles(paragraph) {
            known = known.or(style.paragraph.outline);
        }
        known.filter(|level| *level < 9).map(|level| level + 1)
    }

    /// Итоговое оформление символов: умолчания, стиль абзаца, стиль символов и
    /// прямое оформление.
    pub fn text_look(&self, paragraph: &Paragraph, direct: &TextLook) -> TextLook {
        let mut output = direct.clone();
        let own = self.lineage(direct.style.as_deref());
        for style in own.chain(self.paragraph_styles(paragraph)) {
            output = output.over(&style.text);
        }
        output.over(&self.text)
    }

    pub fn paragraph_look(&self, paragraph: &Paragraph) -> ParagraphLook {
        let mut output = paragraph.look.clone();
        let level = output.list.and_then(|(list, level)| {
            let list = self.lists.get(list)?;
            list.levels.get(usize::from(level))
        });
        if let Some(level) = level {
            output.start = output.start.or(Some(level.start_indent));
            output.first = output.first.or(Some(level.first_indent));
        }
        for style in self.paragraph_styles(paragraph) {
            output = output.over(&style.paragraph);
        }
        output.over(&self.paragraph)
    }

    /// Стили абзаца от своего к предкам. Без своего действует основной.
    fn paragraph_styles<'a>(&'a self, paragraph: &'a Paragraph) -> impl Iterator<Item = &'a Style> {
        let is_default = |style: &&Style| style.is_default && style.kind == StyleKind::Paragraph;
        let default = || self.styles.iter().find(is_default);
        let id = paragraph.style.as_deref();
        self.lineage(id.or_else(|| default().map(|style| style.id.as_str())))
    }

    /// Стиль и его предки. Замкнутая цепочка обрывается.
    pub fn lineage<'a>(&'a self, id: Option<&'a str>) -> impl Iterator<Item = &'a Style> {
        let first = id.and_then(|id| self.style(id));
        let next = |style: &&'a Style| self.style(style.parent.as_deref()?);
        std::iter::successors(first, next).take(MAX_DEPTH)
    }
}
