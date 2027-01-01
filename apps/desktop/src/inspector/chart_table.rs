//! Таблица данных диаграммы слайда и документа. Ввод с клавиатуры
//! записывается при выходе из ячейки.

use egui::{Grid, ScrollArea, Ui};
use ro_i18n::{Language, tr};
use ro_slides::charts::{Chart, DataCell};
use ro_view_kit::Kit;

use super::heading;

/// Дальше таблицу удобнее менять в Excel.
const ROWS: usize = 60;
const COLUMNS: usize = 14;

/// Новая таблица, если её изменили в этом кадре.
pub(crate) fn show(ui: &mut Ui, kit: &Kit, chart: &Chart) -> Option<Vec<Vec<DataCell>>> {
    let language = kit.language;
    heading(ui, language.pick("Данные диаграммы", "Chart data"));
    let table = chart.table();
    let width = table.iter().map(Vec::len).max().unwrap_or(1);
    let is_large = table.len() > ROWS || width > COLUMNS;
    // Последние пустые строка и столбец принимают новые данные.
    let rows = (table.len() + 1).min(ROWS);
    let columns = (width + 1).min(COLUMNS);
    let mut edits = Vec::new();
    ScrollArea::both()
        .id_salt("chart data")
        .max_height(260.0)
        .show(ui, |ui| {
            Grid::new("chart table").spacing([3.0, 3.0]).show(ui, |ui| {
                for row in 0..rows {
                    for column in 0..columns {
                        let old = table.get(row).and_then(|line| line.get(column));
                        let old = old.cloned().unwrap_or_default();
                        if let Some(text) = cell(ui, language, (row, column), &old) {
                            let is_name = row == 0 || column == 0 && !chart.kind.is_numeric();
                            edits.push((row, column, parse(&text, is_name)));
                        }
                    }
                    ui.end_row();
                }
            });
        });
    if is_large {
        let hint = language.pick(
            "Показана часть таблицы. Остальное меняется в Excel.",
            "Only a part of the table is shown. The rest can be changed in Excel.",
        );
        ui.add(egui::Label::new(egui::RichText::new(hint).weak()).wrap());
    }
    (!edits.is_empty()).then(|| changed(table, edits))
}

fn shown(cell: &DataCell, language: Language) -> String {
    match cell {
        DataCell::Blank => String::new(),
        DataCell::Text(text) => text.clone(),
        DataCell::Number(number) if language == Language::Russian => {
            number.to_string().replace('.', ",")
        }
        DataCell::Number(number) => number.to_string(),
    }
}

fn parse(text: &str, is_name: bool) -> DataCell {
    let text = text.trim();
    let number = text.replace([' ', '\u{a0}'], "").replace(',', ".");
    let number = number.parse::<f64>().ok().filter(|value| value.is_finite());
    match number.filter(|_| !is_name) {
        Some(number) => DataCell::Number(number),
        None if text.is_empty() => DataCell::Blank,
        None => DataCell::Text(text.to_owned()),
    }
}

fn cell(
    ui: &mut Ui,
    language: Language,
    (row, column): (usize, usize),
    old: &DataCell,
) -> Option<String> {
    let id = ui.scope_id().with((row, column));
    let current = shown(old, language);
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| current.clone());
    let width = if column == 0 { 92.0 } else { 64.0 };
    let field = ro_view_kit::singleline(&mut text)
        .id(id.with("field"))
        .desired_width(width);
    let field = ui.add(field);
    // В инспекторе и на ленте одна ячейка бывает видна одновременно.
    // Сам TextEdit уже сообщает значение, выделение и события ввода.
    ui.ctx().accesskit_node_builder(field.id, |node| {
        let (line, place) = (row + 1, column + 1);
        let source = if ui.stack().contained_in(egui::UiKind::Popup) {
            language.pick("Данные диаграммы", "Chart data")
        } else {
            language.pick("Инспектор. Данные диаграммы", "Inspector. Chart data")
        };
        node.set_label(tr!(
            language,
            "{source}. Строка {line}, столбец {place}",
            "{source}. Row {line}, column {place}"
        ));
    });
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    // AccessKit может передать SetValue без предварительного Focus.
    // У такого поля не будет события потери фокуса.
    ((field.lost_focus() || field.changed()) && text != current).then_some(text)
}

/// Несколько команд SetValue могут прийти в одном кадре. Удаляем пустые
/// строки и крайние столбцы после всех правок, чтобы не сдвинуть адреса.
fn changed(
    mut table: Vec<Vec<DataCell>>,
    edits: Vec<(usize, usize, DataCell)>,
) -> Vec<Vec<DataCell>> {
    for (row, column, new) in edits {
        if table.len() <= row {
            table.resize(row + 1, Vec::new());
        }
        let line = &mut table[row];
        if line.len() <= column {
            line.resize(column + 1, DataCell::Blank);
        }
        line[column] = new;
    }
    let width = table.iter().map(Vec::len).max().unwrap_or(0);
    for line in &mut table {
        line.resize(width, DataCell::Blank);
    }
    let is_blank = |cell: &DataCell| *cell == DataCell::Blank;
    let header = table.remove(0);
    table.retain(|line| !line.iter().all(is_blank));
    table.insert(0, header);
    while table.iter().all(|line| line.last().is_some_and(is_blank)) {
        table.iter_mut().for_each(|line| drop(line.pop()));
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_lines_leave_the_table() {
        let number = DataCell::Number;
        let table = vec![
            vec![DataCell::Blank, DataCell::Text("A".into())],
            vec![DataCell::Blank, number(1.0)],
            vec![DataCell::Blank, number(2.0)],
        ];
        let less = changed(table.clone(), vec![(1, 1, DataCell::Blank)]);
        assert_eq!(less.len(), 2);
        let more = changed(table, vec![(3, 2, number(5.0))]);
        assert_eq!((more.len(), more[0].len()), (4, 3));
        assert_eq!(parse("2,5", false), number(2.5));
        assert_eq!(parse("2026", true), DataCell::Text("2026".into()));
    }
}
