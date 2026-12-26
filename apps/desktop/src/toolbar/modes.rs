//! Один набор режимов и подсказок для ленты и обеих панелей.
use egui::Ui;
use ro_i18n::Language;
use ro_latex_view::Mode as Paged;
use ro_markdown_view::Mode;
use ro_view_kit::Icon;

use super::ribbon::controls::mode_tile;

fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    ribbon: bool,
    items: &[(T, Icon, &str, &str)],
) {
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    for i in 0..items.len() {
        let (mode, icon, name, tip) = items[if rtl { items.len() - 1 - i } else { i }];
        let active = mode == *current;
        let response = if ribbon {
            mode_tile(ui, icon, name, active).on_hover_text(tip)
        } else {
            ro_view_kit::toggle_with_hint(ui, icon, name, active, tip)
        };
        if response.clicked() {
            *current = mode;
        }
    }
}

pub(crate) fn markdown(ui: &mut Ui, l: Language, mode: &mut Mode, ribbon: bool) {
    choices(ui, mode, ribbon, &[
        (Mode::Source, Icon::SourceCode, l.pick("Исходник","Source"),
            l.pick("Исходник — редактируйте текст со всеми знаками Markdown.", "Source — edit text with all Markdown syntax visible.")),
        (Mode::Visual, Icon::Rewrite, l.pick("Правка","Edit"),
            l.pick("Правка — пишите прямо в оформленном тексте. Разметка видна у курсора.", "Edit — type directly in formatted text. Markup appears at the cursor.")),
        (Mode::Split, Icon::SplitView, l.pick("Рядом","Split"),
            l.pick("Рядом — исходник слева, результат справа. В узком окне виден только исходник.", "Split — source on the left, preview on the right. Narrow windows show only the source.")),
        (Mode::Preview, Icon::Preview, l.pick("Просмотр","Preview"),
            l.pick("Просмотр — читайте без ввода текста. Можно отмечать задачи и менять ячейки таблиц.", "Preview — read without typing in the body. You can still check tasks and edit table cells.")),
    ]);
}

pub(crate) fn latex(ui: &mut Ui, l: Language, mode: &mut Paged, ribbon: bool) {
    choices(
        ui,
        mode,
        ribbon,
        &[
            (
                Paged::Source,
                Icon::SourceCode,
                l.pick("Исходник", "Source"),
                l.pick(
                    "Исходник — редактируйте код LaTeX.",
                    "Source — edit LaTeX code.",
                ),
            ),
            (
                Paged::Split,
                Icon::SplitView,
                l.pick("Рядом", "Split"),
                l.pick(
                    "Рядом — код и страницы документа.",
                    "Split — view code and pages together.",
                ),
            ),
            (
                Paged::Pages,
                Icon::Page,
                l.pick("Страницы", "Pages"),
                l.pick(
                    "Страницы — посмотрите результат вёрстки.",
                    "Pages — preview the typeset document.",
                ),
            ),
        ],
    );
}
