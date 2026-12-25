//! Панель рисунков с явным добавлением, вставкой и удалением из списка.

use egui::{Button, Color32, Label, RichText, Sense, Ui, vec2};
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_pdf_view::PdfView;
use ro_shell::Tab;

use super::{BLOCKED, Entry, Graphic, Stamps, owned};
use crate::request::Request;

impl Stamps {
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        tab: &Tab,
        view: Option<&PdfView>,
        output: &mut Vec<Request>,
    ) {
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        if view.is_some_and(|view| view.review.is_some()) {
            return;
        }
        let session = &opened.session;
        let selection = session.selection();
        let pages = &session.model().pages;
        let current = view.map_or(selection.page, |view| view.paste_page(selection));
        let Some(page) = pages.get(current) else {
            return;
        };
        let editable = tab.document.read_only().is_none();
        let chosen = selection
            .annotation
            .filter(|_| selection.page == current && editable)
            .and_then(|id| page.annotations.iter().find(|mark| mark.id == id))
            .filter(|mark| owned(mark));
        if chosen.is_none() && self.saved.is_empty() {
            self.warning = None;
            return;
        }
        let title = l.pick("Подписи и штампы", "Signatures and stamps");
        ui.label(RichText::new(title).strong());
        ui.weak(l.pick(
            "Рисунок без цифрового сертификата. Список хранится только в памяти до выхода из RustOffice.",
            "A drawing without a digital certificate. This list stays in memory only until you quit RustOffice.",
        ));
        if let Some(mark) = chosen {
            let blocked = page.may_hide_data(&mark.rect);
            let remember = l.pick("Запомнить рисунок", "Remember drawing");
            if ui.add_enabled(!blocked, Button::new(remember)).clicked() {
                self.warning = self.remember(page, mark, l).err();
            }
            if let Some(warning) = blocked.then_some(BLOCKED).or(self.warning) {
                ui.add(
                    Label::new(RichText::new(warning.get(l)).color(ui.visuals().error_fg_color))
                        .wrap(),
                );
            }
        } else {
            self.warning = None;
        }
        if self.saved.is_empty() {
            ui.separator();
            return;
        }
        let count = self.saved.len();
        let label = tr!(l, "Мои рисунки ({count})", "My drawings ({count})");
        let mut remove = None;
        egui::CollapsingHeader::new(label)
            .id_salt(("pdf stamps", tab.id()))
            .default_open(true)
            .show(ui, |ui| {
                ui.weak(l.pick(
                    "Выделите место на странице или вставьте по центру. Название можно изменить.",
                    "Select an area or insert at page center. You can rename each drawing.",
                ));
                for (index, entry) in self.saved.iter_mut().enumerate() {
                    ui.push_id(entry.id, |ui| {
                        ui.separator();
                        entry.preview(ui, l);
                        let title = l.pick("Название рисунка", "Drawing name");
                        let field = ro_view_kit::singleline(&mut entry.name)
                            .hint_text(title)
                            .char_limit(64)
                            .desired_width(f32::INFINITY);
                        ui.add(field).accessible_name(title);
                        ui.horizontal_wrapped(|ui| {
                            let insert = l.pick("Вставить", "Insert");
                            if ui.add_enabled(editable, Button::new(insert)).clicked() {
                                output.push(Request::InsertStamp(tab.target(), current, entry.id));
                            }
                            if ui
                                .button(l.pick("Удалить из списка", "Remove from list"))
                                .clicked()
                            {
                                remove = Some(index);
                            }
                        });
                    });
                }
            });
        if let Some(index) = remove {
            self.saved.remove(index);
            self.warning = None;
        }
        ui.separator();
    }
}

impl Entry {
    fn preview(&self, ui: &mut Ui, l: Language) {
        match &self.graphic {
            Graphic::Image(picture) => {
                let (w, h) = (picture.width, picture.height);
                ui.weak(tr!(l, "Изображение · {w} × {h}", "Image · {w} × {h}"));
            }
            Graphic::Ink(ink, [r, g, b]) => {
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                if !ui.is_rect_visible(area) {
                    return;
                }
                let paint = ui.painter_at(area);
                paint.rect_filled(area, 4., Color32::WHITE);
                let (w, h) = self.size;
                let scale = ((area.width() - 6.) / w).min((area.height() - 6.) / h);
                let origin = area.center() - vec2(w, h) * scale * 0.5;
                let pen =
                    egui::Stroke::new((ink.width * scale).max(0.7), Color32::from_rgb(*r, *g, *b));
                // Полигон в миниатюре упрощён. В документ идут все исходные точки.
                for stroke in ink.strokes.iter().take(128) {
                    let step = stroke.len().div_ceil(96).max(1);
                    let position = |point: &ro_pdf::Point| origin + vec2(point.x, point.y) * scale;
                    if let [point] = stroke.as_slice() {
                        paint.circle_filled(position(point), pen.width / 2., pen.color);
                    } else if let Some(last) = stroke.last() {
                        let points = stroke
                            .iter()
                            .step_by(step)
                            .chain([last])
                            .map(position)
                            .collect::<Vec<_>>();
                        paint.add(egui::Shape::line(points, pen));
                    }
                }
            }
        }
    }
}
