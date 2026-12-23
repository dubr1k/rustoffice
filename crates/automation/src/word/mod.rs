//! Объектная модель Word.

mod application;
mod find;
mod font;
mod marks;
mod paragraph;
mod pattern;
mod place;
mod range;
mod section;
mod selection;
mod styles;
mod table;
mod thing;
mod write;

pub(crate) use place::{linear, locate};

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use ro_basic::value::{Foreign, Value};
use ro_basic::{Event, Fault, Given, Locale};
use ro_commands::{Draft, Plan};
use ro_i18n::{Language, Phrase};
use ro_writer::{Axis, Document, FormatChange, Selection};

use crate::Occasion;
use crate::suite::{Suite, Switches};
use thing::{Place, Span, Spot, Thing, Unit};

/// Объект, который указывал на удалённый текст.
const GONE: Phrase = Phrase::new(
    "часть документа, на которую указывал объект, удалена",
    "the part of the document this object pointed to is gone",
);

pub(crate) struct Word {
    draft: Draft<Document>,
    name: String,
    language: Language,
    /// Диапазоны, которые ещё держит код: они двигаются вместе с текстом.
    spots: Vec<Weak<Spot>>,
    /// При таком числе диапазонов забытые убираются.
    sweep: usize,
    grids: Vec<Weak<Cell<Option<usize>>>>,
    chosen: Place,
    /// Оформление, выбранное для набора без выделения.
    typing: Vec<FormatChange>,
    clip: Option<range::Clip>,
    switches: Switches,
}

impl Word {
    pub fn new(draft: Draft<Document>, name: String, language: Language) -> Self {
        let (start, end) = draft.model().ordered(draft.selection());
        let spot = Rc::new(Spot {
            span: Cell::new(Span {
                start,
                end,
                mark: false,
            }),
            search: RefCell::default(),
        });
        Self {
            draft,
            name,
            language,
            spots: vec![Rc::downgrade(&spot)],
            sweep: 1_000,
            grids: Vec::new(),
            chosen: Place(spot),
            typing: Vec::new(),
            clip: None,
            switches: Switches::default(),
        }
    }

    fn model(&self) -> &Document {
        self.draft.model()
    }

    fn locale(&self) -> Locale {
        Locale {
            language: self.language,
        }
    }

    fn unsupported(&self, text: Phrase) -> Fault {
        crate::suite::unsupported(text, self.language)
    }

    fn gone(&self) -> Fault {
        self.unsupported(GONE)
    }

    /// Значение вместо объекта: свойство по умолчанию.
    fn plain(&mut self, value: &Value) -> Result<Value, Fault> {
        match value.foreign::<Thing>() {
            Some(own) => {
                let own = own.clone();
                self.member(&own, "", &[])
            }
            None => Ok(value.clone()),
        }
    }

    fn text(&self, value: &Value) -> Result<String, Fault> {
        Ok(value.to_text(self.locale())?.to_string())
    }

    fn truth(&self, value: &Value) -> Result<bool, Fault> {
        value.truth(self.locale())
    }

    fn number(&self, value: &Value) -> Result<f64, Fault> {
        value.number_in(self.locale())
    }

