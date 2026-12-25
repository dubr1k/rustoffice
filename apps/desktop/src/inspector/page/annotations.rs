//! Пометки всех страниц. В списке хранятся только позиции текущей ревизии.

use egui::{Button, Key, ScrollArea, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::{Annotation, PdfSession};
use ro_session::{DocumentId, Revision};

use super::{heading, kind};
use crate::request::Request;

#[derive(Default)]
pub(super) struct List {
    known: Option<(DocumentId, Revision)>,
    filter: String,
    matches: Vec<(usize, usize)>,
}

impl List {
    fn refresh(&mut self, session: &PdfSession) {
        let query = self.filter.trim();
        self.matches.clear();
        for (page, sheet) in session.model().pages.iter().enumerate() {
            for (index, mark) in sheet.annotations.iter().enumerate() {
                if query.is_empty()
                    || ro_text::find(&mark.contents, query, 0).is_some()
                    || ro_text::find(&mark.author, query, 0).is_some()
                {
                    self.matches.push((page, index));
                }
            }
        }
        self.known = Some((session.id(), session.revision()));
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        language: Language,
        session: &PdfSession,
        output: &mut Vec<Request>,
    ) {
        let document = session.id();
        let switched = self.known.is_none_or(|(id, _)| id != document);
        if switched {
            self.filter.clear();
        }
        if self.known != Some((document, session.revision())) {
            self.refresh(session);
        }
        if self.matches.is_empty() && self.filter.is_empty() {
            return;
        }
        heading(
            ui,
            language.pick("Пометки документа", "Document annotations"),
        );
        let hint = language.pick("Текст или автор", "Text or author");
        let input = ro_view_kit::singleline(&mut self.filter)
            .id_salt(("annotation filter", document))
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .char_limit(256);
        let field = ui.add(input).accessible_name(hint);
        if field.changed() {
            self.refresh(session);
        }
        let count = self.matches.len();
        if count == 0 {
            ui.weak(language.pick("Пометки не найдены", "No matching annotations"));
            return;
        }
        let pages = &session.model().pages;
        let pick = |page: usize, index: usize| {
            Request::PickAnnotation(document, page, pages[page].annotations[index].id)
        };
        if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
            let (page, index) = self.matches[0];
            output.push(pick(page, index));
        }
        let height = ui.spacing().interact_size.y.max(26.);
        let mut list = ScrollArea::vertical()
            .id_salt(("pdf annotations", document))
            .max_height(5. * height)
            .auto_shrink([false, true]);
        if switched || field.changed() {
            list = list.vertical_scroll_offset(0.);
        }
        list.show_rows(ui, height, count, |ui, rows| {
            for &(page, index) in &self.matches[rows] {
                let mark = &pages[page].annotations[index];
                let selected = session.selection().page == page
                    && session.selection().annotation == Some(mark.id);
                let label = title(language, page + 1, mark);
                let button = Button::selectable(selected, &label).truncate();
                let row = ui.add_sized([ui.available_width(), height], button);
                if row.on_hover_text(label).clicked() {
                    output.push(pick(page, index));
                }
            }
        });
    }
}

/// Ограничиваем подпись в списке. Целиком текст виден при выборе пометки.
fn title(language: Language, page: usize, mark: &Annotation) -> String {
    let kind = kind(mark.kind, language);
    let mut line = tr!(language, "Стр. {page} · {kind}", "P. {page} · {kind}");
    for value in [mark.contents.trim(), mark.author.trim()] {
        if !value.is_empty() {
            line.push_str(" · ");
            line.extend(
                value
                    .chars()
                    .take(160)
                    .map(|c| if c.is_control() { ' ' } else { c }),
            );
        }
    }
    line
}
