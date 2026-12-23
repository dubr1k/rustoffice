//! Срезы листа: выбор значений с клавиатуры, вид, связи и удаление.

use egui::{DragValue, RichText, ScrollArea, Ui};
use ro_calc::{CellKey, Value};
use ro_sheets::{SheetsSession, Slicer, SlicerEdit, SlicerId, Workbook};
use ro_shell::Jump;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use crate::inspector::{chart, heading};
use crate::request::Request;

/// Больше кнопок разом в панели не нужно: остальные есть на самом срезе.
const MAX_SHOWN: usize = 200;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    picked: Option<SlicerId>,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, sheet) = (session.model(), session.selection().sheet);
    let slicers = book.slicers_on(sheet);
    if slicers.is_empty() {
        return;
    }
    heading(ui, language.pick("Срезы листа", "Slicers on the sheet"));
    let mut edits: Vec<(SlicerId, SlicerEdit)> = Vec::new();
    for own in slicers {
        ui.push_id(("slicer", session.id(), own.id.0), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&own.caption);
                let cell = own.cell();
                let hint = language.pick("Показать на листе", "Show on the sheet");
                if ui.link(cell.to_string()).on_hover_text(hint).clicked() {
                    let key = CellKey::new(sheet, cell);
                    output.push(Request::Jump(Jump::Cell(key)));
                }
                if ui
                    .small_button(language.pick("Удалить", "Delete"))
                    .clicked()
                {
                    edits.push((own.id, SlicerEdit::Remove));
                }
            });
            if picked == Some(own.id) || slicers.len() == 1 {
                details(ui, kit, (book, own), &mut edits);
            }
        });
        ui.add_space(6.0);
    }
    for (id, edit) in edits {
        let action = CellAction::Slicer(id, edit);
        output.push(Request::Commit(action.into()));
    }
}

fn details(
    ui: &mut Ui,
    kit: &Kit,
    (book, own): (&Workbook, &Slicer),
    edits: &mut Vec<(SlicerId, SlicerEdit)>,
) {
    let language = kit.language;
    let mut push = |edit| edits.push((own.id, edit));
    let title = language.pick("Заголовок", "Caption");
    if let Some(text) = chart::settled(ui, "slicer caption", title, &own.caption) {
        push(SlicerEdit::Caption(text));
    }
    let mut has_header = own.has_header;
    let title = language.pick("Показывать заголовок", "Show the caption");
    if ui.checkbox(&mut has_header, title).changed() {
        push(SlicerEdit::Header(has_header));
    }
    ui.horizontal(|ui| {
        let label = ui.label(language.pick("Столбцов", "Columns"));
        let mut columns = own.columns;
        let field = DragValue::new(&mut columns)
            .range(1..=50)
            .update_while_editing(false);
        if ui.add(field).labelled_by(label.id).changed() && columns != own.columns {
            push(SlicerEdit::Columns(columns));
        }
    });
    let hint = language.pick(
        "Щелчок по кнопке среза оставляет одно значение, с Ctrl или Cmd добавляет ещё.",
        "A click on a slicer button keeps one value, Ctrl or Cmd adds more.",
    );
    ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
    let items = book.slicer_items(own);
    let all = egui::Button::new(language.pick("Показать все", "Show all"));
    if ui.add_enabled(book.is_slicing(own), all).clicked() {
        push(SlicerEdit::Pick(Vec::new()));
    }
    let area = ScrollArea::vertical()
        .id_salt("slicer items")
        .max_height(200.0);
    area.show(ui, |ui| {
        for (index, item) in items.iter().enumerate().take(MAX_SHOWN) {
            let mut is_on = item.is_on;
            let text = match item.is_empty {
                true => RichText::new(&item.label).weak(),
                false => RichText::new(&item.label),
            };
            if ui.checkbox(&mut is_on, text).changed() {
                let shown = items.iter().enumerate();
                let shown = shown.filter(|(at, item)| match *at == index {
                    true => is_on,
                    false => item.is_on,
                });
                let shown: Vec<Value> = shown.map(|(_, item)| item.value.clone()).collect();
                push(SlicerEdit::Pick(shown));
            }
        }
    });
    connections(ui, kit, (book, own), &mut push);
}

/// Сводные с теми же данными, которыми может управлять срез.
fn connections(
    ui: &mut Ui,
    kit: &Kit,
    (book, own): (&Workbook, &Slicer),
    push: &mut dyn FnMut(SlicerEdit),
) {
    let first = own.pivots.first().and_then(|id| book.pivot(*id));
    let Some((_, first)) = first else {
        return;
    };
    let near: Vec<_> = book
        .pivots()
        .filter(|(_, pivot)| pivot.cache == first.cache && pivot.lock.is_none())
        .collect();
    if near.len() < 2 {
        return;
    }
    let title = kit.language.pick("Сводные среза", "Connected pivot tables");
    ui.label(RichText::new(title).weak());
    for (_, pivot) in near {
        let mut is_on = own.pivots.contains(&pivot.id);
        // Последнюю сводную не отключить: срез без неё ничего не показывает.
        let is_free = !is_on || own.pivots.len() > 1;
        let check = egui::Checkbox::new(&mut is_on, &pivot.name);
        if ui.add_enabled(is_free, check).changed() {
            push(SlicerEdit::Connect(pivot.id, is_on));
        }
    }
}