    /// Свойства и методы объекта.
    fn member(&mut self, thing: &Thing, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match thing {
            Thing::Application => self.of_application(member, given),
            Thing::Options => self.of_options(member),
            Thing::Documents => self.of_documents(member, given),
            Thing::Document => self.of_document(member, given),
            Thing::Window => self.of_window(member, given),
            Thing::Selection => self.of_selection(member, given),
            Thing::Range(own) => self.of_range(own, member, given),
            Thing::Font(own) => self.of_font(own, member, given),
            Thing::ParagraphFormat(own) => self.of_format(own, member, given),
            Thing::TabStops(own) => self.of_tabs(own, member, given),
            Thing::ListFormat(own) => self.of_list(own, member, given),
            Thing::Find(own) => self.of_find(own, member, given),
            Thing::Replacement(own) => self.of_replacement(own, member, given),
            Thing::Pieces(own, unit) => self.of_pieces(own, *unit, member, given),
            Thing::Paragraph(own) => self.of_paragraph(*own, member, given),
            Thing::Styles => self.of_styles(member, given),
            Thing::Style(own) => self.of_style(own, member, given),
            Thing::Bookmarks(own) => self.of_bookmarks(own.as_ref(), member, given),
            Thing::Bookmark(own) => self.of_bookmark(own, member, given),
            Thing::Comments => self.of_comments(member, given),
            Thing::Comment(own) => self.of_comment(*own, member, given),
            Thing::Notes(kind) => self.of_notes(*kind, member, given),
            Thing::Note(kind, own) => self.of_note((*kind, own), member, given),
            Thing::Fields(own) => self.of_fields(own, member, given),
            Thing::Field(own) => self.of_field(own, member, given),
            Thing::FieldCode(own) => self.of_code(own, member),
            Thing::Links(own) => self.of_links(own, member, given),
            Thing::Link(own) => self.of_link(own, member, given),
            Thing::Revisions(own) => self.of_revisions(own, member, given),
            Thing::Revision(own) => self.of_revision(own, member, given),
            Thing::Pictures(own) => self.of_pictures(own, member, given),
            Thing::Picture(own) => self.of_picture(own, member, given),
            Thing::Tables(own) => self.of_tables(own, member, given),
            Thing::Table(own) => self.of_table(own, member, given),
            Thing::Rows(own, part) => self.of_lines(own, (Axis::Rows, *part), member, given),
            Thing::Columns(own, part) => self.of_lines(own, (Axis::Columns, *part), member, given),
            Thing::Row(own, at) => self.of_line(own, (Axis::Rows, *at), member, given),
            Thing::Column(own, at) => self.of_line(own, (Axis::Columns, *at), member, given),
            Thing::Cells(own, area) => self.of_cells(own, *area, member, given),
            Thing::Cell(own, row, column) => self.of_cell(own, (*row, *column), member, given),
            Thing::Borders(own) => self.of_borders(own, member, given),
            Thing::Border(own, side) => self.of_border(own, *side, member),
            Thing::Sections => self.of_sections(member, given),
            Thing::Section(end) => self.of_section(*end, member, given),
            Thing::Page(end) => self.of_page(*end, member, given),
            Thing::TextColumns(end) => self.of_text_columns(*end, member, given),
            Thing::Bands(end, is_footer) => self.of_bands((*end, *is_footer), member, given),
            Thing::Band(end, index) => self.of_band((*end, *index), member, given),
            Thing::PageNumbers(end, index) => self.of_page_numbers((*end, *index), member, given),
            Thing::Properties => self.of_properties(member, given),
            Thing::Property(own) => self.of_property(*own, member),
        }
    }

