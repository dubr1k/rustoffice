//! Настройки всех исходников хранятся в окне. Свёртки принадлежат вкладке.
use crate::views::View;
use egui::Ui;
use ro_i18n::Language;
use ro_view_kit::{Kit, code::Indent};

fn name(l: Language, indent: Indent) -> &'static str {
    match indent {
        Indent::Auto => l.pick("По файлу", "Auto"),
        Indent::Two => l.pick("2 пробела", "2 spaces"),
        Indent::Four => l.pick("4 пробела", "4 spaces"),
        Indent::Tab => l.pick("Табуляция", "Tabs"),
    }
}

fn steps(ui: &mut Ui, kit: &mut Kit) {
    for step in [Indent::Auto, Indent::Two, Indent::Four, Indent::Tab] {
        if ui
            .selectable_value(&mut kit.code.indent, step, name(kit.language, step))
            .clicked()
        {
            ui.close();
        }
    }
}

fn marks(ui: &mut Ui, kit: &mut Kit) {
    let l = kit.language;
    ro_view_kit::menu_checkbox(
        ui,
        &mut kit.code.guides,
        l.pick("Направляющие", "Indent guides"),
    )
    .on_hover_text(l.pick("Показать уровни вложенности", "Show indentation levels"));
    ro_view_kit::menu_checkbox(
        ui,
        &mut kit.code.whitespace,
        l.pick("Пробелы и табуляция", "Whitespace"),
    )
    .on_hover_text(l.pick(
        "Точки отмечают пробелы, стрелки — табуляцию",
        "Dots show spaces and arrows show tabs",
    ));
}

pub(crate) fn options(ui: &mut Ui, kit: &mut Kit) {
    ui.strong(kit.language.pick("Отступ", "Indent"));
    steps(ui, kit);
    ui.separator();
    marks(ui, kit);
    ui.separator();
}

pub(super) fn controls(ui: &mut Ui, kit: &mut Kit, view: Option<&mut View>) {
    let l = kit.language;
    let Some(View::Markdown(view)) = view else {
        return;
    };
    let step = if kit.code.indent == Indent::Auto {
        view.detected_indent()
    } else {
        kit.code.indent
    };
    ui.label(l.pick("Отступ", "Indent"));
    ui.menu_button(format!("{} ▾", name(l, step)), |ui| steps(ui, kit))
        .response
        .on_hover_text(l.pick(
            "Шаг отступа для Enter, Tab и Shift+Tab",
            "Indent for Enter, Tab and Shift+Tab",
        ));
    ui.separator();
    marks(ui, kit);
    ui.separator();
    if ui
        .add_enabled(
            view.has_folds(),
            egui::Button::new(l.pick("Развернуть всё", "Expand all")),
        )
        .on_hover_text(if ui.ctx().os().is_mac() {
            l.pick(
                "Свернуть блок  ⌥⌘[    Развернуть всё  ⌥⌘]",
                "Fold block  ⌥⌘[    Expand all  ⌥⌘]",
            )
        } else {
            l.pick(
                "Свернуть блок  Ctrl+Alt+[    Развернуть всё  Ctrl+Alt+]",
                "Fold block  Ctrl+Alt+[    Expand all  Ctrl+Alt+]",
            )
        })
        .clicked()
    {
        view.unfold_all();
    }
}
