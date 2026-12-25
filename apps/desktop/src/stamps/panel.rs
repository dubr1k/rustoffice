//! Панель рисунков с явным добавлением, вставкой и удалением из списка.

use egui::{Button, Color32, Label, RichText, Sense, Ui, vec2};
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_pdf_view::PdfView;
use ro_shell::Tab;

use super::{BLOCKED, Entry, Graphic, Stamps, imprint, owned};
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
        if !editable && self.saved.is_empty() {
            return;
        }
        let title = l.pick("Подписи и штампы", "Signatures and stamps");
        let mut remove = None;
        egui::CollapsingHeader::new(title)
            .id_salt(("pdf signatures", tab.id()))
            .default_open(false)
            .show(ui, |ui| {
                ui.weak(l.pick(
                    "Рисунки без цифрового сертификата. Список хранится в памяти до выхода из RustOffice.",
                    "Drawings without a digital certificate. The list stays in memory until you quit RustOffice.",
                ));
                if editable {
                    ui.weak(l.pick(
                        "Выделите место на странице или вставьте по центру.",
                        "Select an area or insert at page center.",
                    ));
                    if let Some(id) = self.templates(ui, l) {
                        output.push(Request::InsertStamp(tab.target(), current, id));
                    }
                    self.signature_field(ui, l);
                    if let Some(mark) = chosen {
                        let blocked = page.may_hide_data(&mark.rect);
                        let remember = l.pick("Запомнить рисунок", "Remember drawing");
                        if ui.add_enabled(!blocked, Button::new(remember)).clicked() {
                            self.warning = self.remember(page, mark, l).err();
                        }
                        if blocked {
                            warning(ui, BLOCKED.get(l));
                        }
                    }
                    if let Some(reason) = self.warning {
                        warning(ui, reason.get(l));
                    }
                }
                let count = self.saved.len();
                if count > 0 {
                    ui.strong(tr!(l, "Мои рисунки ({count})", "My drawings ({count})"));
                }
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
    }

    fn templates(&mut self, ui: &mut Ui, l: Language) -> Option<u64> {
        let mut selected = None;
        ui.horizontal_wrapped(|ui| {
            for (title, color) in imprint::TEMPLATES {
                let name = title.get(l);
                let frame = egui::Stroke::new(1.0, ro_view_kit::rgb(color));
                let button = Button::new(name).stroke(frame);
                let tip = l.pick("Вставить штамп", "Insert stamp");
                if ui.add(button).on_hover_text(tip).clicked() {
                    let result = self.prepare(name, color);
                    self.warning = result.err();
                    selected = result.ok();
                }
            }
        });
        selected
    }

    fn signature_field(&mut self, ui: &mut Ui, l: Language) {
        let title = l.pick("Подпись с клавиатуры", "Typed signature");
        let hint = l.pick("Имя или инициалы", "Name or initials");
        ui.label(title);
        // Лишний знак оставляем для проверки, чтобы не создать обрезанную подпись.
        let field = ro_view_kit::singleline(&mut self.typed)
            .hint_text(hint)
            .char_limit(imprint::MAX_CHARS + 1)
            .desired_width(f32::INFINITY);
        if ui.add(field).accessible_name(title).changed() {
            self.warning = None;
        }
        let remember = Button::new(l.pick("Добавить подпись в список", "Add signature to list"));
        if ui
            .add_enabled(!self.typed.trim().is_empty(), remember)
            .clicked()
        {
            self.warning = self.save_signature().err();
        }
    }
}

fn warning(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).color(ui.visuals().error_fg_color)).wrap());
}

impl Entry {
    fn preview(&self, ui: &mut Ui, l: Language) {
        match &self.graphic {
            Graphic::Signature(_, text) => {
                ui.label(RichText::new(text).italics().size(17.));
            }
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
