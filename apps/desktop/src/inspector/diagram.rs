//! Свойства схемы SmartArt: вид, цвет и узлы строками.

use egui::{TextEdit, Ui};
use ro_sheets::figures::{Diagram, DiagramKind, FigureChange};
use ro_sheets::shapes::{Fill, Theme};
use ro_view_kit::{Icon, Kit};

use super::chart::choice;
use super::look::color;
use super::{grid, heading};

pub(crate) fn kind_icon(kind: DiagramKind) -> Icon {
    match kind {
        DiagramKind::List => Icon::Bullets,
        DiagramKind::Process => Icon::Process,
        DiagramKind::Cycle => Icon::Cycle,
        DiagramKind::Hierarchy => Icon::Hierarchy,
    }
}

/// Показывает поля. Возвращает правку, если её сделали в этом кадре.
pub(crate) fn show(
    ui: &mut Ui,
    kit: &Kit,
    theme: &Theme,
    diagram: &Diagram,
) -> Option<FigureChange> {
    let l = kit.language;
    heading(ui, l.pick("Схема", "Diagram"));
    let mut found = None;
    if let (Some(kind), Some(own)) = (diagram.kind(), diagram.color()) {
        grid(ui, "diagram", |ui| {
            let title = l.pick("Вид", "Kind");
            let name = |kind: DiagramKind| kind.title().get(l);
            if let Some(kind) = choice(
                ui,
                ("diagram kind", title),
                kind,
                DiagramKind::ALL,
                name,
                Some(kind_icon),
            ) {
                found = Some(FigureChange {
                    geometry: Some(kind.name().to_owned()),
                    ..FigureChange::default()
                });
            }
            ui.end_row();
            let title = l.pick("Цвет", "Color");
            ui.label(title);
            let none = l.pick("Цвет темы", "Theme color");
            let current = Some(own.opaque(theme));
            if let Some(Some(picked)) = color(ui, l, theme, current, (title, none)) {
                found = Some(FigureChange {
                    fill: Some(Fill::Solid(picked)),
                    ..FigureChange::default()
                });
            }
            ui.end_row();
        });
    }
    found = nodes(ui, kit, diagram).or(found);
    ui.weak(match diagram.kind() {
        Some(_) => l.pick(
            "Каждая строка — узел, Tab в начале строки делает его подпунктом.",
            "Each line is a node, Tab at the start of a line makes it a child.",
        ),
        None => l.pick(
            "Схема сделана в Office. Меняется текст узлов, а добавить узел и сменить вид можно в самом Office.",
            "This diagram was made in Office. The text of its nodes can be changed, add nodes and change the kind in Office.",
        ),
    });
    found
}

/// Узлы строками. Правка записывается в конце набора.
fn nodes(ui: &mut Ui, kit: &Kit, diagram: &Diagram) -> Option<FigureChange> {
    let current = diagram.outline();
    let id = ui.scope_id().with("diagram nodes");
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| current.clone());
    let label = ui.label(kit.language.pick("Узлы", "Nodes"));
    let field = TextEdit::multiline(&mut text)
        .id(id.with("field"))
        .desired_rows(4)
        .desired_width(f32::INFINITY)
        .lock_focus(true);
    let field = ui.add(field).labelled_by(label.id);
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    (field.lost_focus() && text != current).then(|| FigureChange {
        text: Some(text),
        ..FigureChange::default()
    })
}
