//! Вставка, заполнение и настройка элементов управления.

use std::ops::Range;
use std::sync::Arc;

use ro_i18n::Phrase;

use super::{Binding, Control, ControlKind, ControlValue, PROMPT_COLOR, PlacedControl, wake};
use crate::commands::typing_format;
use crate::{
    Document, EditError, Fragment, Operation, ParagraphId, Position, RevisionMark, Selection,
    TextFormat, WriterTransaction,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlEdit {
    /// Новый элемент вместо выделения или у курсора.
    Insert(Box<Control>),
    Fill(u32, ControlValue),
    /// Новые настройки элемента с тем же номером.
    Change(Box<Control>),
    /// Снимает элемент, его текст остаётся.
    Remove(u32),
    Select(u32),
}

fn replacement(paragraph: ParagraphId, range: Range<usize>, with: Fragment) -> Operation {
    Operation::Replace {
        paragraph,
        range,
        with,
    }
}

/// Подсказка серым цветом.
fn dim(format: &mut TextFormat) {
    wake(format);
    format.color = Some(PROMPT_COLOR);
}

impl Document {
    pub fn edit_controls(
        &self,
        selection: &Selection,
        edit: &ControlEdit,
    ) -> Result<WriterTransaction, EditError> {
        match edit {
            ControlEdit::Insert(control) => self.insert_control(selection, control),
            ControlEdit::Fill(id, value) => self.fill_control(*id, value),
            ControlEdit::Change(control) => self.change_control(control),
            ControlEdit::Remove(id) => self.remove_control(*id),
            ControlEdit::Select(id) => {
                let known = self.places(*id)?.swap_remove(0);
                let label = Phrase::new("Переход к элементу", "Go to control");
                Ok(WriterTransaction::new(label, Vec::new()).select(known.selection()))
            }
        }
    }

    /// Места элемента: копия текста повторяет его номер.
    fn places(&self, id: u32) -> Result<Vec<PlacedControl>, EditError> {
        let mut known = self.controls();
        known.retain(|own| own.control.id == id);
        match known.is_empty() {
            true => Err(EditError::NoControl),
            false => Ok(known),
        }
    }

    /// Ставит элемент. Выделенный текст становится значением текстового.
    pub fn insert_control(
        &self,
        selection: &Selection,
        control: &Control,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        control.check()?;
        let (start, end) = self.ordered(selection);
        if start.paragraph != end.paragraph {
            return Err(EditError::Structure(Phrase::new(
                "элемент управления стоит внутри одного абзаца",
                "a control stays within one paragraph",
            )));
        }
        let content = &self.paragraph(start.paragraph)?.content;
        let chosen = content.slice(start.offset..end.offset)?;
        let is_inside = content.format_before(start.offset).control.is_some()
            && content.format_after(start.offset).control.is_some();
        let mut runs = chosen.runs().iter();
        if is_inside || runs.any(|run| run.format.control.is_some()) {
            return Err(EditError::Structure(Phrase::new(
                "здесь уже есть элемент управления",
                "there is already a control here",
            )));
        }
        // Часть ссылки или исправления нельзя охватить, не разорвав их.
        let is_mixed = chosen
            .runs()
            .iter()
            .any(|run| run.format.link.is_some() || run.format.revision.is_some());
        if is_mixed || (!chosen.is_empty() && !chosen.objects().is_empty()) {
            return Err(EditError::Structure(Phrase::new(
                "выделите обычный текст без ссылок, исправлений и объектов",
                "select plain text without links, tracked changes or objects",
            )));
        }
        let language = self.surroundings.language;
        let known = self.controls().into_iter().map(|own| own.control.id).max();
        let mut control = Control {
            id: known.map_or(0, |last| last.saturating_add(1)),
            binding: Binding::None,
            ..control.clone()
        };
        control.prompt = control.prompt.filter(|prompt| !prompt.trim().is_empty());
        if control.prompt.is_none() {
            control.prompt = control.kind.prompt(language);
        }
        let label = Phrase::new("Элемент управления", "Content control");
        let length = content.len();
        if !chosen.is_empty() && control.kind.is_text() {
            let control = Arc::new(control);
            let with = chosen.restyle(|format| format.control = Some(control.clone()));
            let step = replacement(start.paragraph, start.offset..end.offset, with);
            return Ok(WriterTransaction::single(label, step));
        }
        let mut format = TextFormat {
            link: None,
            control: None,
            // Подсказку Word исправлением не считает.
            revision: None,
            ..typing_format(self, content, start.offset)
        };
        let plain = format.clone();
        let text = match &control.kind {
            ControlKind::Check(own) => match own.is_on {
                true => own.on.clone(),
                false => own.off.clone(),
            },
            _ => {
                dim(&mut format);
                control.prompt.clone().unwrap_or_default()
            }
        };
        format.control = Some(Arc::new(control));
        let mut with = Fragment::plain(&text, format);
        let range = start.offset..start.offset + with.len();
        // Без пробела за элементом в конце абзаца нельзя продолжить текст.
        if end.offset == length {
            with.push_text(" ", plain);
        }
        let step = replacement(start.paragraph, start.offset..end.offset, with);
        Ok(
            WriterTransaction::single(label, step)
                .select(Selection::within(start.paragraph, range)),
        )
    }

    /// Заполняет элемент. Прежнее значение текста остаётся исправлением, если
    /// их запись включена.
    pub fn fill_control(
        &self,
        id: u32,
        value: &ControlValue,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let places = self.places(id)?;
        let control = places[0].control.clone();
        if control.is_locked {
            return Err(EditError::Structure(Phrase::new(
                "содержимое элемента защищено от изменений",
                "the control's content is locked",
            )));
        }
        if control.binding == Binding::Properties {
            return Err(EditError::Structure(Phrase::new(
                "значение берётся из свойств документа, измените их",
                "the value comes from the document properties; change them instead",
            )));
        }
        let language = self.surroundings.language;
        let (kind, text) = control.kind.filled(value, language)?;
        let mut control = Control {
            kind,
            ..(*control).clone()
        };
        if text.is_none() && control.prompt.is_none() {
            control.prompt = control.kind.prompt(language);
        }
        let is_empty = text.is_none();
        let text = text.or(control.prompt.clone()).unwrap_or_default();
        let control = Arc::new(control);
        let label = Phrase::new("Заполнение элемента", "Fill in control");
        let mut model = self.clone();
        let mut steps = Vec::new();
        // С конца: места впереди не сдвигаются.
        for place in places.into_iter().rev() {
            let step = model.fill_place(&place, &control, &text, is_empty)?;
            for operation in &step {
                model.run(operation)?;
            }
            steps.extend(step);
        }
        Ok(WriterTransaction::new(label, steps))
    }

    fn fill_place(
        &self,
        place: &PlacedControl,
        control: &Arc<Control>,
        text: &str,
        is_empty: bool,
    ) -> Result<Vec<Operation>, EditError> {
        let content = &self.paragraph(place.paragraph)?.content;
        let was_empty = place.is_empty();
        let old = content.slice(place.range.clone())?;
        let mut look = content.format_after(place.range.start);
        look.control = Some(control.clone());
        look.revision = None;
        match (is_empty, was_empty) {
            (true, _) => dim(&mut look),
            (false, true) => wake(&mut look),
            _ => {}
        }
        let is_tracked = self.tracks_changes && control.kind.is_text() && !is_empty && !was_empty;
        if !is_tracked {
            let mut with = old.only(crate::review::is_deleted)?;
            with = with.restyle(|format| format.control = Some(control.clone()));
            with.extend(Fragment::plain(text, look));
            return Ok(vec![replacement(
                place.paragraph,
                place.range.clone(),
                with,
            )]);
        }
        let at = |offset| Position::new(place.paragraph, offset);
        let ends = (at(place.range.start), at(place.range.end));
        let edit = self.beside_deleted(ends, |document, at| {
            let content = &document.paragraph(at.paragraph)?.content;
            let format = TextFormat {
                revision: document.inserted_mark(content, at.offset),
                ..look
            };
            let with = Fragment::plain(text, format);
            let step = replacement(at.paragraph, at.offset..at.offset, with);
            Ok(WriterTransaction::single(
                Phrase::new("Заполнение элемента", "Fill in control"),
                step,
            ))
        })?;
        Ok(edit.operations)
    }

    /// Меняет настройки. Показанное значение приводится к ним.
    pub fn change_control(&self, control: &Control) -> Result<WriterTransaction, EditError> {
        self.refuse_protected()?;
        self.check_body()?;
        control.check()?;
        let places = self.places(control.id)?;
        let was_empty = places[0].is_empty();
        let language = self.surroundings.language;
        let text = match (&control.kind, was_empty) {
            (ControlKind::Check(own), _) => Some(match own.is_on {
                true => own.on.clone(),
                false => own.off.clone(),
            }),
            (_, true) => Some(control.prompt.clone().unwrap_or_default()),
            (ControlKind::Date(own), false) => {
                let day = own.day.clone().map(ControlValue::Text);
                match day {
                    Some(day) => control.kind.filled(&day, language)?.1,
                    None => None,
                }
            }
            _ => None,
        };
        let text = text.filter(|text| !text.is_empty());
        let own = Arc::new(control.clone());
        let mut steps = Vec::new();
        for place in places.iter().rev() {
            let content = &self.paragraph(place.paragraph)?.content;
            let old = content.slice(place.range.clone())?;
            let with = match text.as_ref().filter(|text| **text != place.text) {
                Some(text) => {
                    let look = TextFormat {
                        control: Some(own.clone()),
                        revision: None::<RevisionMark>,
                        ..content.format_after(place.range.start)
                    };
                    Fragment::plain(text, look)
                }
                None => old.restyle(|format| format.control = Some(own.clone())),
            };
            steps.push(replacement(place.paragraph, place.range.clone(), with));
        }
        let label = Phrase::new("Настройка элемента", "Control settings");
        Ok(WriterTransaction::new(label, steps))
    }

    pub fn remove_control(&self, id: u32) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let places = self.places(id)?;
        if places[0].control.is_fixed {
            return Err(EditError::Structure(Phrase::new(
                "элемент защищён от удаления",
                "the control is protected from deletion",
            )));
        }
        let mut steps = Vec::new();
        for place in places.iter().rev() {
            let content = &self.paragraph(place.paragraph)?.content;
            // Подсказка без элемента — лишний текст.
            let with = match place.is_empty() {
                true => Fragment::default(),
                false => {
                    let old = content.slice(place.range.clone())?;
                    old.restyle(|format| format.control = None)
                }
            };
            steps.push(replacement(place.paragraph, place.range.clone(), with));
        }
        let label = Phrase::new("Снятие элемента", "Remove control");
        Ok(WriterTransaction::new(label, steps))
    }

    /// Ставит набранный текст на место подсказки.
    pub(crate) fn type_over_prompt(&self, place: &PlacedControl, text: &str) -> WriterTransaction {
        let mut format = self
            .paragraph(place.paragraph)
            .map(|own| own.content.format_after(place.range.start))
            .unwrap_or_default();
        wake(&mut format);
        let with = Fragment::plain(
            &text.replace("\r\n", " ").replace(['\n', '\r'], " "),
            format,
        );
        let end = Position::new(place.paragraph, place.range.start + with.len());
        let step = replacement(place.paragraph, place.range.clone(), with);
        WriterTransaction::single(Phrase::new("Ввод текста", "Typing"), step)
            .select(Selection::caret(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Choice, WriterSession};

    fn session() -> WriterSession {
        WriterSession::new(Document::from_lines(["Имя: "]))
    }

    fn insert(session: &mut WriterSession, kind: ControlKind) -> u32 {
        let end = session.model().paragraphs()[0].len();
        let place = Selection::caret(Position::new(ParagraphId(0), end));
        let control = Control {
            kind,
            tag: "field".into(),
            ..Control::default()
        };
        let edit = session.model().insert_control(&place, &control).unwrap();
        session.commit(edit).unwrap();
        session.model().controls().last().unwrap().control.id
    }

    fn text(session: &WriterSession) -> String {
        session.model().paragraphs()[0].text().to_owned()
    }

    #[test]
    fn a_prompt_gives_way_to_typing_and_returns() {
        let mut session = session();
        let id = insert(&mut session, ControlKind::Text);
        let place = session.model().controls().remove(0);
        assert!(place.is_empty());
        let caret = Selection::caret(Position::new(place.paragraph, place.range.start + 1));
        let edit = session.model().insert_text(&caret, "Ира").unwrap();
        session.commit(edit).unwrap();
        assert_eq!(text(&session), "Имя: Ира ");
        let edit = session.model().fill_control(id, &ControlValue::Empty);
        session.commit(edit.unwrap()).unwrap();
        assert!(session.model().controls()[0].is_empty());
        let edit = session.model().remove_control(id).unwrap();
        session.commit(edit).unwrap();
        assert_eq!(text(&session), "Имя:  ");
    }

    #[test]
    fn lists_and_dates_accept_only_their_values() {
        let mut session = session();
        let items = vec![Choice::new("Да"), Choice::new("Нет")];
        let is_open = false;
        let id = insert(&mut session, ControlKind::List { items, is_open });
        let value = |text: &str| ControlValue::Text(text.into());
        assert!(session.model().fill_control(id, &value("Может")).is_err());
        let edit = session.model().fill_control(id, &value("да")).unwrap();
        session.commit(edit).unwrap();
        let date = insert(&mut session, ControlKind::Date(Default::default()));
        let edit = session.model().fill_control(date, &value("2026-12-22"));
        session.commit(edit.unwrap()).unwrap();
        let check = insert(&mut session, ControlKind::Check(Default::default()));
        let edit = session
            .model()
            .fill_control(check, &ControlValue::Check(true));
        session.commit(edit.unwrap()).unwrap();
        assert_eq!(text(&session), "Имя: Да 22.12.2026 ☒ ");
    }
}
