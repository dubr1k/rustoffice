//! Объектная модель PowerPoint.

mod application;
mod font;
mod paint;
mod range;
mod shape;
mod shapes;
mod slide;
mod slides;
mod table;
mod text;
mod thing;

pub(crate) use paint::{brightness, shaded};
pub(crate) use shape::figure_number;

use std::rc::Rc;

use ro_basic::value::{Foreign, Value};
use ro_basic::{Fault, Given, Locale};
use ro_commands::{Draft, Edit, Plan};
use ro_i18n::{Language, Phrase};
use ro_slides::{
    Clip, EMU_PER_POINT, EditError, Presentation, Selection, SlideId, SlidesTransaction,
};

use crate::suite::{Suite, Switches};
use thing::{At, Thing};

pub(crate) struct PowerPoint {
    draft: Draft<Presentation>,
    name: String,
    language: Language,
    chosen: Selection,
    clip: Option<Clipping>,
    /// Фигуры, у которых макрос задал сохранение пропорций.
    locks: Vec<(At, bool)>,
    switches: Switches,
}

/// Скопированное макросом. Общий буфер обмена он не видит.
enum Clipping {
    Objects(Box<Clip>),
    Text(String),
}

fn points(emu: i64) -> Value {
    Value::Single((emu as f64 / EMU_PER_POINT as f64) as f32)
}

/// Огромные числа отсечёт проверка рамки в редакторе.
fn emu(points: f64) -> i64 {
    (points * EMU_PER_POINT as f64).round() as i64
}

/// Три состояния Office: `msoTrue`, `msoFalse` и «по-разному».
fn state(value: Option<bool>) -> Value {
    Value::Long(match value {
        Some(true) => -1,
        Some(false) => 0,
        None => -2,
    })
}

impl PowerPoint {
    pub fn new(draft: Draft<Presentation>, name: String, language: Language) -> Self {
        let mut chosen = draft.selection().clone();
        if draft.model().slide(chosen.slide).is_err() {
            let first = draft.model().slides.first();
            chosen = first.map_or_else(Selection::default, |own| Selection::slide(own.id));
        }
        Self {
            draft,
            name,
            language,
            chosen,
            clip: None,
            locks: Vec::new(),
            switches: Switches::default(),
        }
    }