    fn change(&mut self, thing: &Thing, member: &str, value: Value) -> Result<(), Fault> {
        // Стиль и шрифт присваиваются объектом, остальное — значением.
        let value = match member {
            "style" | "basestyle" | "nextparagraphstyle" | "font" | "formattedtext" => value,
            _ if matches!(thing, Thing::Font(_)) && member.is_empty() => value,
            _ => self.plain(&value)?,
        };
        match thing {
            Thing::Application => self.set_application(member, value),
            Thing::Options => {
                self.set_options(member, value);
                Ok(())
            }
            Thing::Document => self.set_document(member, &value),
            Thing::Window => self.set_window(member, value),
            Thing::Selection => {
                let own = self.chosen.clone();
                self.set_range(&own, member, &value)
            }
            Thing::Range(own) => self.set_range(own, member, &value),
            Thing::Font(own) => self.set_font(own, member, &value),
            Thing::ParagraphFormat(own) => self.set_format(own, member, &value),
            Thing::Pieces(own, Unit::Paragraph) => {
                let own = thing::FormatOwner::Text(own.clone());
                self.set_format(&own, member, &value)
            }
            Thing::Find(own) => self.set_find(own, member, &value),
            Thing::Replacement(own) => self.set_replacement(own, member, &value),
            Thing::Paragraph(own) => self.set_paragraph(*own, member, &value),
            Thing::Style(own) => self.set_style_member(own, member, &value),
            Thing::Comment(own) => self.set_comment(*own, member, &value),
            Thing::Note(kind, own) => self.set_note((*kind, own), member, &value),
            Thing::Link(own) => self.set_link(own, member, &value),
            Thing::Picture(own) => self.set_picture(own, member, &value),
            Thing::Table(own) => self.set_table(own, member, &value),
            Thing::Rows(own, part) => self.set_lines(own, (Axis::Rows, *part), member, &value),
            Thing::Columns(own, part) => {
                self.set_lines(own, (Axis::Columns, *part), member, &value)
            }
            Thing::Row(own, at) => self.set_line(own, (Axis::Rows, *at), member, &value),
            Thing::Column(own, at) => self.set_line(own, (Axis::Columns, *at), member, &value),
            Thing::Cell(own, row, column) => self.set_cell(own, (*row, *column), member, &value),
            Thing::Borders(own) => self.set_borders(own, member, &value),
            Thing::Border(own, side) => self.set_border(own, *side, member, &value),
            Thing::Page(end) => self.set_page(*end, member, &value),
            Thing::TextColumns(end) => self.set_text_columns(*end, member, &value),
            Thing::Band(end, index) => self.set_band((*end, *index), member, &value),
            Thing::PageNumbers(end, _) => self.set_page_numbers(*end, member, &value),
            Thing::Property(own) => self.set_property(*own, member, &value),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn list(&mut self, thing: &Thing) -> Result<Vec<Value>, Fault> {
        match thing {
            // Части текста собираются за один проход.
            Thing::Pieces(own, unit) => {
                let model = self.model();
                if *unit == Unit::Paragraph {
                    let own = &model.paragraphs()[place::touched(model, own.span())];
                    return Ok(own
                        .iter()
                        .map(|own| Thing::Paragraph(own.id).value())
                        .collect());
                }
                let own = place::pieces(model, own.span(), *unit)?;
                Ok(own.into_iter().map(|own| self.shown(own)).collect())
            }
            Thing::Documents
            | Thing::Styles
            | Thing::Bookmarks(_)
            | Thing::Comments
            | Thing::Notes(_)
            | Thing::Fields(_)
            | Thing::Links(_)
            | Thing::Revisions(_)
            | Thing::Pictures(_)
            | Thing::Tables(_)
            | Thing::Rows(..)
            | Thing::Columns(..)
            | Thing::Cells(..)
            | Thing::Sections
            | Thing::Bands(..) => {
                let count = self.member(thing, "count", &[])?.whole()?;
                let items = (1..=count).map(|index| {
                    let index = Given {
                        name: None,
                        // Именно длинное целое: номер, а не номер стиля.
                        value: Value::Long(i32::try_from(index).map_err(|_| Fault::OVERFLOW)?),
                    };
                    self.member(thing, "item", &[index])
                });
                items.collect()
            }
            _ => Err(Fault::MEMBER),
        }
    }
}

fn thing(object: &Rc<dyn Foreign>) -> Result<&Thing, Fault> {
    let own: &dyn std::any::Any = &**object;
    own.downcast_ref().ok_or(Fault::TYPE)
}

impl Suite for Word {
    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault> {
        match self.of_application(name, given) {
            Ok(value) => Ok(Some(value)),
            Err(fault) if fault.number == Fault::MEMBER.number => Ok(None),
            Err(fault) => Err(fault),
        }
    }

    fn module(&mut self, name: &str) -> Option<Value> {
        let name = name.to_lowercase();
        matches!(name.as_str(), "thisdocument" | "этотдокумент").then(|| Thing::Document.value())
    }

    fn call(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        self.member(thing(object)?, member, given)
    }

    fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        value: Value,
    ) -> Result<(), Fault> {
        let own = thing(object)?;
        if given.is_empty() {
            return self.change(own, member, value);
        }
        // Свойство с аргументами — это объект, значение которого меняют:
        // `BuiltInDocumentProperties("Title") = "…"`.
        let member = if member.is_empty() { "item" } else { member };
        let inner = self.member(own, member, given)?;
        let inner = inner.foreign::<Thing>().ok_or(Fault::COUNT)?.clone();
        self.change(&inner, "", value)
    }

    fn items(&mut self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        self.list(thing(object)?)
    }

    fn bracket(&mut self, text: &str) -> Result<Value, Fault> {
        // В Word квадратные скобки просто окружают имя.
        let found = self.global(&text.trim().to_lowercase(), &[])?;
        found.ok_or(Fault::UNKNOWN)
    }

    fn occasion(&mut self, occasion: &Occasion) -> Vec<Event> {
        let name = occasion.names(ro_macros::Program::Word).own;
        if name.is_empty() {
            return Vec::new();
        }
        let owner: Rc<dyn Foreign> = Rc::new(Thing::Document);
        vec![Event {
            source: Rc::clone(&owner),
            owner,
            prefix: "document".to_owned(),
            name,
            given: Vec::new(),
        }]
    }

    fn finish(mut self: Box<Self>, label: Phrase) -> Option<Plan> {
        let span = self.chosen.span();
        let model = self.model();
        let chosen = Selection {
            anchor: model.clamp(span.start),
            head: model.clamp(span.end),
        };
        if !self.draft.is_changed() && *self.draft.selection() == chosen {
            return None;
        }
        self.draft.select(chosen);
        Some(self.draft.into_plan(label))
    }
}
