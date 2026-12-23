//! Слайды по порядку, макеты, образцы и секции.

use std::rc::Rc;

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::{LayoutId, Selection, SlideId};

use super::thing::Thing;
use super::{Clipping, PowerPoint};
use crate::given::{arranged, given as present, needed, nothing, place, text, whole};

const EMPTY: Phrase = Phrase::new(
    "макрос ещё ничего не скопировал. Общий буфер обмена ему недоступен",
    "the macro has not copied anything yet. The system clipboard is not available to it",
);

/// Вид слайда `ppLayout…` и виды макета файла, которые ему подходят.
const LAYOUTS: [(i64, &[&str]); 22] = [
    (1, &["title"]),
    (2, &["tx", "obj"]),
    (3, &["twoColTx", "twoObj"]),
    (4, &["tbl", "obj"]),
    (5, &["txAndChart", "twoObj"]),
    (6, &["chartAndTx", "twoObj"]),
    (7, &["dgm", "obj"]),
    (8, &["chart", "obj"]),
    (9, &["txAndClipArt", "twoObj"]),
    (10, &["clipArtAndTx", "twoObj"]),
    (11, &["titleOnly"]),
    (12, &["blank"]),
    (13, &["txAndObj", "twoObj"]),
    (14, &["objAndTx", "twoObj"]),
    (15, &["objOnly"]),
    (16, &["obj"]),
    (29, &["twoObj"]),
    (32, &["cust"]),
    (33, &["secHead"]),
    (34, &["twoTxTwoObj"]),
    (35, &["objTx"]),
    (36, &["picTx"]),
];

impl PowerPoint {
    /// Номер вида слайда. Макет из другой программы — `ppLayoutCustom`.
    pub(super) fn layout_number(&self, layout: LayoutId) -> i32 {
        let own = self.model().layouts.get(layout.0 as usize);
        let own = own.map_or("", |own| own.kind.as_str());
        // Сначала точный вид: `obj` не должен стать `ppLayoutText`.
        let mut all = LAYOUTS.iter();
        let found = all.find(|(_, kinds)| kinds.first() == Some(&own));
        found.map_or(32, |(number, _)| *number as i32)
    }

    /// Макет того же образца, что у соседнего слайда.
    fn layout_like(&self, number: i64, near: Option<SlideId>) -> Result<LayoutId, Fault> {
        let mut all = LAYOUTS.iter();
        let (_, kinds) = all
            .find(|(known, _)| *known == number)
            .ok_or(Fault::ARGUMENT)?;
        let model = self.model();
        let near = near.and_then(|own| model.slide(own).ok());
        let master = near.and_then(|own| model.master_index(own)).unwrap_or(0);
        let found = kinds.iter().find_map(|kind| {
            let own = model.layouts.iter();
            own.enumerate()
                .find(|(_, own)| own.master == master && own.kind == *kind)
        });
        let (at, _) = found.ok_or_else(|| {
            self.unsupported(Phrase::new(
                "в презентации нет подходящего макета. Выберите его через CustomLayouts",
                "the presentation has no suitable layout. Choose one with CustomLayouts",
            ))
        })?;
        Ok(LayoutId(at as u32))
    }

    /// Макет, заданный объектом `CustomLayout`, номером вида или именем.
    pub(super) fn chosen_layout(
        &self,
        value: &Value,
        near: Option<SlideId>,
    ) -> Result<LayoutId, Fault> {
        if let Some(Thing::Layout(own)) = value.foreign::<Thing>() {
            return Ok(*own);
        }
        self.layout_like(value.whole()?, near)
    }

    /// Новый слайд на место с номером с единицы.
    fn insert(&mut self, index: i64, layout: &Value) -> Result<Value, Fault> {
        let count = self.model().slides.len();
        let at = usize::try_from(index)
            .ok()
            .and_then(|own| own.checked_sub(1));
        let at = at.filter(|own| *own <= count).ok_or(Fault::SUBSCRIPT)?;
        let slides = &self.model().slides;
        let after = at.checked_sub(1).map(|own| slides[own].id);
        let near = after.or_else(|| slides.first().map(|own| own.id));
        let layout = self.chosen_layout(layout, near)?;
        let edit = self.model().add_slide(after, layout);
        let own = self.commit(edit)?.slide;
        Ok(Thing::Slide(own).value())
    }

