//! Стиль и особые строки таблицы, строки и столбцы.

use egui::{ComboBox, Ui};
use ro_i18n::Language;
use ro_shell::actions::SlideAction;
use ro_shell::{Action, Line};
use ro_slides::{Presentation, Table, TableParts};
use ro_view_kit::{Icon, illustrated};

use super::ask;
use crate::inspector::look::label;
use crate::inspector::{grid, heading};
use crate::request::Request;

/// Свойство таблицы и доступ к нему.
type Part = (&'static str, &'static str, fn(&mut TableParts) -> &mut bool);

const PARTS: [Part; 6] = [
    ("Строка заголовка", "Header row", |parts| {
        &mut parts.first_row
    }),
    ("Строка итогов", "Total row", |parts| {
        &mut parts.last_row
    }),
    ("Полосы строк", "Banded rows", |parts| {
        &mut parts.banded_rows
    }),
    ("Первый столбец", "First column", |parts| {
        &mut parts.first_column
    }),
    ("Последний столбец", "Last column", |parts| {
        &mut parts.last_column
    }),
    ("Полосы столбцов", "Banded columns", |parts| {
        &mut parts.banded_columns
    }),
];

pub fn show(
    ui: &mut Ui,
    language: Language,
    deck: &Presentation,
    table: &Table,
    cell: Option<(usize, usize)>,
    can: &dyn Fn(SlideAction) -> bool,
    output: &mut Vec<Request>,
) {
    heading(ui, language.pick("Таблица", "Table"));
    let styles = &deck.table_styles;
    if !styles.is_empty() {
        grid(ui, "table style", |ui| {
            label(ui, language.pick("Стиль", "Style"));
            let current = styles.iter().find(|style| style.id == table.style);
            ComboBox::from_id_salt("table style")
                .width(140.0)
                .truncate()
                .selected_text(current.map_or("", |style| style.name.as_str()))
                .show_ui(ui, |ui| {
                    for style in styles.iter() {
                        let is_on = style.id == table.style;
                        if ui.selectable_label(is_on, &style.name).clicked() {
                            ask(output, SlideAction::TableStyle(style.id.clone()));
                        }
                    }
                })
                .response
                .accessible_name(language.pick("Стиль таблицы", "Table style"));
            ui.end_row();
        });
    }
    for (russian, english, part) in PARTS {
        let mut parts = table.parts;
        let name = language.pick(russian, english);
        if ui.checkbox(part(&mut parts), name).changed() {
            ask(output, SlideAction::TableParts(parts));
        }
    }
    if cell.is_none() {
        return;
    }
    let added = [
        (
            Line::Rows,
            language.pick("Новая строка", "New row"),
            [
                (Icon::RowAbove, language.pick("Выше", "Above")),
                (Icon::RowBelow, language.pick("Ниже", "Below")),
            ],
        ),
        (
            Line::Columns,
            language.pick("Новый столбец", "New column"),
            [
                (Icon::ColumnLeft, language.pick("Слева", "Left")),
                (Icon::ColumnRight, language.pick("Справа", "Right")),
            ],
        ),
    ];
    for (line, title, places) in added {
        label(ui, title);
        ui.horizontal_wrapped(|ui| {
            for ((icon, place), is_after) in places.into_iter().zip([false, true]) {
                if ui.add(illustrated(icon, place)).clicked() {
                    ask(output, SlideAction::InsertLine(line, is_after));
                }
            }
        });
    }
    let removed = [
        (Line::Rows, Icon::DeleteRow, language.pick("Строку", "Row")),
        (
            Line::Columns,
            Icon::DeleteColumn,
            language.pick("Столбец", "Column"),
        ),
    ];
    label(ui, language.pick("Удалить", "Delete"));
    ui.horizontal_wrapped(|ui| {
        for (line, icon, title) in removed {
            if ui.add(illustrated(icon, title)).clicked() {
                output.push(Action::Remove(line).into());
            }
        }
    });
    let merges = [
        (
            SlideAction::MergeCell(true),
            Icon::Merge,
            language.pick("С ячейкой справа", "With the right cell"),
        ),
        (
            SlideAction::MergeCell(false),
            Icon::MergeDown,
            language.pick("С ячейкой снизу", "With the cell below"),
        ),
        (
            SlideAction::SplitCell,
            Icon::SplitCell,
            language.pick("Разделить", "Split"),
        ),
    ];
    label(ui, language.pick("Объединение ячеек", "Merging cells"));
    ui.horizontal_wrapped(|ui| {
        for (action, icon, title) in merges {
            let button = illustrated(icon, title);
            if ui.add_enabled(can(action.clone()), button).clicked() {
                ask(output, action);
            }
        }
    });
}
