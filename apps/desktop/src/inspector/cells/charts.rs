//! Диаграммы листа: исходные ячейки, вид, переход и удаление.

use egui::{ComboBox, RichText, Ui};
use ro_calc::CellKey;
use ro_sheets::{ChartAnchor, ChartEdit, ChartId, ChartObject, SeriesIn, SheetsSession};
use ro_shell::Jump;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use crate::inspector::{chart, heading};
use crate::request::Request;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    picked: Option<ChartId>,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let sheet = session.selection().sheet;
    let charts = session.model().charts_on(sheet);
    if charts.is_empty() {
        return;
    }
    heading(ui, language.pick("Диаграммы листа", "Charts on the sheet"));
    let is_only = charts.len() == 1;
    for own in charts {
        ui.push_id(("chart", session.id(), own.id.0), |ui| {
            ui.horizontal_wrapped(|ui| {
                let name = own.chart.title.as_ref().unwrap_or(&own.name);
                ui.label(name);
                let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) =
                    &own.anchor;
                let hint = language.pick("Показать на листе", "Show on the sheet");
                let link = ui.link(from.cell.to_string()).on_hover_text(hint);
                if link.clicked() {
                    let key = CellKey::new(sheet, from.cell);
                    output.push(Request::Jump(Jump::Cell(key)));
                }
                if ui
                    .small_button(language.pick("Удалить", "Delete"))
                    .clicked()
                {
                    commit(own, ChartEdit::Remove, output);
                }
            });
            if picked == Some(own.id) || is_only {
                source(ui, kit, session, own, output);
                if let Some(change) = chart::show(ui, kit, &own.chart) {
                    commit(own, ChartEdit::Look(Box::new(change)), output);
                }
            }
        });
        ui.add_space(6.0);
    }
    if !is_only && picked.is_none() {
        let hint = language.pick(
            "Чтобы изменить диаграмму, выберите её на листе.",
            "Select a chart on the sheet to change it.",
        );
        ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
    }
}

fn commit(own: &ChartObject, edit: ChartEdit, output: &mut Vec<Request>) {
    let action = CellAction::Chart(own.id, edit);
    output.push(Request::Commit(action.into()));
}

/// Диапазон данных и направление рядов.
fn source(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    own: &ChartObject,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let known = book.chart_range(own);
    let shown = known.map_or(String::new(), |(sheet, range, _)| {
        let start = book.address(CellKey::new(sheet, range.start));
        match range.is_single() {
            true => start,
            false => format!("{start}:{}", range.end),
        }
    });
    let title = language.pick("Данные вместе с заголовками", "Data with headings");
    let id = ui.scope_id().with("bad range");
    if let Some(text) = chart::settled(ui, "chart data", title, &shown) {
        let found = book.parse_range(text.trim(), session.selection().sheet);
        let is_bad = found.is_none();
        ui.data_mut(|data| data.insert_temp(id, is_bad));
        if let Some((sheet, range)) = found {
            let by = None;
            commit(own, ChartEdit::Data { sheet, range, by }, output);
        }
    }
    if ui.data(|data| data.get_temp(id)).unwrap_or(false) {
        let hint = language.pick("Диапазон не разобран", "The range is not recognized");
        ui.label(RichText::new(hint).color(kit.colors.error));
    }
    if let Some(pivot) = book.chart_pivot(own.id) {
        let hint = language.pick(
            "Сводная диаграмма следует за таблицей",
            "Follows the pivot table",
        );
        ui.add(egui::Label::new(format!("{hint} «{}»", pivot.name)).wrap());
        return;
    }
    let Some((sheet, range, by)) = known else {
        let hint = language.pick(
            "Ряды взяты из разных мест книги.",
            "The series come from different places of the workbook.",
        );
        ui.weak(hint);
        return;
    };
    let name = |by| match by {
        SeriesIn::Columns => language.pick("Каждый столбец — ряд", "Each column is a series"),
        SeriesIn::Rows => language.pick("Каждая строка — ряд", "Each row is a series"),
    };
    let label = ui.label(language.pick("Ряды данных", "Data series"));
    let list = ComboBox::from_id_salt("series in")
        .selected_text(name(by))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for own_by in [SeriesIn::Columns, SeriesIn::Rows] {
                let is_on = own_by == by;
                if ui.selectable_label(is_on, name(own_by)).clicked() && !is_on {
                    let by = Some(own_by);
                    commit(own, ChartEdit::Data { sheet, range, by }, output);
                }
            }
        });
    list.response.labelled_by(label.id);
}
