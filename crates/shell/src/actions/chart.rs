//! Диаграммы: вставка по виду и правка выбранной. На листе ряды берутся из
//! ячеек, у слайда и документа числа лежат во вложенной книге.

use ro_chart_book::{Embedded, SeriesIn};
use ro_i18n::{Language, Localize, tr};
use ro_slides::charts::{Chart, ChartChange, ChartKind, ChartSource, DataCell};
use ro_slides::shapes::Theme;

#[derive(Debug, Clone, PartialEq)]
pub enum ChartAction {
    /// Новая диаграмма: на листе по выделению, иначе с примером данных.
    Add(ChartKind),
    Look(Box<ChartChange>),
    /// Таблица данных целиком. Направление без указания прежнее.
    Table(Vec<Vec<DataCell>>, Option<SeriesIn>),
}

/// Данные новой диаграммы, которые пользователь заменит своими.
fn sample(kind: ChartKind, l: Language) -> Vec<Vec<DataCell>> {
    let text = |text: &str| DataCell::Text(text.to_owned());
    let numbers = |row: &[f64]| {
        row.iter()
            .copied()
            .map(DataCell::Number)
            .collect::<Vec<_>>()
    };
    let series = |number: usize| DataCell::Text(tr!(l, "Ряд {number}", "Series {number}"));
    let place = |number: usize| DataCell::Text(tr!(l, "Категория {number}", "Category {number}"));
    let with = |names: Vec<DataCell>, rows: &[&[f64]]| {
        let mut table = vec![[vec![DataCell::Blank], names].concat()];
        for (index, row) in rows.iter().enumerate() {
            table.push([vec![place(index + 1)], numbers(row)].concat());
        }
        table
    };
    match kind {
        ChartKind::Pie => with(vec![series(1)], &[&[8.0], &[3.0], &[1.5], &[1.0]]),
        ChartKind::Scatter => vec![
            vec![text("X"), series(1)],
            numbers(&[0.7, 2.7]),
            numbers(&[1.8, 3.2]),
            numbers(&[2.6, 0.8]),
        ],
        ChartKind::Bubble => vec![
            vec![text("X"), series(1), text(l.pick("Размер", "Size"))],
            numbers(&[0.7, 2.7, 10.0]),
            numbers(&[1.8, 3.2, 4.0]),
            numbers(&[2.6, 0.8, 8.0]),
        ],
        ChartKind::Stock => {
            let names = [
                l.pick("Наибольшая", "High"),
                l.pick("Наименьшая", "Low"),
                l.pick("Закрытие", "Close"),
            ];
            let rows: &[&[f64]] = &[
                &[55.0, 11.0, 32.0],
                &[57.0, 12.0, 35.0],
                &[58.0, 11.0, 37.0],
            ];
            with(names.map(text).to_vec(), rows)
        }
        _ => with(
            vec![series(1), series(2), series(3)],
            &[
                &[4.3, 2.4, 2.0],
                &[2.5, 4.4, 2.0],
                &[3.5, 1.8, 3.0],
                &[4.5, 2.8, 5.0],
            ],
        ),
    }
}

/// `size` — кегль надписей в сотых долях пункта.
pub(super) fn create(
    kind: ChartKind,
    (theme, size): (&Theme, u32),
    language: Language,
) -> Result<Embedded, String> {
    let change = ChartChange {
        kind: Some(kind),
        ..ChartChange::default()
    };
    let made = ro_chart_book::create(&sample(kind, language), None, &change, theme, size);
    made.map_err(|error| error.localize(language))
}

/// Правка выбранной диаграммы. `None` — действие вставляет новую.
pub(super) fn change(
    known: (&Chart, &ChartSource),
    action: &ChartAction,
    theme: &Theme,
    language: Language,
) -> Option<Result<Embedded, String>> {
    let same = ChartChange::default();
    let made = match action {
        ChartAction::Add(_) => return None,
        ChartAction::Look(change) => ro_chart_book::edit(known, change, None, theme),
        ChartAction::Table(table, by) => {
            ro_chart_book::edit(known, &same, Some((table.as_slice(), *by)), theme)
        }
    };
    Some(made.map_err(|error| error.localize(language)))
}
