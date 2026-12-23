//! Вставка фигур, надписей и схем на лист и в документ.

use ro_sheets::figures::DiagramKind;

use super::{Command, Entry, entry, p};
use crate::actions::{Action, FigureAction};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Edit(Action::Figure(FigureAction::TextBox)),
        p("Вставить надпись", "Insert text box"),
        p("текст врезка рамка", "label frame"),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Arrow)),
        p("Вставить стрелку", "Insert arrow"),
        p("линия указатель", "line pointer"),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Shape("rect"))),
        p("Вставить прямоугольник", "Insert rectangle"),
        p("фигура блок", "shape box"),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Shape("ellipse"))),
        p("Вставить овал", "Insert oval"),
        p("фигура круг эллипс", "shape circle ellipse"),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Diagram(DiagramKind::List))),
        p("Вставить схему: список", "Insert diagram: list"),
        p("smartart блоки пункты", "smartart blocks items"),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Diagram(DiagramKind::Process))),
        p("Вставить схему: процесс", "Insert diagram: process"),
        p(
            "smartart шаги этапы стрелки",
            "smartart steps stages arrows",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Diagram(DiagramKind::Cycle))),
        p("Вставить схему: цикл", "Insert diagram: cycle"),
        p("smartart круг повтор", "smartart circle loop"),
        None,
    ),
    entry(
        Command::Edit(Action::Figure(FigureAction::Diagram(
            DiagramKind::Hierarchy,
        ))),
        p("Вставить схему: иерархия", "Insert diagram: hierarchy"),
        p("smartart оргструктура дерево", "smartart org chart tree"),
        None,
    ),
];
