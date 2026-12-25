//! Параметры печати листа: бумага, масштаб, области, повтор и колонтитулы.

use egui::{ComboBox, DragValue, RichText, Ui};
use ro_calc::{Range, SheetId};
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_sheets::{Paper, PrintScale, PrintSetup, SheetLine, SheetsSession};
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use crate::inspector::grid;
use crate::request::Request;

/// Поле с записью: подпись, пример и правка параметров.
type Entry = (
    &'static str,
    &'static str,
    fn(PrintSetup, &str) -> Option<PrintSetup>,
);

const FIELDS: usize = 7;

#[derive(Default)]
pub struct Panel {
    /// Для каких параметров набраны поля.
    key: Option<(DocumentId, SheetId, PrintSetup)>,
    texts: [String; FIELDS],
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    let selection = session.selection();
    let Some(layout) = session.model().layout(selection.sheet) else {
        return;
    };
    let known = &layout.print;
    let key = (session.id(), selection.sheet, known.clone());
    if panel.key.as_ref() != Some(&key) {
        panel.texts = [
            known.area_text(),
            known.titles_text(SheetLine::Rows),
            known.titles_text(SheetLine::Columns),
            known.breaks_text(SheetLine::Rows),
            known.breaks_text(SheetLine::Columns),
            known.header.clone(),
            known.footer.clone(),
        ];
        panel.key = Some(key);
    }
    let mut setup = known.clone();
    ui.collapsing(l.pick("Печать листа", "Sheet printing"), |ui| {
        paper(ui, l, &mut setup);
        scale(ui, l, &mut setup);
        flags(ui, l, &mut setup);
        ui.horizontal_wrapped(|ui| {
            let name = l.pick("Печатать выделенное", "Print the selection");
            if ui.button(name).clicked() {
                setup.areas = vec![selection.range()];
            }
            let name = l.pick("Печатать весь лист", "Print the whole sheet");
            let button = egui::Button::new(name);
            if ui.add_enabled(!setup.areas.is_empty(), button).clicked() {
                setup.areas.clear();
            }
        });
        breaks(ui, l, selection.range(), &mut setup);
        texts(ui, kit, panel, &mut setup);
    });
    if setup != *known {
        let action = CellAction::Print(Box::new(setup));
        output.push(Request::Commit(action.into()));
    }
}

