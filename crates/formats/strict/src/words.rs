//! Значения WordprocessingML.

use ro_codecs::measure::{percent, points, whole};

/// Атрибуты с длиной в двадцатых долях пункта.
const TWIPS: &[(&str, &[&str])] = &[
    (
        "ind",
        &["start", "end", "left", "right", "firstLine", "hanging"],
    ),
    ("spacing", &["before", "after", "line", "val"]),
    ("pgSz", &["w", "h"]),
    (
        "pgMar",
        &[
            "top", "right", "bottom", "left", "header", "footer", "gutter",
        ],
    ),
    ("cols", &["space"]),
    ("col", &["w", "space"]),
    ("tab", &["pos"]),
    ("gridCol", &["w"]),
    ("trHeight", &["val"]),
    ("framePr", &["w", "h", "hSpace", "vSpace", "x", "y"]),
    (
        "tblpPr",
        &[
            "leftFromText",
            "rightFromText",
            "topFromText",
            "bottomFromText",
            "tblpX",
            "tblpY",
        ],
    ),
    ("lnNumType", &["distance"]),
    ("defaultTabStop", &["val"]),
    ("drawingGridHorizontalSpacing", &["val"]),
    ("drawingGridVerticalSpacing", &["val"]),
    ("fitText", &["val"]),
];

/// Ширина таблиц и поля ячеек: длина или доля.
const WIDTHS: [&str; 12] = [
    "tblW",
    "tcW",
    "wBefore",
    "wAfter",
    "tblInd",
    "tblCellSpacing",
    "top",
    "bottom",
    "left",
    "right",
    "start",
    "end",
];

/// Размеры в половинах пункта.
const HALVES: [&str; 7] = [
    "sz",
    "szCs",
    "kern",
    "position",
    "hps",
    "hpsRaise",
    "hpsBaseText",
];

const DIRECTIONS: [(&str, &str); 6] = [
    ("tb", "lrTb"),
    ("rl", "tbRl"),
    ("lr", "btLr"),
    ("tbV", "lrTbV"),
    ("rlV", "tbRlV"),
    ("lrV", "tbLrV"),
];

/// Начало строки у Word в обычном варианте всегда называется левым краем, в
/// том числе в абзацах справа налево.
fn side(name: &str) -> Option<&'static str> {
    match name {
        "start" => Some("left"),
        "end" => Some("right"),
        _ => None,
    }
}

/// Новое имя элемента границы или поля ячейки.
pub fn element(parent: &str, name: &str) -> Option<&'static str> {
    const FRAMES: [&str; 4] = ["tblBorders", "tcBorders", "tblCellMar", "tcMar"];
    FRAMES.contains(&parent).then(|| side(name))?
}

/// Новое имя атрибута отступа.
pub fn attribute(element: &str, name: &str) -> Option<&'static str> {
    match (element, name) {
        ("ind", "startChars") => Some("leftChars"),
        ("ind", "endChars") => Some("rightChars"),
        ("ind", name) => side(name),
        _ => None,
    }
}

/// Новое значение атрибута.
pub fn value(element: &str, name: &str, value: &str) -> Option<String> {
    match (element, name) {
        ("jc" | "lvlJc" | "tab", "val") => return side(value).map(str::to_owned),
        ("textDirection", "val") => {
            let mut known = DIRECTIONS.iter();
            let (_, usual) = known.find(|(strict, _)| *strict == value)?;
            return Some((*usual).to_owned());
        }
        ("w", "val") | ("zoom", "percent") => return percent(value).map(whole),
        _ => {}
    }
    if name == "w" && WIDTHS.contains(&element) {
        // Доли таблиц считаются в пятидесятых процента.
        let share = percent(value).map(|share| share * 50.0);
        return share.or(points(value).map(|size| size * 20.0)).map(whole);
    }
    if name == "val" && HALVES.contains(&element) {
        return points(value).map(|size| whole(size * 2.0));
    }
    let mut known = TWIPS.iter();
    let (_, names) = known.find(|(own, _)| *own == element)?;
    let size = names.contains(&name).then(|| points(value))??;
    Some(whole(size * 20.0))
}
