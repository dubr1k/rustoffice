//! Строка или изображение самой страницы PDF.

mod paragraph;

use egui::{DragValue, RichText, Ui};
use ro_i18n::Language;
use ro_pdf::{Page, Part, PdfSession};
use ro_session::DocumentId;
use ro_shell::Action;
use ro_shell::actions::ContentAction;

use super::{heading, place};
use crate::request::Request;
use crate::swatches;

/// Набираемый текст строки. В документ он входит в конце набора: каждая
/// правка проверяет запись страницы.
#[derive(Default)]
pub(super) struct Content {
    paragraph: paragraph::Editor,
    text: Option<((DocumentId, usize, usize), String)>,
}

impl Content {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        language: Language,
        session: &PdfSession,
        preview: &mut super::image::Preview<'_>,
        output: &mut Vec<Request>,
    ) {
        let page = preview.page;
        let selection = session.selection();
        let Some((part, rect)) = selection
            .part
            .and_then(|part| Some((part, page.part_rect(part)?)))
        else {
            self.text = None;
            return;
        };
        match part {
            Part::Line(line) => {
                if session.model().read_only.is_none()
                    && self
                        .paragraph
                        .show(ui, language, session, page, line, output)
                {
                    self.text = None;
                    return;
                }
                heading(ui, language.pick("Строка страницы", "Page line"));
                self.line(
                    ui,
                    language,
                    (session.id(), selection.page, line),
                    page,
                    output,
                );
                look(ui, language, page, line, output);
                place::fields(ui, language, rect, place::Free::Corner, output);
            }
            Part::Image(index) => {
                self.text = None;
                heading(ui, language.pick("Изображение страницы", "Page image"));
                let editable = session.model().read_only.is_none();
                ui.push_id((session.id(), selection.page, index), |ui| {
                    if page.angled_images.binary_search(&index).is_ok()
                        && !page.image_edits.contains_key(&index)
                    {
                        super::image::angled(ui, language, output);
                    }
                    super::image::tools(ui, language, preview, rect, output)
                });
                if !editable {
                    return;
                }
                place::fields(ui, language, rect, place::Free::Share, output);
            }
        }
        let name = match part {
            Part::Line(_) => language.pick("Удалить строку", "Delete line"),
            Part::Image(_) => language.pick("Удалить изображение", "Delete image"),
        };
        if ui.button(name).clicked() {
            output.push(Action::Delete.into());
        }
        let about = language.pick(
            "Правка меняет саму страницу, а не кладёт надпись поверх неё.",
            "This changes the page itself instead of covering it.",
        );
        ui.add(egui::Label::new(RichText::new(about).weak()).wrap());
    }

    fn line(
        &mut self,
        ui: &mut Ui,
        language: Language,
        place: (DocumentId, usize, usize),
        page: &Page,
        output: &mut Vec<Request>,
    ) {
        let Some(known) = page.text.get(place.2) else {
            return;
        };
        let known = known.text.trim();
        if self.text.as_ref().is_none_or(|(at, _)| *at != place) {
            self.text = Some((place, known.to_owned()));
        }
        let Some((_, text)) = &mut self.text else {
            return;
        };
        let title = language.pick("Текст строки", "Line text");
        let field = ro_view_kit::singleline(text)
            .id_salt(("page line", place))
            .desired_width(f32::INFINITY);
        let field = ui.add(field).accessible_name(title);
        if field.lost_focus() && text.trim() != known {
            let action = ContentAction::Text(place.1, place.2, text.clone());
            output.push(Request::Commit(Action::Content(action)));
        } else if !field.has_focus() {
            // Отмена и правка на странице меняют текст без участия поля.
            known.clone_into(text);
        }
    }
}

fn look(ui: &mut Ui, language: Language, page: &Page, line: usize, output: &mut Vec<Request>) {
    let Some(shown) = page.text.get(line) else {
        return;
    };
    let mut change = |size, color| {
        let action = ContentAction::Look { size, color };
        output.push(Request::Commit(Action::Content(action)));
    };
    ui.horizontal(|ui| {
        let label = ui.label(language.pick("Кегль", "Font size"));
        let known = shown.size();
        let mut size = known;
        let field = DragValue::new(&mut size)
            .update_while_editing(false)
            .range(1.0..=1000.0)
            .speed(0.25)
            .max_decimals(1);
        let field = ui.add(field).labelled_by(label.id);
        if field.changed() && (size - known).abs() > 0.04 {
            change(Some(size), None);
        }
    });
    if let Some(color) = swatches::plain(ui, language, 8) {
        change(None, Some(color));
    }
}
