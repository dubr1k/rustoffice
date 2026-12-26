//! Итоговый и исходный вид: документ, в котором решены все исправления. Он
//! только для чтения, правят документ с пометками.

use egui::{Frame, Margin, Ui};
use ro_session::{DocumentId, Revision};
use ro_view_kit::Kit;
use ro_writer::{Document, EditError, ReviewView, Selection, WriterSession};

use crate::view::{WriterShown, WriterView};

pub(crate) struct Preview {
    stamp: (DocumentId, Revision, bool),
    session: WriterSession,
    view: WriterView,
    /// Выделения документа и вида, которые соответствуют друг другу.
    linked: (Selection, Selection),
}

fn mapped(
    selection: Selection,
    place: impl Fn(ro_writer::Position) -> ro_writer::Position,
) -> Selection {
    Selection {
        anchor: place(selection.anchor),
        head: place(selection.head),
    }
}

impl Preview {
    fn new(session: &WriterSession, accept: bool, view: WriterView) -> Result<Self, EditError> {
        let document = session.model().without_revisions(accept)?;
        let mut output = Self {
            stamp: (session.id(), session.revision(), accept),
            session: WriterSession::new(document),
            view,
            linked: Default::default(),
        };
        output.follow(session, accept);
        Ok(output)
    }

    /// Показывает место, которое выделено в документе.
    fn follow(&mut self, session: &WriterSession, accept: bool) {
        let known = |document: &Document, at| {
            let place = session.model().place_shown(accept, at).unwrap_or(at);
            document.clamp(place)
        };
        let own = *session.selection();
        let shown = mapped(own, |at| known(self.session.model(), at));
        self.session.select(shown);
        self.linked = (own, shown);
    }
}

impl WriterView {
    /// Рисует выбранный вид без исправлений. `None` — исправлений нет, и
    /// виды не отличаются.
    pub(crate) fn preview<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut WriterSession,
        zoom: f32,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> Option<Result<WriterShown, EditError>> {
        let accept = self.review.accepts()?;
        if !session.model().has_revisions() {
            self.preview = None;
            return None;
        }
        let stamp = (session.id(), session.revision(), accept);
        let mut preview = match self.preview.take() {
            Some(known) if known.stamp == stamp => known,
            known => {
                let view = known.map(|known| known.view).unwrap_or_default();
                match Preview::new(session, accept, view) {
                    Ok(preview) => Box::new(preview),
                    Err(reason) => return Some(Err(reason)),
                }
            }
        };
        if preview.linked.0 != *session.selection() {
            preview.follow(session, accept);
        }
        self.preview_bar(ui, kit);
        preview.view.formatting_marks = self.formatting_marks;
        preview.view.fit = self.fit;
        let shown = preview
            .view
            .show(ui, kit, &mut preview.session, zoom, false, resource);
        self.fit = preview.view.fit;
        let selection = *preview.session.selection();
        if preview.linked.1 != selection {
            let own = mapped(selection, |at| session.model().place_behind(accept, at));
            session.select(own);
            self.seen = Some(own);
            preview.linked = (own, selection);
        }
        self.preview = Some(preview);
        Some(Ok(shown))
    }

    fn preview_bar(&mut self, ui: &mut Ui, kit: &Kit) {
        let language = kit.language;
        let title = match self.review {
            ReviewView::Original => language.pick(
                "Исходный вид: до исправлений, только чтение",
                "Original: before the changes, read only",
            ),
            _ => language.pick(
                "Итоговый вид: исправления приняты, только чтение",
                "Final: changes accepted, read only",
            ),
        };
        let bar = Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(Margin::symmetric(8, 4));
        bar.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(title);
                let back = language.pick("Показать исправления", "Show changes");
                if ui.button(back).clicked() {
                    self.review = ReviewView::Markup;
                }
            });
        });
    }

    /// Вёрстка и выделение для статистики должны принадлежать одному виду.
    /// При смене документа, правке или переключении режима старый вид устарел.
    pub fn statistics_source<'a>(
        &'a self,
        session: &'a WriterSession,
    ) -> (&'a Self, &'a WriterSession) {
        if let Some(accept) = self.review.accepts()
            && let Some(preview) = &self.preview
            && preview.stamp == (session.id(), session.revision(), accept)
        {
            (&preview.view, &preview.session)
        } else {
            (self, session)
        }
    }

    /// Выделенный текст вида без исправлений. `None` — показан сам документ.
    pub fn preview_text(&self) -> Option<String> {
        self.review.accepts()?;
        let session = &self.preview.as_ref()?.session;
        Some(session.model().selected_text(session.selection()))
    }
}
