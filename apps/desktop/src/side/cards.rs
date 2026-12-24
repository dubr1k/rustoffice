//! Одинаковая геометрия миниатюр, подписи и фокуса клавиатуры.
use egui::{Align, Color32, Layout, Rect, Response, ScrollArea, Sense, StrokeKind, Ui, Vec2, vec2};
use ro_view_kit::Kit;

use crate::{request::Request, views::View};
use ro_documents::OpenDocument;
use ro_shell::Tab;

pub(super) fn height(ui: &Ui, landscape: bool) -> f32 {
    let width = (ui.available_width() - 24.).max(60.);
    let ratio = if landscape { 0.62 } else { 1.25 };
    (width * ratio).min(360.).ceil() + caption_height(ui) + 18.
}

fn caption_height(ui: &Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Body).ceil() + 6.
}

pub(super) fn card(
    ui: &mut Ui,
    kit: &Kit,
    name: &str,
    selected: bool,
    height: f32,
    size: Vec2,
    sense: Sense,
) -> (Response, Rect) {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::ListItem, true, selected, name)
    });
    let colors = kit.colors;
    let outer = row.shrink2(vec2(1., 2.));
    if selected || response.hovered() {
        ui.painter().rect_filled(
            outer,
            6.,
            if selected {
                colors.selection
            } else {
                colors.hover
            },
        );
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(outer, 6., (1.5, colors.focus), StrokeKind::Inside);
    }
    let mut inner = outer.shrink2(vec2(9., 6.));
    let mut label = inner;
    label.min.y = label.bottom() - caption_height(ui);
    inner.max.y = label.top() - 3.;
    let mut line = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(label)
            .layout(Layout::left_to_right(Align::Center)),
    );
    line.add(
        egui::Label::new(egui::RichText::new(name).color(colors.text))
            .truncate()
            .selectable(false),
    );
    let size = size.max(Vec2::splat(0.01));
    let fit = (inner.width() / size.x).min(inner.height() / size.y);
    let area = Rect::from_center_size(inner.center(), size * fit);
    ui.painter().rect_filled(area, 0., Color32::WHITE);
    let border = if selected {
        (2., colors.focus)
    } else {
        (1., colors.border)
    };
    ui.painter()
        .rect_stroke(area, 0., border, StrokeKind::Outside);
    (response.on_hover_text(name), area)
}

pub(super) fn writer(
    ui: &mut Ui,
    kit: &mut Kit,
    tab: &Tab,
    view: &mut View,
    output: &mut Vec<Request>,
) {
    let (OpenDocument::Writer(opened), View::Writer(view)) = (&tab.document, view) else {
        return;
    };
    let session = &opened.session;
    let current = view.prepare_thumbnails(ui, kit, session, tab.zoom());
    let height = height(ui, false);
    let resource = |name: &str| opened.file.resource(name);
    ui.spacing_mut().item_spacing.y = 0.;
    let id = ui.scope_id().with("writer-pages");
    let reveal = ui.data_mut(|d| {
        let old = d.get_temp::<(usize, f32)>(id);
        d.insert_temp(id, (current, height));
        old != Some((current, height))
    });
    let mut area = ScrollArea::vertical().id_salt(id).auto_shrink(false);
    if reveal {
        area = area.vertical_scroll_offset(
            ((current as f32 + 0.5) * height - ui.available_height() / 2.).max(0.),
        );
    }
    area.show_rows(ui, height, view.pages(), |ui, rows| {
        for page in rows {
            let Some(size) = view.page_size(page) else {
                continue;
            };
            let number = page + 1;
            let name = ro_i18n::tr!(kit.language, "Страница {number}", "Page {number}");
            let (response, area) = card(
                ui,
                kit,
                &name,
                page == current,
                height,
                size,
                Sense::click(),
            );
            if ui.is_rect_visible(area) {
                let mut preview = ui.new_child(egui::UiBuilder::new().max_rect(area));
                view.thumbnail(&mut preview, kit, session, page, area, &resource);
            }
            if response.clicked()
                && let Some(place) = view.page_start(session, page)
            {
                output.push(Request::WriterPage(place));
            }
        }
    });
}
