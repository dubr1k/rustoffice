//! Шаблоны на начальном экране и в меню.

use std::path::{Path, PathBuf};

use egui::{Align2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use ro_documents::DocumentKind;
use ro_i18n::{Language, tr};
use ro_view_kit::{Icon, Kit, icon_button, paint_icon};

use crate::bar::kind_look;
use crate::request::Request;
use crate::templates::{Origin, kind, title};

const TILE: egui::Vec2 = vec2(200.0, 38.0);
const GAP: f32 = 8.0;
const DELETE: f32 = 32.0;

pub fn show(ui: &mut Ui, kit: &Kit, own: &[PathBuf], output: &mut Vec<Request>) {
    let language = kit.language;
    ui.add_space(24.0);
    ui.label(RichText::new(language.pick("Шаблоны", "Templates")).strong());
    ui.add_space(6.0);
    rows(ui, TILE.x, ro_templates::all(), |ui, template| {
        let name = template.title.get(language);
        let about = template.about.get(language);
        if tile(ui, kit, template.kind, name, about) {
            output.push(Request::Create(Origin::Ready(template)));
        }
    });
    if own.is_empty() {
        return;
    }
    ui.add_space(10.0);
    ui.label(RichText::new(language.pick("Мои шаблоны", "My templates")).strong());
    ui.add_space(6.0);
    rows(ui, TILE.x + DELETE, own, |ui, path| {
        let name = title(path);
        if tile(ui, kit, look(path), &name, &path.display().to_string()) {
            output.push(Request::Create(Origin::Own(path.clone())));
        }
        let hint = tr!(
            language,
            "Удалить шаблон «{name}»…",
            "Delete template “{name}”…"
        );
        ui.spacing_mut().item_spacing.x = 0.0;
        if icon_button(ui, Icon::Close, &hint, true).clicked() {
            output.push(Request::DeleteTemplate(path.clone()));
        }
    });
}

fn look(path: &Path) -> DocumentKind {
    kind(path).unwrap_or(DocumentKind::Writer)
}

/// Ряды плиток посередине окна. В узком окне их меньше в ряду.
fn rows<'a, T>(ui: &mut Ui, step: f32, all: &'a [T], mut draw: impl FnMut(&mut Ui, &'a T)) {
    let width = ui.available_width();
    let columns = ((width + GAP) / (step + GAP)).floor().clamp(1.0, 4.0) as usize;
    for row in all.chunks(columns) {
        let used = row.len() as f32 * (step + GAP) - GAP;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(((width - used) / 2.0).max(0.0));
            for (index, item) in row.iter().enumerate() {
                if index > 0 {
                    ui.add_space(GAP);
                }
                draw(ui, item);
            }
        });
        ui.add_space(GAP);
    }
}

fn tile(ui: &mut Ui, kit: &Kit, kind: DocumentKind, name: &str, about: &str) -> bool {
    let colors = kit.colors;
    let (icon, color) = kind_look(kind);
    let (rect, response) = ui.allocate_exact_size(TILE, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::Button,
            true,
            format!("{name}, {about}"),
        )
    });
    let is_lit = response.hovered() || response.has_focus();
    let painter = ui.painter().with_clip_rect(rect);
    let fill = if is_lit { colors.hover } else { colors.raised };
    painter.rect_filled(rect, 8.0, fill);
    let stroke = match response.has_focus() {
        true => Stroke::new(2.0, colors.focus),
        false => Stroke::new(1.0, colors.border),
    };
    painter.rect_stroke(rect, 8.0, stroke, StrokeKind::Inside);
    let mark = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(18.0, 18.0));
    paint_icon(&painter, mark, icon, colors.kind(color));
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, colors.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(TILE.x - 48.0);
    let text = painter.layout_job(job);
    let at = rect.left_center() + vec2(38.0, 0.0);
    let at = Align2::LEFT_CENTER.anchor_size(at, text.size()).min;
    painter.galley(at, text, colors.text);
    response.on_hover_text(about).clicked()
}

/// Вложенное меню с готовыми и своими шаблонами.
pub fn menu(ui: &mut Ui, language: Language, own: &[PathBuf], output: &mut Vec<Request>) {
    ui.menu_button(
        language.pick("По шаблону", "From a template"),
        |ui| {
            ui.set_max_width(320.0);
            let mut last = None;
            for template in ro_templates::all() {
                if last.is_some_and(|last| last != template.kind) {
                    ui.separator();
                }
                last = Some(template.kind);
                let button = ui.button(template.title.get(language));
                if button.on_hover_text(template.about.get(language)).clicked() {
                    output.push(Request::Create(Origin::Ready(template)));
                    ui.close();
                }
            }
            if !own.is_empty() {
                ui.separator();
            }
            for path in own {
                let button = ui.add(egui::Button::new(title(path)).truncate());
                if button.on_hover_text(path.display().to_string()).clicked() {
                    output.push(Request::Create(Origin::Own(path.clone())));
                    ui.close();
                }
            }
        },
    );
}
