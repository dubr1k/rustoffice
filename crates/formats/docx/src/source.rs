//! Соответствие символов документа участкам исходного XML.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_writer::{CommentId, Fragment, ParagraphFormat, Place, Section, Story, TextFormat};

pub(crate) struct Source {
    pub tables: Vec<SourceTable>,
    pub tree: XmlTree,
    pub paragraphs: Vec<SourceParagraph>,
    pub objects: Vec<SourceObject>,
    /// Элементы `w:hyperlink` по номеру ссылки модели.
    pub links: Vec<NodeId>,
    /// Разделы по порядку, последний — раздел всего документа.
    pub sections: Vec<SourceSection>,
    /// Колонтитулы по имени части.
    pub stories: BTreeMap<Arc<str>, SourceStory>,
    /// Элементы `w:ins` и `w:del` по идентификатору исправления.
    pub revisions: Vec<(String, NodeId)>,
    /// Номера `w:id` примечаний и их обсуждения в модели.
    pub comments: Vec<(String, CommentId)>,
}

/// Колонтитул файла и его разбор.
pub(crate) struct SourceStory {
    pub source: Source,
    pub story: Arc<Story>,
}

/// Таблица файла в том виде, в каком её получила модель.
pub(crate) struct SourceTable {
    pub node: NodeId,
    pub widths: Vec<u32>,
    pub spans: BTreeMap<(u32, u32), (u32, u32)>,
}

/// Раздел файла. У документа без `w:sectPr` элемента нет.
pub(crate) struct SourceSection {
    pub node: Option<NodeId>,
    pub section: Section,
}

pub(crate) struct SourceParagraph {
    pub node: NodeId,
    pub properties: Option<NodeId>,
    pub content: Fragment,
    pub place: Place,
    pub style: Option<String>,
    pub format: ParagraphFormat,
    pub list: Option<(String, u8)>,
    /// Номер раздела, который завершает абзац.
    pub section: Option<usize>,
    /// Исправление конца абзаца.
    pub mark: Option<ro_writer::RevisionMark>,
    pub runs: Vec<SourceRun>,
}

/// Участок строки: элемент `w:r` или неделимый объект между ними.
pub(crate) struct SourceRun {
    pub node: NodeId,
    pub span: Range<usize>,
    /// Неделимый объект: поле из нескольких `w:r`, формула, неизвестный узел.
    pub whole: bool,
    pub properties: Option<NodeId>,
    pub format: TextFormat,
    /// Охватывающие `w:hyperlink`, `w:ins`, `w:del`, начиная с внешнего.
    pub wrappers: Vec<NodeId>,
    pub pieces: Vec<Piece>,
}

impl SourceRun {
    /// Диапазон текста абзаца, который дал этот участок.
    pub fn text(&self) -> Range<usize> {
        let start = self.pieces.first().map_or(0, |piece| piece.text.start);
        let end = self.pieces.last().map_or(start, |piece| piece.text.end);
        start..end
    }
}

pub(crate) struct Piece {
    pub text: Range<usize>,
    pub span: Range<usize>,
    pub kind: PieceKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PieceKind {
    /// `w:t` или `w:delText`.
    Text(NodeId),
    /// Табуляция, перевод строки, неразрывный дефис.
    Mark,
    Object,
    /// Элемент без видимого текста: знак примечания, граница поля.
    Hidden,
}

pub(crate) struct SourceObject {
    /// Сам рисунок. У фигуры он лежит внутри пары вариантов.
    pub node: NodeId,
    pub size: Option<(f32, f32)>,
    /// Диаграмма файла. По ней видно, менялась ли она.
    pub chart: Option<Arc<ro_writer::charts::ChartSource>>,
    /// Фигура файла, с которой сравнивается правленая.
    pub shape: Option<Box<ro_writer::EmbeddedShape>>,
    pub span: Range<usize>,
    /// Стоит между `w:r`, а не внутри.
    pub whole: bool,
}
