//! Один слайд: порядок, макет, заметки, переход и примечания.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_commands::Edit;
use ro_i18n::Phrase;
use ro_slides::{
    CommentEdit, CommentId, Selection, SlideId, ThreadEdit, Transition, TransitionKind,
};

use super::thing::{Home, Painted, Thing};
use super::{PowerPoint, state};
use crate::given::{arranged, given as present, needed, nothing, place, text, whole};

const MOTION: Phrase = Phrase::new(
    "анимацию макрос не меняет. Задайте её на вкладке показа",
    "a macro does not change animation. Set it on the slide show tab",
);
/// Переходы, номера которых есть у `EntryEffect`.
const EFFECTS: [(i64, Option<TransitionKind>); 4] = [
    (0, None),
    (
        257,
        Some(TransitionKind::Cut {
            through_black: false,
        }),
    ),
    (
        1793,
        Some(TransitionKind::Fade {
            through_black: true,
        }),
    ),
    (
        3849,
        Some(TransitionKind::Fade {
            through_black: false,
        }),
    ),
];

/// Имя, которое PowerPoint даёт слайду сам.
pub(super) fn name(id: SlideId) -> String {
    format!("Slide{}", id.0.saturating_sub(255))
}

impl PowerPoint {
    fn index(&self, own: SlideId) -> Result<usize, Fault> {
        let at = self.model().index_of(own);
        at.map_err(|error| self.wrong(&error))
    }

