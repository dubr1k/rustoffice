//! Вставка диаграмм в книгу, на слайд и в документ.

use ro_sheets::charts::ChartKind;

use super::{Command, Entry, entry, p};
use crate::actions::{Action, ChartAction};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Column))),
        p("Вставить диаграмму", "Insert chart"),
        p("столбцы гистограмма график построить", "columns graph plot"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Bar))),
        p("Вставить диаграмму: полосы", "Insert chart: bars"),
        p("линейчатая горизонтальная гистограмма", "horizontal graph"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Line))),
        p("Вставить диаграмму: график", "Insert chart: line"),
        p("линия динамика тренд", "trend graph"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Area))),
        p("Вставить диаграмму: область", "Insert chart: area"),
        p("с областями заливка", "filled graph"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Pie))),
        p("Вставить диаграмму: круговая", "Insert chart: pie"),
        p("доли кольцо пирог", "shares ring donut"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Scatter))),
        p("Вставить диаграмму: точечная", "Insert chart: scatter"),
        p("координаты XY точки", "coordinates XY points"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Bubble))),
        p("Вставить диаграмму: пузырьковая", "Insert chart: bubble"),
        p("круги размер", "circles size"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Radar))),
        p("Вставить диаграмму: лепестковая", "Insert chart: radar"),
        p("паутина сравнение", "spider web"),
        None,
    ),
    entry(
        Command::Edit(Action::Chart(ChartAction::Add(ChartKind::Stock))),
        p("Вставить диаграмму: биржевая", "Insert chart: stock"),
        p("цены свечи акции", "prices candles shares"),
        None,
    ),
];
