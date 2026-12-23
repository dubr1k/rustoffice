//! Объекты Word, которые видит макрос.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ro_basic::value::{Foreign, Value};
use ro_writer::{BorderSide, CellArea, CommentId, NoteKind, ParagraphId, Position};

use super::find::Search;

/// Отрезок текста. Конец абзаца входит в него отдельным признаком: в модели у
/// него нет своего места.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Span {
    pub start: Position,
    pub end: Position,
    /// Входит ли в отрезок конец последнего абзаца.
    pub mark: bool,
}

impl Span {
    pub fn caret(at: Position) -> Self {
        Self {
            start: at,
            end: at,
            mark: false,
        }
    }

    pub fn is_caret(&self) -> bool {
        self.start == self.end && !self.mark
    }
}

/// Диапазон макроса. После каждой правки он сдвигается вместе со своим текстом.
#[derive(Debug)]
pub(super) struct Spot {
    pub span: Cell<Span>,
    /// Условия поиска, заданные через `Find`.
    pub search: RefCell<Search>,
}

/// Ссылка на диапазон. Два одинаковых диапазона — разные объекты, как в Word.
#[derive(Debug, Clone)]
pub(super) struct Place(pub Rc<Spot>);

impl Place {
    pub fn span(&self) -> Span {
        self.0.span.get()
    }

    pub fn set(&self, span: Span) {
        self.0.span.set(span);
    }
}

impl PartialEq for Place {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Номер таблицы. Обновляется, когда перед ней появляются и исчезают другие.
/// `None` — таблицу удалили.
#[derive(Debug, Clone)]
pub(super) struct Grid(pub Rc<Cell<Option<usize>>>);

impl PartialEq for Grid {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// Единица текста, по которой двигаются и делят диапазоны.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Character,
    Word,
    Sentence,
    Paragraph,
}

/// Чьё оформление символов меняют.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum FontOwner {
    Text(Place),
    Style(String),
    /// Условие поиска.
    Sought(Place),
    /// Оформление замены.
    Replacement(Place),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum FormatOwner {
    Text(Place),
    Style(String),
}

/// Последний абзац раздела. `None` — последний раздел документа.
pub(super) type End = Option<ParagraphId>;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Thing {
    Application,
    Options,
    Documents,
    Document,
    Window,
    /// Выделение: тот же диапазон, но всегда нынешний.
    Selection,
    Range(Place),
    Font(FontOwner),
    ParagraphFormat(FormatOwner),
    TabStops(FormatOwner),
    ListFormat(Place),
    Find(Place),
    Replacement(Place),
    Pieces(Place, Unit),
    Paragraph(ParagraphId),
    Styles,
    Style(String),
    Bookmarks(Option<Place>),
    Bookmark(String),
    Comments,
    Comment(CommentId),
    Notes(NoteKind),
    Note(NoteKind, String),
    Fields(Place),
    Field(Place),
    /// Код поля.
    FieldCode(Place),
    Links(Place),
    Link(Place),
    Revisions(Place),
    Revision(Place),
    Pictures(Place),
    Picture(Place),
    Tables(Place),
    Table(Grid),
    /// Строки таблицы: все или первая и число выделенных.
    Rows(Grid, Option<(u32, u32)>),
    Row(Grid, u32),
    Columns(Grid, Option<(u32, u32)>),
    Column(Grid, u32),
    /// Ячейки прямоугольника.
    Cells(Grid, CellArea),
    Cell(Grid, u32, u32),
    Borders(Grid),
    Border(Grid, BorderSide),
    Sections,
    Section(End),
    Page(End),
    TextColumns(End),
    /// Колонтитулы раздела. `true` — нижние.
    Bands(End, bool),
    Band(End, usize),
    PageNumbers(End, usize),
    Properties,
    Property(ro_writer::properties::Property),
}

impl Foreign for Thing {
    fn class(&self) -> &str {
        match self {
            Self::Application => "Application",
            Self::Options => "Options",
            Self::Documents => "Documents",
            Self::Document => "Document",
            Self::Window => "Window",
            Self::Selection => "Selection",
            Self::Range(_) | Self::FieldCode(_) => "Range",
            Self::Font(_) => "Font",
            Self::ParagraphFormat(_) => "ParagraphFormat",
            Self::TabStops(_) => "TabStops",
            Self::ListFormat(_) => "ListFormat",
            Self::Find(_) => "Find",
            Self::Replacement(_) => "Replacement",
            Self::Pieces(_, Unit::Paragraph) => "Paragraphs",
            Self::Pieces(_, Unit::Character) => "Characters",
            Self::Pieces(_, Unit::Word) => "Words",
            Self::Pieces(_, Unit::Sentence) => "Sentences",
            Self::Paragraph(_) => "Paragraph",
            Self::Styles => "Styles",
            Self::Style(_) => "Style",
            Self::Bookmarks(_) => "Bookmarks",
            Self::Bookmark(_) => "Bookmark",
            Self::Comments => "Comments",
            Self::Comment(_) => "Comment",
            Self::Notes(NoteKind::Footnote) => "Footnotes",
            Self::Notes(NoteKind::Endnote) => "Endnotes",
            Self::Note(NoteKind::Footnote, _) => "Footnote",
            Self::Note(NoteKind::Endnote, _) => "Endnote",
            Self::Fields(_) => "Fields",
            Self::Field(_) => "Field",
            Self::Links(_) => "Hyperlinks",
            Self::Link(_) => "Hyperlink",
            Self::Revisions(_) => "Revisions",
            Self::Revision(_) => "Revision",
            Self::Pictures(_) => "InlineShapes",
            Self::Picture(_) => "InlineShape",
            Self::Tables(_) => "Tables",
            Self::Table(_) => "Table",
            Self::Rows(..) => "Rows",
            Self::Row(..) => "Row",
            Self::Columns(..) => "Columns",
            Self::Column(..) => "Column",
            Self::Cells(..) => "Cells",
            Self::Cell(..) => "Cell",
            Self::Borders(_) => "Borders",
            Self::Border(..) => "Border",
            Self::Sections => "Sections",
            Self::Section(_) => "Section",
            Self::Page(_) => "PageSetup",
            Self::TextColumns(_) => "TextColumns",
            Self::Bands(..) => "HeadersFooters",
            Self::Band(..) => "HeaderFooter",
            Self::PageNumbers(..) => "PageNumbers",
            Self::Properties => "DocumentProperties",
            Self::Property(_) => "DocumentProperty",
        }
    }

    fn is_same(&self, other: &dyn Foreign) -> bool {
        let other: &dyn std::any::Any = other;
        other.downcast_ref::<Self>() == Some(self)
    }
}

impl Thing {
    pub fn value(self) -> Value {
        Value::object(self)
    }
}
