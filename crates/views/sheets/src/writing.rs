//! Набор текста прямо в фигуре листа.

use egui::{Id, Ui};
use ro_sheets::figures::FigureChange;
use ro_sheets::{EditError, FigureEdit, FigureId, SheetsSession};
use ro_view_kit::{FieldEnd, FieldPlace, FigureField, Kit};

use crate::picture::ObjectId;
use crate::view::{Areas, SheetsView, commit};

pub(crate) struct Writing {
    pub id: FigureId,
    field: FigureField,
}

impl SheetsView {
    /// Начинает правку текста фигуры. У линий и групп текста не меняют.
    pub(crate) fn write_in(
        &mut self,
        session: &SheetsSession,
        id: FigureId,
        typed: Option<&str>,
    ) -> bool {
        let Some((_, own)) = session.model().figure(id) else {
            return false;
        };
        if !own.art.is_writable() {
            return false;
        }
        self.writing = Some(Writing {
            id,
            field: FigureField::new(own.art.text() + typed.unwrap_or_default()),
        });
        true
    }

    /// Записывает набранный текст.
    pub(crate) fn finish_writing(&mut self, session: &mut SheetsSession) -> Result<(), EditError> {
        let Some(own) = self.writing.take() else {
            return Ok(());
        };
        let known = session.model().figure(own.id);
        if known.is_none_or(|(_, known)| known.art.text() == own.field.text) {
            return Ok(());
        }
        let change = FigureChange {
            text: Some(own.field.text),
            ..FigureChange::default()
        };
        let edit = FigureEdit::Change(Box::new(change));
        let edit = session.model().edit_figure(own.id, &edit);
        commit(session, edit)
    }

    /// Поле поверх фигуры. Esc и щелчок мимо заканчивают набор.
    pub(crate) fn figure_editor(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut SheetsSession,
        (areas, scale): (&Areas, f32),
        grid: Id,
    ) -> Result<(), EditError> {
        let Some(id) = self.writing.as_ref().map(|own| own.id) else {
            return Ok(());
        };
        let sheet = session.selection().sheet;
        let known = session.model().figure(id);
        let Some((_, own)) = known.filter(|(home, _)| *home == sheet) else {
            return self.finish_writing(session);
        };
        let rect = self.figure_rect(own, scale);
        let rect = rect.translate(areas.cells.min.to_vec2());
        let size = own.art.figure().and_then(|own| own.body.as_ref());
        let size = size.map_or(11.0, |body| body.style().size as f32 / 100.0);
        let name = own.name.clone();
        let Some(writing) = &mut self.writing else {
            return Ok(());
        };
        let place = FieldPlace {
            id: grid.with(("figure", id.0)),
            name: &name,
            rect,
            clip: areas.cells,
            size: size * scale,
        };
        let Some(end) = writing.field.show(ui, kit, &place) else {
            return Ok(());
        };
        self.picked = Some(ObjectId::Figure(id));
        self.finish_writing(session)?;
        if end == FieldEnd::Escape {
            ui.memory_mut(|memory| memory.request_focus(grid));
        }
        ui.ctx().request_repaint();
        Ok(())
    }

    /// Выбирает фигуру, которую только что вставили, и открывает в пустой
    /// надписи набор текста.
    pub(crate) fn greet_figure(&mut self, session: &SheetsSession) {
        let next = session.model().free_figure();
        let known = self.known_figures.replace((session.id(), next));
        let is_added = known == Some((session.id(), next.wrapping_sub(1)));
        let id = FigureId(next.wrapping_sub(1));
        let sheet = session.selection().sheet;
        let mut all = session.model().figures(sheet).iter();
        let Some(own) = all.find(|own| own.id == id).filter(|_| is_added) else {
            return;
        };
        self.picked = Some(ObjectId::Figure(id));
        if own.art.awaits_text() {
            self.write_in(session, id, None);
        }
    }
}