    fn model(&self) -> &Presentation {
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

    fn wrong(&self, error: &EditError) -> Fault {
        let error = ro_commands::CommandError::invalid(error);
        crate::suite::refused(&error, self.language)
    }

    /// Правка редактора. Возвращает выделение с новым объектом.
    fn commit(&mut self, edit: Result<SlidesTransaction, EditError>) -> Result<Selection, Fault> {
        let edit = edit.map_err(|error| self.wrong(&error))?;
        let chosen = edit.selection.clone().unwrap_or_default();
        let done = self.draft.commit(edit);
        done.map_err(|error| crate::suite::refused(&error, self.language))?;
        Ok(chosen)
    }

    /// Та же адресная операция, что у CLI и MCP.
    fn edit(&mut self, edit: &Edit) -> Result<(), Fault> {
        let done = self.draft.edit(edit);
        done.map(|_| ())
            .map_err(|error| crate::suite::refused(&error, self.language))
    }

    fn slide(&self, id: SlideId) -> Result<&ro_slides::Slide, Fault> {
        self.model().slide(id).map_err(|error| self.wrong(&error))
    }

    fn shape(&self, (slide, shape): At) -> Result<&ro_slides::Shape, Fault> {
        let own = self.model().shape(slide, shape);
        own.map_err(|error| self.wrong(&error))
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

    fn text_of(&self, value: &Value) -> Result<String, Fault> {
        Ok(value.to_text(self.locale())?.to_string())
    }

    fn truth(&self, value: &Value) -> Result<bool, Fault> {
        value.truth(self.locale())
    }

    fn number(&self, value: &Value) -> Result<f64, Fault> {
        value.number_in(self.locale())
    }

    fn member(&mut self, thing: &Thing, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match thing {
            Thing::Application => self.of_application(member, given),
            Thing::Presentations => self.of_presentations(member, given),
            Thing::Presentation => self.of_presentation(member, given),
            Thing::Window => self.of_window(member, given),
            Thing::View => self.of_view(member, given),
            Thing::Selection => self.of_selection(member, given),
            Thing::PageSetup => self.of_page_setup(member, given),
            Thing::Properties => self.of_properties(member, given),
            Thing::Property(own) => self.of_property(*own, member, given),
            Thing::Slides => self.of_slides(member, given),
            Thing::Slide(own) => self.of_slide(*own, member, given),
            Thing::SlideRange(own) => self.of_slide_range(own, member, given),
            Thing::Sections => self.of_sections(member, given),
            Thing::Masters => self.of_masters(member, given),
            Thing::Master(own) => self.of_master(*own, member, given),
            Thing::Layouts(own) => self.of_layouts(*own, member, given),
            Thing::Layout(own) => self.of_layout(*own, member, given),
            Thing::NotesPage(own) => self.of_notes_page(*own, member, given),
            Thing::NotesShapes(own) => self.of_notes_shapes(*own, member, given),
            Thing::NotesShape(own) => self.of_notes_shape(*own, member, given),
            Thing::NotesPicture(_) => self.of_notes_picture(member, given),
            Thing::NotesFormat(kind) => match member {
                "type" => Ok(Value::Long(*kind)),
                _ => Err(Fault::MEMBER.about(member)),
            },
            Thing::Background(own) => self.of_background(*own, member, given),
            Thing::Transition(own) => self.of_transition(*own, member, given),
            Thing::Comments(own) => self.of_comments(*own, member, given),
            Thing::Comment(slide, own) => self.of_comment((*slide, *own), member, given),
            Thing::Shapes(own) => self.of_shapes(*own, member, given),
            Thing::Placeholders(own) => self.of_placeholders(*own, member, given),
            Thing::Shape(own) => self.of_shape(*own, member, given),
            Thing::ShapeRange(slide, own) => self.of_shape_range((*slide, own), member, given),
            Thing::Placeholder(own) => self.of_placeholder(*own, member, given),
            Thing::Fill(own) => self.of_fill(own, member, given),
            Thing::Line(own) => self.of_line(*own, member, given),
            Thing::Color(own) => self.of_color(own, member, given),
            Thing::Shadow(own) => self.of_shadow(*own, member, given),
            Thing::TextFrame(own, is_new) => self.of_frame((*own, *is_new), member, given),
            Thing::Text(own, extent) => self.of_text((*own, extent), member, given),
            Thing::Pieces(own, extent, unit) => {
                self.of_pieces((*own, extent), *unit, member, given)
            }
            Thing::Font(own, extent) => self.of_font((*own, extent), member, given),
            Thing::ParagraphFormat(own, extent) => self.of_format((*own, extent), member, given),
            Thing::Bullet(own, extent) => self.of_bullet((*own, extent), member, given),
            Thing::Actions(own) => self.of_actions(own, member, given),
            Thing::Action(own) => self.of_action(own, member, given),
            Thing::Link(own) => self.of_link(own, member, given),
            Thing::Table(own) => self.of_table(*own, member, given),
            Thing::Rows(own) => self.of_rows(*own, member, given),
            Thing::Row(own, at) => self.of_row(*own, *at, member, given),
            Thing::Columns(own) => self.of_columns(*own, member, given),
            Thing::Column(own, at) => self.of_column(*own, *at, member, given),
            Thing::Cells(own, row) => self.of_cells(*own, *row, member, given),
            Thing::Cell(own) => self.of_cell(*own, member, given),
            Thing::CellShape(own) => self.of_cell_shape(*own, member, given),
            Thing::Borders(own) => self.of_borders(*own, member, given),
        }
    }

    fn change(&mut self, thing: &Thing, member: &str, value: Value) -> Result<(), Fault> {
        let value = match member {
            // Макет присваивают объектом.
            "customlayout" => value,
            _ => self.plain(&value)?,
        };
        match thing {
            Thing::Application => self.set_application(member, value),
            Thing::Presentation => self.set_presentation(member, &value),
            Thing::Window | Thing::View => self.set_window(member, value),
            Thing::Property(own) => self.set_property(*own, member, &value),
            Thing::Slide(own) => self.set_slide(*own, member, &value),
            Thing::SlideRange(all) => {
                let mut all = all.iter();
                all.try_for_each(|own| self.set_slide(*own, member, &value))
            }
            Thing::Layout(own) => self.set_layout(*own, member, &value),
            Thing::Transition(own) => self.set_transition(*own, member, &value),
            Thing::Shape(own) => self.set_shape(*own, member, &value),
            Thing::ShapeRange(slide, all) => {
                let mut all = all.iter();
                all.try_for_each(|own| self.set_shape((*slide, *own), member, &value))
            }
            Thing::Fill(own) => self.set_fill(own, member, &value),
            Thing::Line(own) => self.set_line(*own, member, &value),
            Thing::Color(own) => self.set_color(own, member, &value),
            Thing::Shadow(own) => self.set_shadow(*own, member, &value),
            Thing::TextFrame(own, is_new) => self.set_frame((*own, *is_new), member, &value),
            Thing::Text(own, extent) | Thing::Pieces(own, extent, _) => {
                self.set_text((*own, extent), member, &value)
            }
            Thing::Font(own, extent) => self.set_font((*own, extent), member, &value),
            Thing::ParagraphFormat(own, extent) => self.set_format((*own, extent), member, &value),
            Thing::Bullet(own, extent) => self.set_bullet((*own, extent), member, &value),
            Thing::Action(own) => self.set_action(own, member, &value),
            Thing::Link(own) => self.set_link(own, member, &value),
            Thing::Table(own) => self.set_table(*own, member, &value),
            Thing::Row(own, at) => self.set_row(*own, *at, member, &value),
            Thing::Column(own, at) => self.set_column(*own, *at, member, &value),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn list(&mut self, thing: &Thing) -> Result<Vec<Value>, Fault> {
        match thing {
            // Набор постоянен, даже если цикл удаляет слайды и фигуры.
            Thing::SlideRange(all) => {
                Ok(all.iter().map(|own| Thing::Slide(*own).value()).collect())
            }
            Thing::ShapeRange(slide, all) => {
                let own = all.iter().map(|own| Thing::Shape((*slide, *own)).value());
                Ok(own.collect())
            }
            Thing::Slides
            | Thing::Presentations
            | Thing::Masters
            | Thing::Layouts(_)
            | Thing::Comments(_)
            | Thing::Shapes(_)
            | Thing::NotesShapes(_)
            | Thing::Placeholders(_)
            | Thing::Text(..)
            | Thing::Pieces(..)
            | Thing::Rows(_)
            | Thing::Columns(_)
            | Thing::Cells(..) => {
                let count = self.member(thing, "count", &[])?.whole()?;
                let items = (1..=count).map(|index| {
                    let index = Given {
                        name: None,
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

impl Suite for PowerPoint {
    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault> {
        match self.of_application(name, given) {
            Ok(value) => Ok(Some(value)),
            Err(fault) if fault.number == Fault::MEMBER.number => Ok(None),
            Err(fault) => Err(fault),
        }
    }

    /// Модули слайдов называются `Slide1`: число — внутренний номер без 255.
    fn module(&mut self, name: &str) -> Option<Value> {
        let name = name.to_lowercase();
        let number: u32 = name.strip_prefix("slide")?.parse().ok()?;
        let id = SlideId(number.checked_add(255)?);
        let own = self.model().slides.iter().find(|own| own.id == id)?;
        Some(Thing::Slide(own.id).value())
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
        let member = if member.is_empty() { "item" } else { member };
        let inner = self.member(own, member, given)?;
        let inner = inner.foreign::<Thing>().ok_or(Fault::COUNT)?.clone();
        self.change(&inner, "", value)
    }

    fn items(&mut self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        self.list(thing(object)?)
    }

    fn bracket(&mut self, text: &str) -> Result<Value, Fault> {
        let found = self.global(&text.trim().to_lowercase(), &[])?;
        found.ok_or(Fault::UNKNOWN)
    }

    fn finish(mut self: Box<Self>, label: Phrase) -> Option<Plan> {
        let is_changed = self.draft.is_changed();
        let chosen = self.settled();
        if !is_changed && *self.draft.selection() == chosen {
            return None;
        }
        self.draft.select(chosen);
        Some(self.draft.into_plan(label))
    }
}