    pub(super) fn of_slides(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.model().slides.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = self.slide_at(needed(present(&index))?)?;
                Ok(Thing::Slide(own).value())
            }
            "findbyslideid" => {
                let [id] = arranged(given, ["slideid"])?;
                let id = needed(whole(&id)?)?;
                let mut all = self.model().slides.iter();
                let own = all.find(|own| i64::from(own.id.0) == id);
                Ok(Thing::Slide(own.ok_or(Fault::SUBSCRIPT)?.id).value())
            }
            "add" => {
                let [index, layout] = arranged(given, ["index", "layout"])?;
                let index = needed(whole(&index)?)?;
                self.insert(index, needed(present(&layout))?)
            }
            "addslide" => {
                let [index, layout] = arranged(given, ["index", "pcustomlayout"])?;
                let index = needed(whole(&index)?)?;
                let layout = needed(present(&layout))?;
                if !matches!(layout.foreign::<Thing>(), Some(Thing::Layout(_))) {
                    return Err(Fault::TYPE);
                }
                self.insert(index, layout)
            }
            "range" => {
                let [index] = arranged(given, ["index"])?;
                let all: Rc<[SlideId]> = match present(&index) {
                    None => self.model().slides.iter().map(|own| own.id).collect(),
                    Some(Value::Array(own)) => {
                        let own = own.items().iter();
                        own.map(|own| self.slide_at(own))
                            .collect::<Result<_, _>>()?
                    }
                    Some(own) => [self.slide_at(own)?].into(),
                };
                Ok(Thing::SlideRange(all).value())
            }
            "paste" => {
                let [index] = arranged(given, ["index"])?;
                let slides = &self.model().slides;
                let at = match whole(&index)? {
                    Some(own) => {
                        let own = usize::try_from(own).ok().and_then(|own| own.checked_sub(1));
                        own.filter(|own| *own <= slides.len())
                            .ok_or(Fault::SUBSCRIPT)?
                    }
                    None => slides.len(),
                };
                let after = at.checked_sub(1).map(|own| slides[own].id);
                self.paste_slides(after)
            }
            "insertfromfile" => Err(self.unsupported(Phrase::new(
                "макрос не читает другие файлы. Вставьте слайды из презентации через окно",
                "a macro does not read other files. Insert slides from the window",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn paste_slides(&mut self, after: Option<SlideId>) -> Result<Value, Fault> {
        let clip = match &self.clip {
            Some(Clipping::Objects(own)) if own.is_slides() => own,
            _ => return Err(self.unsupported(EMPTY)),
        };
        let known: Vec<SlideId> = self.model().slides.iter().map(|own| own.id).collect();
        let edit = self.model().paste_clip(after, clip, true);
        self.commit(edit)?;
        let own = self.model().slides.iter().map(|own| own.id);
        let own: Rc<[SlideId]> = own.filter(|own| !known.contains(own)).collect();
        Ok(Thing::SlideRange(own).value())
    }

    /// Копирует слайды в порядке показа.
    pub(super) fn copy_slides(&mut self, all: &[SlideId]) -> Result<(), Fault> {
        let model = self.model();
        let places = all.iter().map(|own| model.index_of(*own));
        let mut places: Vec<usize> = places
            .collect::<Result<_, _>>()
            .map_err(|error| self.wrong(&error))?;
        places.sort_unstable();
        // Части своего файла копия найдёт сама.
        let clip = model.clip_slides(places, &|_| None).ok_or(Fault::OBJECT)?;
        self.clip = Some(Clipping::Objects(Box::new(clip)));
        Ok(())
    }

    pub(super) fn of_slide_range(
        &mut self,
        all: &Rc<[SlideId]>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(all.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(needed(present(&index))?, all.len())?;
                Ok(Thing::Slide(all[index]).value())
            }
            "copy" | "cut" => {
                nothing(given)?;
                self.copy_slides(all)?;
                match member {
                    "cut" => self.of_slide_range(all, "delete", &[]),
                    _ => Ok(Value::Empty),
                }
            }
            "delete" => {
                nothing(given)?;
                for own in all.iter() {
                    self.of_slide(*own, "delete", &[])?;
                }
                Ok(Value::Empty)
            }
            "duplicate" => {
                nothing(given)?;
                let mut output = Vec::with_capacity(all.len());
                for own in all.iter() {
                    let edit = self.model().duplicate_slide(*own);
                    output.push(self.commit(edit)?.slide);
                }
                Ok(Thing::SlideRange(output.into()).value())
            }
            "select" => {
                let first = *all.first().ok_or(Fault::OBJECT)?;
                self.chosen = Selection::slide(first);
                Ok(Value::Empty)
            }
            // Остальное у набора из одного слайда — свойства этого слайда.
            _ => match **all {
                [own] => self.of_slide(own, member, given),
                _ => Err(self.unsupported(Phrase::new(
                    "это свойство есть только у одного слайда",
                    "only a single slide has this property",
                ))),
            },
        }
    }

    pub(super) fn of_masters(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let count = self.model().masters.len();
        match member {
            "count" => Ok(Value::count(count)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = needed(present(&index))?;
                let own = match index {
                    Value::Text(name) => {
                        let mut all = self.model().masters.iter();
                        all.position(|own| own.theme.name.eq_ignore_ascii_case(name))
                            .ok_or(Fault::SUBSCRIPT)?
                    }
                    _ => place(index, count)?,
                };
                Ok(Thing::Master(own).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_master(
        &mut self,
        own: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            // `Design.SlideMaster` — тот же объект.
            "slidemaster" => Ok(Thing::Master(own).value()),
            "" | "name" => {
                let master = self.model().masters.get(own).ok_or(Fault::SUBSCRIPT)?;
                Ok(Value::from(master.theme.name.as_str()))
            }
            "index" => Ok(Value::count(own + 1)),
            "customlayouts" => match given.is_empty() {
                true => Ok(Thing::Layouts(own).value()),
                false => self.of_layouts(own, "item", given),
            },
            "shapes" | "background" => self.of_slide(SlideId::of_master(own), member, given),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_layouts(
        &mut self,
        master: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let all = self.model().layouts.iter().enumerate();
        let mut all = all.filter(|(_, own)| own.master == master);
        match member {
            "count" => Ok(Value::count(all.count())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let found = match needed(present(&index))? {
                    Value::Text(name) => all.find(|(_, own)| own.name == **name),
                    index => {
                        let index = usize::try_from(index.whole()?).ok();
                        index
                            .and_then(|own| own.checked_sub(1))
                            .and_then(|own| all.nth(own))
                    }
                };
                let (at, _) = found.ok_or(Fault::SUBSCRIPT)?;
                Ok(Thing::Layout(LayoutId(at as u32)).value())
            }
            "add" => Err(self.unsupported(Phrase::new(
                "макеты добавляют через окно, CLI или MCP",
                "layouts are added from the window, CLI or MCP",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_layout(
        &mut self,
        own: LayoutId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let layouts = &self.model().layouts;
        let known = layouts.get(own.0 as usize).ok_or(Fault::SUBSCRIPT)?;
        let page = SlideId::of_layout(own);
        match member {
            "" | "name" => Ok(Value::from(known.name.as_str())),
            "index" => {
                let before = layouts[..own.0 as usize].iter();
                let before = before.filter(|other| other.master == known.master);
                Ok(Value::count(before.count() + 1))
            }
            "design" | "parent" => Ok(Thing::Master(known.master).value()),
            "shapes" | "background" | "followmasterbackground" => {
                self.of_slide(page, member, given)
            }
            "delete" => {
                nothing(given)?;
                let edit = self.model().remove_layout(page);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_layout(
        &mut self,
        own: LayoutId,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "name" => {
                let name = self.text_of(value)?;
                let edit = self.model().rename_layout(SlideId::of_layout(own), &name);
                self.commit(edit).map(|_| ())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Секции: `SectionProperties`. Номера с единицы.
    pub(super) fn of_sections(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let count = self.model().sections.len();
        match member {
            "count" => Ok(Value::count(count)),
            "name" | "slidescount" | "firstslide" | "sectionid" => {
                let [index] = arranged(given, ["sectionindex"])?;
                let at = place(needed(present(&index))?, count)?;
                let own = &self.model().sections[at];
                Ok(match member {
                    "name" => Value::from(own.name.as_str()),
                    "sectionid" => Value::from(own.id.as_str()),
                    "slidescount" => Value::count(own.count),
                    // У пустой секции первого слайда нет.
                    _ => match self.model().section_range(at) {
                        Some(own) if !own.is_empty() => Value::count(own.start + 1),
                        _ => Value::Long(-1),
                    },
                })
            }
            "addbeforeslide" => {
                let [index, name] = arranged(given, ["slideindex", "sectionname"])?;
                let slide = self.slide_at(needed(present(&index))?)?;
                let name = needed(text(&name, self.locale())?)?;
                let rest = Phrase::new("Раздел по умолчанию", "Default Section");
                let rest = rest.get(self.language);
                let edit = self.model().add_section(slide, &name, rest);
                self.commit(edit)?;
                let at = self.model().index_of(slide);
                let at = at.map_err(|error| self.wrong(&error))?;
                let own = self.model().section_of(at).unwrap_or(0);
                Ok(Value::count(own + 1))
            }
            "rename" => {
                let [index, name] = arranged(given, ["sectionindex", "sectionname"])?;
                let at = place(needed(present(&index))?, count)?;
                let name = needed(text(&name, self.locale())?)?;
                let edit = self.model().rename_section(at, &name);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "move" => {
                let [index, to] = arranged(given, ["sectionindex", "topos"])?;
                let at = place(needed(present(&index))?, count)?;
                let to = place(needed(present(&to))?, count)?;
                let edit = self.model().move_section(at, to);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "delete" => {
                let [index, slides] = arranged(given, ["sectionindex", "deleteslides"])?;
                let at = place(needed(present(&index))?, count)?;
                let with_slides = needed(present(&slides))?;
                if self.truth(with_slides)? {
                    let range = self.model().section_range(at).unwrap_or_default();
                    let own = self.model().slides[range].iter();
                    let own: Vec<SlideId> = own.map(|own| own.id).collect();
                    for own in own {
                        self.of_slide(own, "delete", &[])?;
                    }
                }
                let edit = self.model().remove_section(at);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "addsection" => Err(self.unsupported(Phrase::new(
                "пустую секцию не создать. Используйте AddBeforeSlide",
                "an empty section cannot be created. Use AddBeforeSlide",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}
