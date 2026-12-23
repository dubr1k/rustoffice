//! Программа, презентация, окно и выделение.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_commands::Edit;
use ro_i18n::Phrase;
use ro_slides::properties::Property;
use ro_slides::{Selection, SlideId};

use super::thing::{Extent, Home, Thing};
use super::{PowerPoint, points};
use crate::given::{arranged, given as present, needed, nothing};
use crate::properties;

const FILES: Phrase = Phrase::new(
    "макрос не открывает, не создаёт и не сохраняет файлы. Сохраните презентацию сами после его работы",
    "a macro does not open, create or save files. Save the presentation yourself after it finishes",
);
const SYSTEM: Phrase = Phrase::new(
    "макрос не может управлять программой: запускать показ, менять меню и закрывать окно",
    "a macro cannot control the program: start a show, change menus or close the window",
);

/// Настройки, которые макрос меняет и возвращает. На презентацию они не влияют.
fn switch(member: &str) -> Option<Value> {
    Some(match member {
        "visible" => Value::Long(-1),
        "displayalerts" => Value::Long(1),
        "caption" => Value::from(""),
        "windowstate" => Value::Long(1),
        "viewtype" | "view.type" => Value::Long(9),
        "view.zoom" => Value::Long(100),
        "view.zoomtofit" => Value::Long(-1),
        _ => return None,
    })
}