pub(crate) fn paper(ui: &mut Ui, l: Language, setup: &mut PrintSetup) {
    grid(ui, "print-paper", |ui| {
        let label = ui.label(l.pick("Бумага", "Paper"));
        let known = Paper::of(setup.paper).map_or(l.pick("Другая", "Other"), |own| own.name);
        ComboBox::from_id_salt("print-paper-name")
            .selected_text(known)
            .show_ui(ui, |ui| {
                for own in Paper::ALL {
                    ui.selectable_value(&mut setup.paper, own.code, own.name);
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();
        for (name, inches) in [
            l.pick("Слева", "Left"),
            l.pick("Справа", "Right"),
            l.pick("Сверху", "Top"),
            l.pick("Снизу", "Bottom"),
            l.pick("До верхнего колонтитула", "Header from edge"),
            l.pick("До нижнего колонтитула", "Footer from edge"),
        ]
        .into_iter()
        .zip(&mut setup.margins)
        {
            let label = ui.label(name);
            let mut points = *inches * 72.0;
            let drag = DragValue::new(&mut points)
                .range(0.0..=1000.0)
                .max_decimals(1)
                .suffix(l.pick(" пт", " pt"))
                .update_while_editing(false);
            if ui.add(drag).labelled_by(label.id).changed() {
                *inches = points / 72.0;
            }
            ui.end_row();
        }
    });
    let name = l.pick("Альбомная", "Landscape");
    ro_view_kit::illustrated_check(
        ui,
        &mut setup.is_landscape,
        ro_view_kit::Icon::Landscape,
        name,
    );
}

pub(crate) fn scale(ui: &mut Ui, l: Language, setup: &mut PrintSetup) {
    let mut is_fit = matches!(setup.scale, PrintScale::Fit { .. });
    let name = l.pick("Уместить по числу страниц", "Fit to pages");
    if ui.checkbox(&mut is_fit, name).changed() {
        setup.scale = match is_fit {
            true => PrintScale::Fit { wide: 1, tall: 0 },
            false => PrintScale::Percent(100),
        };
    }
    grid(ui, "print-scale", |ui| match &mut setup.scale {
        PrintScale::Percent(percent) => {
            number(ui, l.pick("Масштаб", "Scale"), percent, (10, 400), " %");
        }
        PrintScale::Fit { wide, tall } => {
            let hint = l.pick("Ноль — сколько понадобится", "Zero means as many as needed");
            let least = |other: u32| u32::from(other == 0);
            let (least_wide, least_tall) = (least(*tall), least(*wide));
            let name = l.pick("Страниц в ширину", "Pages wide");
            number(ui, name, wide, (least_wide, 1000), "").on_hover_text(hint);
            let name = l.pick("Страниц в высоту", "Pages tall");
            number(ui, name, tall, (least_tall, 1000), "").on_hover_text(hint);
        }
    });
}

fn number(
    ui: &mut Ui,
    name: &str,
    value: &mut u32,
    (from, to): (u32, u32),
    suffix: &str,
) -> egui::Response {
    let label = ui.label(name);
    let drag = DragValue::new(value)
        .range(from..=to)
        .suffix(suffix)
        .update_while_editing(false);
    let field = ui.add(drag).labelled_by(label.id);
    ui.end_row();
    field
}

pub(crate) fn flags(ui: &mut Ui, l: Language, setup: &mut PrintSetup) {
    let [across, down] = &mut setup.is_centered;
    for (name, is_on) in [
        (
            l.pick("По центру листа по ширине", "Center horizontally"),
            across,
        ),
        (
            l.pick("По центру листа по высоте", "Center vertically"),
            down,
        ),
        (
            l.pick("Печатать сетку", "Print gridlines"),
            &mut setup.has_grid,
        ),
        (
            l.pick(
                "Печатать номера строк и столбцов",
                "Print row and column headings",
            ),
            &mut setup.has_headings,
        ),
        (
            l.pick("Сначала вправо, затем вниз", "Over, then down"),
            &mut setup.goes_across,
        ),
    ] {
        ui.checkbox(is_on, name);
    }
}

/// Разрывы у выделения: новая страница начинается с его первой строки или
/// столбца.
pub(crate) fn breaks(ui: &mut Ui, l: Language, range: Range, setup: &mut PrintSetup) {
    ui.label(l.pick("Новая страница", "New page"));
    ui.horizontal_wrapped(|ui| {
        for (name, line, breaks) in [
            (
                l.pick("С этой строки", "From this row"),
                range.start.row,
                &mut setup.row_breaks,
            ),
            (
                l.pick("С этого столбца", "From this column"),
                range.start.column,
                &mut setup.column_breaks,
            ),
        ] {
            let is_on = breaks.contains(&line);
            let button = ui.add_enabled(line > 0, egui::Button::selectable(is_on, name));
            if button.clicked() && !breaks.remove(&line) {
                breaks.insert(line);
            }
        }
    });
}

fn texts(ui: &mut Ui, kit: &Kit, panel: &mut Panel, setup: &mut PrintSetup) {
    let l = kit.language;
    let entries: [Entry; FIELDS] = [
        (
            l.pick("Область печати", "Print area"),
            "A1:F40",
            PrintSetup::with_areas,
        ),
        (
            l.pick("Повторять строки", "Repeat rows"),
            "1:2",
            |own, text| own.with_titles(SheetLine::Rows, text),
        ),
        (
            l.pick("Повторять столбцы", "Repeat columns"),
            "A:B",
            |own, text| own.with_titles(SheetLine::Columns, text),
        ),
        (
            l.pick("Страницы начинаются со строк", "Pages start at rows"),
            "21, 45",
            |own, text| own.with_breaks(SheetLine::Rows, text),
        ),
        (
            l.pick("Страницы начинаются со столбцов", "Pages start at columns"),
            "F, K",
            |own, text| own.with_breaks(SheetLine::Columns, text),
        ),
        (
            l.pick("Верхний колонтитул", "Header"),
            "&L&A&R&D",
            |own, text| {
                Some(PrintSetup {
                    header: text.to_owned(),
                    ..own
                })
            },
        ),
        (
            l.pick("Нижний колонтитул", "Footer"),
            "&C&P / &N",
            |own, text| {
                Some(PrintSetup {
                    footer: text.to_owned(),
                    ..own
                })
            },
        ),
    ];
    for ((name, hint, apply), text) in entries.into_iter().zip(&mut panel.texts) {
        let label = ui.label(name);
        let field = ro_view_kit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY);
        let field = ui.add(field).labelled_by(label.id);
        match apply(setup.clone(), text) {
            Some(own) if field.lost_focus() => *setup = own,
            Some(_) => {}
            None => {
                let reason = l.pick("Запись вида", "Write it like");
                let reason = RichText::new(format!("{reason} {hint}"));
                ui.label(reason.color(kit.colors.warning));
            }
        }
    }
    ui.small(l.pick(
        "В колонтитулах: &L, &C, &R — слева, в середине, справа; &P — страница, &N — всего страниц, &D — дата, &A — лист, &F — файл",
        "In headers and footers: &L, &C, &R for left, center, right; &P page, &N pages, &D date, &A sheet, &F file",
    ));
}