    pub(super) fn of_slide(
        &mut self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let slide = self.slide(own)?;
        match member {
            "shapes" => match given.is_empty() {
                true => Ok(Thing::Shapes(own).value()),
                false => self.of_shapes(own, "item", given),
            },
            "" | "name" => Ok(Value::from(name(own).as_str())),
            "slideid" => Ok(Value::Long(
                i32::try_from(own.0).map_err(|_| Fault::OVERFLOW)?,
            )),
            "slideindex" | "slidenumber" => Ok(Value::count(self.index(own)? + 1)),
            "layout" => Ok(Value::Long(self.layout_number(slide.layout))),
            "customlayout" => Ok(Thing::Layout(slide.layout).value()),
            "master" | "design" => {
                let at = self.model().master_index(slide).unwrap_or(0);
                Ok(Thing::Master(at).value())
            }
            "parent" => Ok(Thing::Presentation.value()),
            "sectionindex" => {
                let own = self.model().section_of(self.index(own)?);
                Ok(Value::count(own.map_or(0, |own| own + 1)))
            }
            "hasnotespage" => Ok(state(Some(!slide.notes.is_empty()))),
            "notespage" => Ok(Thing::NotesPage(own).value()),
            "background" => Ok(Thing::Background(own).value()),
            "followmasterbackground" => Ok(state(Some(slide.background.is_none()))),
            "displaymastershapes" => Ok(state(Some(slide.shows_master))),
            "slideshowtransition" => Ok(Thing::Transition(own).value()),
            "comments" => match given.is_empty() {
                true => Ok(Thing::Comments(own).value()),
                false => self.of_comments(own, "item", given),
            },
            "delete" => {
                nothing(given)?;
                let edit = self.model().remove_slide(own);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "duplicate" | "copy" | "cut" => self.of_slide_range(&[own].into(), member, given),
            "select" => {
                self.index(own)?;
                self.chosen = Selection::slide(own);
                Ok(Value::Empty)
            }
            "moveto" => {
                let [to] = arranged(given, ["topos"])?;
                let to = place(needed(present(&to))?, self.model().slides.len())?;
                let edit = self.model().move_slide(own, to);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "movetosectionstart" => {
                let [to] = arranged(given, ["tosection"])?;
                let to = place(needed(present(&to))?, self.model().sections.len())?;
                let edit = self.model().move_slide_into(own, 0, to);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "timeline" => Err(self.unsupported(MOTION)),
            "export" => Err(self.unsupported(Phrase::new(
                "макрос не записывает файлы. Сохраните слайд через экспорт",
                "a macro does not write files. Save the slide with export",
            ))),
            "tags" | "headersfooters" | "hyperlinks" | "themecolorscheme" | "colorscheme"
            | "customerdata" => Err(self.unsupported(Phrase::new(
                "эта часть слайда макросу пока недоступна",
                "this part of the slide is not available to macros yet",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_slide(
        &mut self,
        own: SlideId,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let edit = match member {
            "layout" | "customlayout" => {
                let layout = self.chosen_layout(value, Some(own))?;
                self.model().set_layout(own, layout)
            }
            "followmasterbackground" => match self.truth(value)? {
                true => self.model().set_background(own, None),
                // Свой фон появится, когда ему зададут заливку.
                false => {
                    let known = self.slide(own)?;
                    let known = self.model().background(known).cloned();
                    self.model().set_background(own, known)
                }
            },
            "name" => {
                return Err(self.unsupported(Phrase::new(
                    "имя слайда не меняется: назовите его заголовок",
                    "the slide name cannot be changed: set its title instead",
                )));
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.commit(edit).map(|_| ())
    }

    /// Страница заметок: на ней одна фигура с текстом докладчика.
    pub(super) fn of_notes_page(
        &mut self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "shapes" => match given.is_empty() {
                true => Ok(Thing::NotesShapes(own).value()),
                false => self.of_notes_shapes(own, "item", given),
            },
            "count" => Ok(Value::Long(1)),
            "item" => Ok(Thing::NotesPage(own).value()),
            "parent" => Ok(Thing::Slide(own).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Первая фигура страницы заметок в PowerPoint — эскиз слайда, вторая —
    /// текст. Код обращается ко второй, поэтому номера сохранены.
    pub(super) fn of_notes_shapes(
        &mut self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(2)),
            "placeholders" if given.is_empty() => Ok(Thing::NotesShapes(own).value()),
            "" | "item" | "placeholders" => {
                let [index] = arranged(given, ["index"])?;
                match needed(present(&index))? {
                    Value::Text(_) => Ok(Thing::NotesShape(own).value()),
                    index => match index.whole()? {
                        1 => Ok(Thing::NotesPicture(own).value()),
                        2 => Ok(Thing::NotesShape(own).value()),
                        _ => Err(Fault::SUBSCRIPT),
                    },
                }
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_notes_shape(
        &mut self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        match member {
            "" | "name" => Ok(Value::from("Notes Placeholder 2")),
            "type" => Ok(Value::Long(14)),
            "hastextframe" => Ok(state(Some(true))),
            "textframe" => Ok(Thing::TextFrame(Home::Notes(own), false).value()),
            "textframe2" => Ok(Thing::TextFrame(Home::Notes(own), true).value()),
            "placeholderformat" => Ok(Thing::NotesFormat(2).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Эскиз слайда на странице заметок. Текста у него нет.
    pub(super) fn of_notes_picture(&self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        nothing(given)?;
        match member {
            "" | "name" => Ok(Value::from("Slide Image Placeholder 1")),
            "type" => Ok(Value::Long(14)),
            "hastextframe" => Ok(state(Some(false))),
            "placeholderformat" => Ok(Thing::NotesFormat(1).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_background(
        &self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        match member {
            "fill" => Ok(Thing::Fill(Painted::Background(own)).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_transition(
        &mut self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let slide = self.slide(own)?;
        let known = slide.transition.as_ref();
        match member {
            "hidden" => Ok(state(Some(slide.hidden))),
            "advanceonclick" => Ok(state(Some(known.is_none_or(|own| own.on_click)))),
            "advanceontime" => Ok(state(Some(known.is_some_and(|own| own.after.is_some())))),
            "advancetime" => {
                let own = known.and_then(|own| own.after).unwrap_or(0);
                Ok(Value::Single((f64::from(own) / 1000.0) as f32))
            }
            "duration" => {
                let own = known.map_or(0, |own| own.duration);
                Ok(Value::Single((f64::from(own) / 1000.0) as f32))
            }
            "entryeffect" => {
                let own = known.and_then(|own| own.kind);
                let mut all = EFFECTS.iter();
                let found = all.find(|(_, kind)| *kind == own);
                // Для остальных переходов номера нет: `ppEffectMixed`.
                Ok(Value::Long(found.map_or(-2, |(number, _)| *number as i32)))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_transition(
        &mut self,
        own: SlideId,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if member == "hidden" {
            let hidden = self.truth(value)?;
            self.index(own)?;
            let edit = self.model().set_hidden(own, hidden);
            return self.commit(Ok(edit)).map(|_| ());
        }
        let time = |own: f64| match (0.0..=86_400.0).contains(&own) {
            true => Ok((own * 1000.0).round() as u32),
            false => Err(Fault::ARGUMENT),
        };
        let known = self.slide(own)?.transition.clone();
        let mut next = known.unwrap_or(Transition {
            kind: None,
            duration: 0,
            on_click: true,
            after: None,
            steps: Vec::new(),
        });
        match member {
            "advanceonclick" => next.on_click = self.truth(value)?,
            "advanceontime" => {
                next.after = match self.truth(value)? {
                    true => Some(next.after.unwrap_or(0)),
                    false => None,
                }
            }
            // Время действует и до `AdvanceOnTime = True`: код пишет их в любом
            // порядке.
            "advancetime" => next.after = Some(time(self.number(value)?)?),
            "duration" => next.duration = time(self.number(value)?)?,
            "speed" => {
                next.duration = match value.whole()? {
                    1 => 1500,
                    2 => 1000,
                    3 => 500,
                    _ => return Err(Fault::ARGUMENT),
                }
            }
            "entryeffect" => {
                let number = value.whole()?;
                let mut all = EFFECTS.iter();
                let found = all.find(|(known, _)| *known == number).ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "этот переход макросу недоступен. Доступны ppEffectNone, ppEffectCut, ppEffectFade и ppEffectFadeSmoothly",
                        "this transition is not available to macros. Use ppEffectNone, ppEffectCut, ppEffectFade or ppEffectFadeSmoothly",
                    ))
                })?;
                next.kind = found.1;
                if next.duration == 0 {
                    next.duration = 700;
                }
            }
            "loopsounduntilnext" | "soundeffect" => {
                return Err(self.unsupported(Phrase::new(
                    "звук перехода макрос не меняет",
                    "a macro does not change the transition sound",
                )));
            }
            _ => return Err(Fault::MEMBER.about(member)),
        }
        let edit = self.model().set_transition(own, Some(next), false);
        self.commit(edit).map(|_| ())
    }

    pub(super) fn of_comments(
        &mut self,
        own: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let all = &self.slide(own)?.comments;
        match member {
            "count" => Ok(Value::count(all.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let at = place(needed(present(&index))?, all.len())?;
                Ok(Thing::Comment(own, all[at].thread.id()).value())
            }
            "add" | "add2" => {
                let [_, _, author, _, text_, _, _] = arranged(
                    given,
                    [
                        "left",
                        "top",
                        "author",
                        "authorinitials",
                        "text",
                        "providerid",
                        "userid",
                    ],
                )?;
                let edit = Edit::AddComment {
                    at: own.to_string(),
                    find: None,
                    text: needed(text(&text_, self.locale())?)?.replace('\r', "\n"),
                    author: text(&author, self.locale())?.filter(|own| !own.is_empty()),
                };
                self.edit(&edit)?;
                let last = self.slide(own)?.comments.last().ok_or(Fault::OBJECT)?;
                Ok(Thing::Comment(own, last.thread.id()).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_comment(
        &mut self,
        (slide, id): (SlideId, CommentId),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.slide(slide)?.comment(id).ok_or(Fault::OBJECT)?;
        let remark = &own.thread.remark;
        match member {
            "" | "text" => Ok(Value::from(remark.text.replace('\n', "\r").as_str())),
            "author" => Ok(Value::from(remark.signature.author.as_str())),
            "authorinitials" => {
                let words = remark.signature.author.split_whitespace();
                let own: String = words.filter_map(|own| own.chars().next()).collect();
                Ok(Value::from(own.as_str()))
            }
            "left" | "top" => {
                let (x, y) = own.place(self.slide(slide)?);
                Ok(super::points(if member == "left" { x } else { y }))
            }
            "replies" => {
                let [index] = arranged(given, ["index"])?;
                let replies = &own.thread.replies;
                match whole(&index)? {
                    // Без номера — их число: отдельного набора ответов нет.
                    None => Ok(Value::count(replies.len())),
                    Some(_) => {
                        let at = place(&index, replies.len())?;
                        Ok(Value::from(replies[at].text.as_str()))
                    }
                }
            }
            "delete" => {
                nothing(given)?;
                let edit = CommentEdit::Thread(ThreadEdit::Remove(id));
                let edit = self.model().edit_comments(slide, &edit);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}