impl PowerPoint {
    pub(super) fn of_application(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "application" | "parent" => Ok(Thing::Application.value()),
            "" | "name" => Ok(Value::from("Microsoft PowerPoint")),
            "version" | "build" => Ok(Value::from("16.0")),
            // Сведения о компьютере макросу не сообщаются.
            "path" => Ok(Value::from("")),
            "activepresentation" => Ok(Thing::Presentation.value()),
            "presentations" => match given.is_empty() {
                true => Ok(Thing::Presentations.value()),
                false => self.of_presentations("item", given),
            },
            "activewindow" | "windows" => Ok(Thing::Window.value()),
            "active" => Ok(Value::Long(-1)),
            "activate" => Ok(Value::Empty),
            "quit" | "slideshowwindows" | "commandbars" | "filedialog" | "vbe" | "addins"
            | "comaddins" | "showstartupdialog" => Err(self.unsupported(SYSTEM)),
            _ => match switch(member) {
                Some(value) => Ok(self.switches.get(member).unwrap_or(value)),
                None => Err(Fault::MEMBER.about(member)),
            },
        }
    }

    pub(super) fn set_application(&mut self, member: &str, value: Value) -> Result<(), Fault> {
        if switch(member).is_none() {
            return Err(Fault::MEMBER.about(member));
        }
        self.switches.set(member, value);
        Ok(())
    }

    pub(super) fn of_presentations(
        &mut self,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(1)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let is_own = match needed(present(&index))? {
                    Value::Text(own) => own.to_lowercase() == self.name.to_lowercase(),
                    own => own.whole()? == 1,
                };
                match is_own {
                    true => Ok(Thing::Presentation.value()),
                    false => Err(Fault::SUBSCRIPT),
                }
            }
            "add" | "open" | "open2007" => Err(self.unsupported(FILES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_presentation(
        &mut self,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "" | "name" | "fullname" => Ok(Value::from(self.name.as_str())),
            // Где лежит файл, макросу знать не нужно.
            "path" => Ok(Value::from("")),
            "application" | "parent" => Ok(Thing::Application.value()),
            "slides" => match given.is_empty() {
                true => Ok(Thing::Slides.value()),
                false => self.of_slides("item", given),
            },
            "pagesetup" => Ok(Thing::PageSetup.value()),
            "slidemaster" => Ok(Thing::Master(0).value()),
            "designs" => match given.is_empty() {
                true => Ok(Thing::Masters.value()),
                false => self.of_masters("item", given),
            },
            "sectionproperties" => Ok(Thing::Sections.value()),
            "builtindocumentproperties" => match given.is_empty() {
                true => Ok(Thing::Properties.value()),
                false => self.of_properties("item", given),
            },
            "windows" => Ok(Thing::Window.value()),
            "saved" => Ok(super::state(Some(!self.draft.is_changed()))),
            "readonly" | "final" => Ok(super::state(Some(false))),
            "hasvbproject" => Ok(Value::Boolean(true)),
            "save"
            | "saveas"
            | "savecopyas"
            | "saveas2"
            | "close"
            | "exportasfixedformat"
            | "export"
            | "printout"
            | "newwindow"
            | "createvideo"
            | "applytemplate"
            | "applytheme"
            | "followhyperlink" => Err(self.unsupported(FILES)),
            "slideshowsettings" | "slideshowwindow" => Err(self.unsupported(SYSTEM)),
            "tags"
            | "customdocumentproperties"
            | "customxmlparts"
            | "notesmaster"
            | "handoutmaster"
            | "titlemaster" => Err(self.unsupported(Phrase::new(
                "эта часть презентации макросу пока недоступна",
                "this part of the presentation is not available to macros yet",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_presentation(&mut self, member: &str, _: &Value) -> Result<(), Fault> {
        match member {
            // Признак сохранения принадлежит окну: молча сбросить его нельзя.
            "saved" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_page_setup(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        nothing(given)?;
        let model = self.model();
        match member {
            "slidewidth" => Ok(points(model.width)),
            "slideheight" => Ok(points(model.height)),
            "slideorientation" => Ok(Value::Long(if model.width >= model.height { 2 } else { 1 })),
            "firstslidenumber" => Ok(Value::Long(1)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_properties(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = properties::find(needed(present(&index))?)?;
                Ok(Thing::Property(own).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_property(
        &mut self,
        own: Property,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        match member {
            "" | "value" => Ok(Value::from(self.model().properties.get(own))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_property(
        &mut self,
        own: Property,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if !matches!(member, "" | "value") {
            return Err(Fault::MEMBER.about(member));
        }
        let edit = properties::edit(own, self.text_of(value)?);
        self.edit(&Edit::SetProperties(edit))
    }

    pub(super) fn of_window(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "" | "item" | "activepane" | "panes" => Ok(Thing::Window.value()),
            "count" => Ok(Value::Long(1)),
            "view" => Ok(Thing::View.value()),
            "selection" => {
                nothing(given)?;
                Ok(Thing::Selection.value())
            }
            "presentation" => Ok(Thing::Presentation.value()),
            "activate" => Ok(Value::Empty),
            "viewtype" | "caption" | "windowstate" => self.of_application(member, given),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_view(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "slide" => {
                let own = self.settled().slide;
                self.slide(own)?;
                Ok(Thing::Slide(own).value())
            }
            "gotoslide" => {
                let [index] = arranged(given, ["index"])?;
                let slide = self.slide_at(needed(present(&index))?)?;
                self.chosen = Selection::slide(slide);
                Ok(Value::Empty)
            }
            "paste" => {
                nothing(given)?;
                let slide = self.settled().slide;
                self.of_shapes(slide, "paste", &[])
            }
            "type" | "zoom" | "zoomtofit" => self.of_application(&format!("view.{member}"), given),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_window(&mut self, member: &str, value: Value) -> Result<(), Fault> {
        match member {
            "type" | "zoom" | "zoomtofit" => self.set_application(&format!("view.{member}"), value),
            _ => self.set_application(member, value),
        }
    }

    /// Выделение, в котором не осталось удалённого.
    pub(super) fn settled(&self) -> Selection {
        let model = self.model();
        let Ok(slide) = model.slide(self.chosen.slide) else {
            let first = model.slides.first();
            return first.map_or_else(Selection::default, |own| Selection::slide(own.id));
        };
        let mut all = self.chosen.all();
        all.retain(|own| slide.shape(*own).is_ok());
        if all.len() != self.chosen.all().len() {
            return match all.is_empty() {
                true => Selection::slide(slide.id),
                false => Selection::many(slide.id, all),
            };
        }
        // Текст мог стать короче выделения.
        let mut chosen = self.chosen.clone();
        if let (Some(place), Some(span)) = (chosen.place(), chosen.text) {
            let own = model.paragraphs(place).ok();
            let is_known = own.is_some_and(|own| {
                [span.anchor, span.head].iter().all(|at| {
                    let line = own.get(at.paragraph);
                    line.is_some_and(|line| line.text().is_char_boundary(at.offset))
                })
            });
            if !is_known {
                chosen.text = None;
            }
        }
        chosen
    }

    pub(super) fn of_selection(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let own = self.settled();
        match member {
            "type" => {
                nothing(given)?;
                Ok(Value::Long(match (&own.text, &own.shape) {
                    (Some(_), _) => 3,
                    (None, Some(_)) => 2,
                    (None, None) => 1,
                }))
            }
            "sliderange" => {
                self.slide(own.slide)?;
                let all = Thing::SlideRange([own.slide].into());
                match given.is_empty() {
                    true => Ok(all.value()),
                    false => self.member(&all, "item", given),
                }
            }
            "shaperange" => {
                let shapes = own.all();
                if shapes.is_empty() {
                    return Err(self.unsupported(Phrase::new(
                        "на слайде ничего не выделено",
                        "nothing is selected on the slide",
                    )));
                }
                let all = Thing::ShapeRange(own.slide, shapes.into());
                match given.is_empty() {
                    true => Ok(all.value()),
                    false => self.member(&all, "item", given),
                }
            }
            "textrange" | "textrange2" => {
                nothing(given)?;
                let (Some(place), Some(span)) = (own.place(), own.text) else {
                    return Err(
                        self.unsupported(Phrase::new("текст не выделен", "no text is selected"))
                    );
                };
                let home = Home::Place(place);
                let lines = self.lines(home)?;
                let start = super::text::linear(&lines, span.start());
                let end = super::text::linear(&lines, span.end());
                Ok(Thing::Text(home, Extent::new(start, end)).value())
            }
            "unselect" => {
                nothing(given)?;
                self.chosen = Selection::slide(own.slide);
                Ok(Value::Empty)
            }
            "copy" | "cut" | "delete" => {
                nothing(given)?;
                let all = own.all();
                let target = match all.is_empty() {
                    true => Thing::Slide(own.slide),
                    false => Thing::ShapeRange(own.slide, all.into()),
                };
                self.member(&target, member, &[])
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Слайд по номеру с единицы или по имени.
    pub(super) fn slide_at(&self, index: &Value) -> Result<SlideId, Fault> {
        let slides = &self.model().slides;
        if let Value::Text(name) = index {
            let mut all = slides.iter();
            let own = all.find(|own| super::slide::name(own.id).eq_ignore_ascii_case(name));
            return own.map(|own| own.id).ok_or(Fault::SUBSCRIPT);
        }
        Ok(slides[crate::given::place(index, slides.len())?].id)
    }
}
