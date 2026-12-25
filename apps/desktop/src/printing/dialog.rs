//! Окно печати: слева страница, справа параметры.

use egui::{
    Button, Color32, ComboBox, Context, DragValue, Grid, Id, Key, Modal, Modifiers, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use ro_documents::DocumentKind;
use ro_export::Layout;
use ro_i18n::{Language, tr};
use ro_print::{Job, Printer, Sides};
use ro_view_kit::Kit;

use super::{PAUSE, Printing, State, Wish};

/// Наибольшее место для страницы.
pub(super) const PREVIEW: Vec2 = vec2(420.0, 520.0);
const OPTIONS: f32 = 280.0;

fn sides_name(sides: Sides, language: Language) -> &'static str {
    match sides {
        Sides::One => language.pick("На одной стороне", "One side"),
        Sides::LongEdge => language.pick("На двух, по длинному краю", "Both sides, long edge"),
        Sides::ShortEdge => language.pick("На двух, по короткому краю", "Both sides, short edge"),
    }
}

impl Printing {
    /// `None` — окно остаётся открытым.
    pub(super) fn show(&mut self, ctx: &Context, kit: &Kit) -> Option<Wish> {
        let language = kit.language;
        let mut wish = None;
        // Клавиши листают страницы, пока курсор не в поле.
        if !ctx.text_edit_focused() {
            let pages = [(Key::PageUp, -1), (Key::PageDown, 1)];
            for (key, step) in pages {
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                    self.turn(step);
                }
            }
        }
        // В узком окне номер страницы занимает отдельную строку под кнопками.
        let room = ctx.content_rect().size() - vec2(OPTIONS + 100.0, 204.0);
        let preview = PREVIEW.min(room).max(vec2(140.0, 180.0));
        let style = ctx.global_style();
        let frame = egui::Frame::popup(&style).inner_margin(18.0);
        let modal = Modal::new(Id::unique("printing")).frame(frame);
        let shown = modal.show(ctx, |ui| {
            let title = &self.title;
            let title = tr!(language, "Печать «{title}»", "Print “{title}”");
            ui.set_max_width(preview.x + OPTIONS + 24.0);
            ui.add(egui::Label::new(RichText::new(title).size(17.0).strong()).truncate());
            ui.add_space(10.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(preview.x);
                    self.page(ui, kit, preview);
                    self.pager(ui, language);
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width(OPTIONS);
                    egui::ScrollArea::vertical()
                        .max_height(preview.y + 48.)
                        .show(ui, |ui| self.options(ui, kit));
                });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let is_ready = self.proof().is_some();
                let native = cfg!(target_os = "macos");
                let can_print = is_ready && (native || self.chosen().is_some());
                let button = Button::new(if native {
                    language.pick("Печать в macOS…", "Print in macOS…")
                } else {
                    language.pick("Печать", "Print")
                });
                let button = ui.add_enabled(can_print, button);
                let is_fresh = ui.memory(|memory| memory.focused().is_none());
                if can_print && is_fresh {
                    button.request_focus();
                }
                if button.clicked() {
                    wish = Some(Wish::Print);
                }
                let button = Button::new(language.pick("Сохранить в PDF…", "Save as PDF…"));
                if ui.add_enabled(is_ready, button).clicked() {
                    wish = Some(Wish::Save);
                }
                if ui.button(language.pick("Отмена", "Cancel")).clicked() {
                    wish = Some(Wish::Close);
                }
            });
        });
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if wish.is_none() && (escape || shown.should_close()) {
            wish = Some(Wish::Close);
        }
        wish
    }

    fn count(&self) -> usize {
        match &self.state {
            State::Ready(proof) => proof.sizes.len(),
            _ => 0,
        }
    }

    fn turn(&mut self, step: isize) {
        let last = self.count().saturating_sub(1);
        self.shown = self.shown.saturating_add_signed(step).min(last);
    }

    fn page(&self, ui: &mut Ui, kit: &Kit, room: Vec2) {
        let language = kit.language;
        let (area, response) = ui.allocate_exact_size(room, Sense::hover());
        let message = |ui: &mut Ui, text: &str, color: Color32| {
            let area = area.shrink(16.0);
            let label = egui::Label::new(RichText::new(text).color(color)).wrap();
            ui.put(area, label);
        };
        let proof = match &self.state {
            State::Waiting => {
                let text = language.pick("Страницы готовятся…", "Preparing the pages…");
                return message(ui, text, kit.colors.weak);
            }
            State::Failed(reason) => {
                let reason = crate::dialogs::sentence(reason);
                return message(ui, &reason, kit.colors.error);
            }
            State::Ready(proof) => proof,
        };
        let Some((width, height)) = proof.sizes.get(self.shown).copied() else {
            return;
        };
        let size = vec2(width.max(1.0), height.max(1.0));
        let scale = (room.x / size.x).min(room.y / size.y);
        let place = Rect::from_center_size(area.center(), size * scale);
        let painter = ui.painter();
        painter.rect_filled(place, 0.0, Color32::WHITE);
        if let Some((page, picture)) = &self.picture
            && *page == self.shown
        {
            let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            painter.image(picture.id(), place, whole, Color32::WHITE);
        }
        let edge = Stroke::new(1.0, Color32::GRAY);
        painter.rect_stroke(place, 0.0, edge, StrokeKind::Outside);
        let name = self.position(language);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name.as_str()));
    }

    fn position(&self, language: Language) -> String {
        let (page, count) = (self.shown + 1, self.count());
        tr!(
            language,
            "Страница {page} из {count}",
            "Page {page} of {count}"
        )
    }

    fn pager(&mut self, ui: &mut Ui, language: Language) {
        let count = self.count();
        ui.horizontal_wrapped(|ui| {
            let back = Button::new(language.pick("Назад", "Back"));
            if ui.add_enabled(self.shown > 0, back).clicked() {
                self.turn(-1);
            }
            let next = Button::new(language.pick("Дальше", "Next"));
            if ui.add_enabled(self.shown + 1 < count, next).clicked() {
                self.turn(1);
            }
            if count > 0 {
                ui.add(egui::Label::new(self.position(language)).extend());
            }
        });
    }

    fn options(&mut self, ui: &mut Ui, kit: &Kit) {
        let language = kit.language;
        let native = cfg!(target_os = "macos");
        if native {
            ui.label(language.pick(
                "Принтер, копии и двусторонняя печать выбираются в системном окне macOS.",
                "Choose a printer, copies and two-sided printing in the macOS print panel.",
            ));
            if self.panel_failed {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    language.pick(
                        "Не удалось открыть окно печати. Повторите попытку или сохраните PDF.",
                        "Could not open the print panel. Retry or save a PDF.",
                    ),
                );
            }
        } else {
            self.printers(ui, kit);
        }
        Grid::new("printing")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                if !native {
                    let label = ui.label(language.pick("Копий", "Copies"));
                    let copies = DragValue::new(&mut self.copies).range(1..=Job::MAX_COPIES);
                    ui.add(copies).labelled_by(label.id);
                    ui.end_row();
                }
                let name = match self.kind {
                    DocumentKind::Slides => language.pick("Слайды", "Slides"),
                    _ => language.pick("Страницы", "Pages"),
                };
                let label = ui.label(name);
                let field = ro_view_kit::singleline(&mut self.choice.pages)
                    .hint_text(language.pick("все или 1-3, 5", "all or 1-3, 5"))
                    .desired_width(130.0);
                if ui.add(field).labelled_by(label.id).changed() {
                    self.prepare_at = ui.input(|input| input.time) + PAUSE;
                }
                ui.end_row();
            });
        ui.add_space(8.0);
        if !native {
            let label = ui.label(language.pick("Стороны листа", "Sides"));
            ComboBox::from_id_salt("printing-sides")
                .width(OPTIONS - 20.0)
                .selected_text(sides_name(self.sides, language))
                .show_ui(ui, |ui| {
                    for sides in [Sides::One, Sides::LongEdge, Sides::ShortEdge] {
                        ui.selectable_value(&mut self.sides, sides, sides_name(sides, language));
                    }
                })
                .response
                .labelled_by(label.id);
        }
        if self.kind == DocumentKind::Slides {
            ui.add_space(8.0);
            let label = ui.label(language.pick("Раскладка", "Layout"));
            ComboBox::from_id_salt("printing-layout")
                .width(OPTIONS - 20.0)
                .selected_text(self.choice.layout.name().get(language))
                .show_ui(ui, |ui| {
                    for layout in Layout::ALL {
                        let name = layout.name().get(language);
                        ui.selectable_value(&mut self.choice.layout, layout, name);
                    }
                })
                .response
                .labelled_by(label.id);
        }
        if self.kind == DocumentKind::Sheets {
            ui.add_space(8.0);
            ui.small(language.pick(
                "Поля, масштаб и область печати задаёт раздел «Печать листа» на панели свойств.",
                "Margins, scale and the print area are set in “Sheet printing” in the properties panel.",
            ));
        }
    }

    fn printers(&mut self, ui: &mut Ui, kit: &Kit) {
        let language = kit.language;
        let label = ui.label(language.pick("Принтер", "Printer"));
        let list: &[Printer] = match &self.printers {
            None => {
                ui.weak(language.pick("Поиск принтеров…", "Looking for printers…"));
                return;
            }
            Some(Err(reason)) => {
                let reason = RichText::new(crate::dialogs::sentence(reason));
                ui.add(egui::Label::new(reason.color(kit.colors.warning)).wrap());
                return;
            }
            Some(Ok(list)) => list,
        };
        let Some(chosen) = list.get(self.printer) else {
            ui.weak(language.pick(
                "Принтеров нет. Документ можно сохранить в PDF.",
                "There are no printers. The document can be saved as PDF.",
            ));
            return;
        };
        let mut index = self.printer;
        ComboBox::from_id_salt("printing-printer")
            .width(OPTIONS - 20.0)
            .selected_text(&chosen.name)
            .show_ui(ui, |ui| {
                for (number, printer) in list.iter().enumerate() {
                    ui.selectable_value(&mut index, number, &printer.name);
                }
            })
            .response
            .labelled_by(label.id);
        self.printer = index;
        ui.add_space(8.0);
    }
}
