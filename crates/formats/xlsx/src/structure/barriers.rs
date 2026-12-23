//! Что на листе привязано к ячейкам и не переедет вместе со строкой при
//! сортировке. Модель этих данных не хранит, поэтому сортировка их обходит.

use ro_calc::Range;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::{Package, ns};
use ro_sheets::SortBarrier;

use super::locks::{CONTROLS, DAMAGED, PIVOT, SPECIAL};
use crate::XlsxError;
use crate::read::drawing::corner;
use crate::read::figures::drawn;
use crate::read::pictures::picture;
use crate::read::{SheetPart, number};

const SHAPE: Phrase = Phrase::new("рисунок или фигура", "a picture or shape");

/// Место помехи. `None` означает весь лист.
type Found = Vec<(Option<Range>, Phrase)>;

pub(super) fn barriers(
    source: &Package,
    part: &SheetPart,
    tree: &XmlTree,
    has_unknown_pivots: bool,
) -> Result<Vec<SortBarrier>, XlsxError> {
    let mut found = Found::new();
    for node in tree.elements(tree.root()) {
        match tree.local_name(node) {
            "controls" | "oleObjects" => found.push((None, CONTROLS)),
            "smartTags" => found.push((None, SPECIAL)),
            _ => {}
        }
    }
    for relationship in source.relationships(&part.part)? {
        let is_kind = |kind: &str| relationship.is_kind(kind);
        if is_kind("tableSingleCells") {
            found.push((None, SPECIAL));
        } else if is_kind("ctrlProp") || is_kind("control") {
            found.push((None, CONTROLS));
        }
        let search: fn(&XmlTree, &mut Found) = if is_kind("pivotTable") {
            if !has_unknown_pivots {
                continue;
            }
            pivot
        } else if super::notes::is_attached(&relationship) {
            // Примечания переезжают вместе со строкой, если их удалось прочитать.
            |_, _| {}
        } else if is_kind("drawing") {
            shapes
        } else {
            continue;
        };
        if relationship.is_external() || !source.contains(&relationship.target) {
            continue;
        }
        match source.xml(&relationship.target) {
            Ok(tree) => search(&tree, &mut found),
            Err(_) => found.push((None, DAMAGED)),
        }
    }
    let barrier = |(range, reason)| SortBarrier {
        sheet: part.id,
        range,
        content: None,
        reason,
    };
    Ok(found.into_iter().map(barrier).collect())
}

fn area(tree: &XmlTree, node: NodeId) -> Option<Range> {
    Range::parse(&tree.attribute(node, "ref")?)
}

/// Готовая сводная таблица. Поля страницы стоят над ней вне её области, тогда
/// занятым считается весь лист.
fn pivot(tree: &XmlTree, found: &mut Found) {
    let location = tree.child(tree.root(), ns::SHEET, "location");
    let has_pages = location
        .and_then(|node| number::<u32>(tree, node, "rowPageCount"))
        .is_some_and(|count| count > 0);
    let range = location.filter(|_| !has_pages);
    found.push((range.and_then(|node| area(tree, node)), PIVOT));
}

/// Фигура относится к строке, в которой её левый верхний угол. Диаграммы
/// берут данные по адресам, их место ничего не значит. Рисунки и фигуры знает модель.
fn shapes(tree: &XmlTree, found: &mut Found) {
    for anchor in tree.elements(tree.root()) {
        let is_chart = tree
            .descendants_named(anchor, ns::CHART, "chart")
            .next()
            .is_some();
        let is_known = is_chart || picture(tree, anchor).is_some() || drawn(tree, anchor).is_some();
        if !is_known && let Some(corner) = corner(tree, anchor, "from") {
            found.push((Some(Range::cell(corner.cell)), SHAPE));
        }
    }
}
