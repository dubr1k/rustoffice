//! Свойства фигуры и надписи: вид, текст, поворот. Одинаковы для листа и
//! документа.

use egui::{DragValue, Ui};
use ro_sheets::figures::{Figure, FigureChange, Side, TURN};
use ro_sheets::shapes::{Dash, Fill, LookChange, Theme};
use ro_view_kit::Kit;

use super::look::{self, Subject, color, label};
use super::{effects, grid, heading};

/// Одна правка вида из панели.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum LookEdit {
    Geometry(&'static str),
    Fill(Fill),
    Line(Fill),
    Width(i64),
    Dash(Dash),
    Arrows(
        Option<ro_sheets::shapes::ArrowKind>,
        Option<ro_sheets::shapes::ArrowKind>,
    ),
    Effect(LookChange),
}

impl From<LookEdit> for FigureChange {
    fn from(edit: LookEdit) -> Self {
        let mut change = Self::default();
        match edit {
            LookEdit::Geometry(name) => change.geometry = Some(name.to_owned()),
            LookEdit::Fill(fill) => change.fill = Some(fill),
            LookEdit::Line(fill) => change.line = Some(fill),
            LookEdit::Width(width) => change.width = Some(width),
            LookEdit::Dash(dash) => change.dash = Some(dash),
            LookEdit::Arrows(head, tail) => change.arrows = Some((head, tail)),
            LookEdit::Effect(own) => change.looks.push(own),
        }
        change
    }
}

/// Показывает поля. Возвращает правку, если её сделали в этом кадре.
pub(super) fn show(ui: &mut Ui, kit: &Kit, theme: &Theme, figure: &Figure) -> Option<FigureChange> {
    let mut edits = Vec::new();
    let subject = Subject {
        geometry: &figure.geometry,
        look: &figure.look,
        is_line: figure.is_line,
        has_form: !figure.is_line,
    };
    look::show(ui, kit.language, theme, &subject, &mut edits);
    let mut found = edits.pop().map(FigureChange::from);
    if !figure.is_line {
        found = text(ui, kit, theme, figure).or(found);
    }
    effects::show(ui, kit.language, theme, &figure.look, &mut edits);
    let found = edits.pop().map(FigureChange::from).or(found);
    turn(ui, kit, figure).or(found)
}

fn text(ui: &mut Ui, kit: &Kit, theme: &Theme, figure: &Figure) -> Option<FigureChange> {
    let l = kit.language;
    let mut change = FigureChange::default();
    heading(ui, l.pick("Текст фигуры", "Shape text"));
    if let Some(text) = words(ui, kit, &figure.text()) {
        change.text = Some(text);
    }
    let body = figure.body.clone().unwrap_or_default();
    let style = body.style();
    ui.horizontal_wrapped(|ui| {
        let pairs = [
            (l.pick("Полужирный", "Bold"), style.bold),
            (l.pick("Курсив", "Italic"), style.italic),
            (l.pick("Подчёркнутый", "Underline"), style.underline),
        ];
        let fields = [&mut change.bold, &mut change.italic, &mut change.underline];
        for ((title, is_on), field) in pairs.into_iter().zip(fields) {
            if ui.selectable_label(is_on, title).clicked() {
                *field = Some(!is_on);
            }
        }
    });
    grid(ui, "figure text", |ui| {
        label(ui, l.pick("Кегль", "Font size"));
        let before = f64::from(style.size) / 100.0;
        let mut size = before;
        let field = DragValue::new(&mut size)
            .update_while_editing(false)
            .range(1.0..=400.0)
            .speed(0.2)
            .max_decimals(1);
        let field = ui.add(field);
        if (field.drag_stopped() || field.lost_focus()) && (size - before).abs() > 0.04 {
            change.size = Some((size * 100.0).round() as u32);
        }
        ui.end_row();
        let title = l.pick("Цвет текста", "Text color");
        label(ui, title);
        let current = style.color.as_ref().map(|color| color.opaque(theme));
        let current = current.or(Some([0; 3]));
        let usual = l.pick("Обычный", "Default");
        if let Some(picked) = color(ui, l, theme, current, (title, usual)) {
            let dark = ro_sheets::shapes::Color::theme(ro_sheets::shapes::Slot::Dark1);
            change.color = Some(picked.unwrap_or(dark));
        }
        ui.end_row();
        label(ui, l.pick("Выравнивание", "Alignment"));
        let side = body.paragraphs.first().map_or(Side::Start, |own| own.side);
        ui.horizontal(|ui| {
            let all = [
                (Side::Start, l.pick("Слева", "Left")),
                (Side::Center, l.pick("По центру", "Center")),
                (Side::End, l.pick("Справа", "Right")),
            ];
            for (own, title) in all {
                if ui.selectable_label(side == own, title).clicked() {
                    change.side = Some(own);
                }
            }
        });
        ui.end_row();
        label(ui, l.pick("По высоте", "Vertical"));
        ui.horizontal(|ui| {
            use ro_sheets::figures::Anchor;
            let all = [
                (Anchor::Top, l.pick("Сверху", "Top")),
                (Anchor::Middle, l.pick("Посередине", "Middle")),
                (Anchor::Bottom, l.pick("Снизу", "Bottom")),
            ];
            for (own, title) in all {
                if ui.selectable_label(body.anchor == own, title).clicked() {
                    change.anchor = Some(own);
                }
            }
        });
        ui.end_row();
    });
    (change != FigureChange::default()).then_some(change)
}

/// Текст целиком. Записывается в конце набора.
fn words(ui: &mut Ui, kit: &Kit, current: &str) -> Option<String> {
    let id = ui.scope_id().with("figure words");
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| current.to_owned());
    let title = kit
        .language
        .pick("Текст внутри фигуры", "Text inside the shape");
    let field = egui::TextEdit::multiline(&mut text)
        .id(id.with("field"))
        .hint_text(title)
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    let field = ui.add(field);
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, title);
        info.label = Some(title.to_owned());
        info
    });
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    (field.lost_focus() && text != current).then_some(text)
}

fn turn(ui: &mut Ui, kit: &Kit, figure: &Figure) -> Option<FigureChange> {
    let l = kit.language;
    let mut change = FigureChange::default();
    heading(ui, l.pick("Поворот", "Rotation"));
    ui.horizontal(|ui| {
        let before = figure.rotation.rem_euclid(TURN) as f64 / TURN as f64 * 360.0;
        let mut angle = before;
        let field = DragValue::new(&mut angle)
            .update_while_editing(false)
            .range(0.0..=360.0)
            .max_decimals(1)
            .suffix("°");
        let field = ui.add(field);
        let field = field.on_hover_text(l.pick("По часовой стрелке", "Clockwise"));
        if (field.drag_stopped() || field.lost_focus()) && (angle - before).abs() > 0.04 {
            change.rotation = Some((angle / 360.0 * TURN as f64).round() as i64);
        }
        let (across, down) = figure.flips;
        let title = l.pick("Отразить слева направо", "Flip horizontally");
        if ui
            .selectable_label(across, "↔")
            .on_hover_text(title)
            .clicked()
        {
            change.flips = Some((!across, down));
        }
        let title = l.pick("Отразить сверху вниз", "Flip vertically");
        if ui
            .selectable_label(down, "↕")
            .on_hover_text(title)
            .clicked()
        {
            change.flips = Some((across, !down));
        }
    });
    (change != FigureChange::default()).then_some(change)
}
