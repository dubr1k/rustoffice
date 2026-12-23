//! Отличия одной фигуры от другой строками кода.

use ro_slides::shapes::{Base, Color, Fill, Slot};
use ro_slides::{EMU_PER_POINT, Frame, Shape};

use super::super::script::{literal, rgb};
use super::{rounded, text};
use crate::power_point::{brightness, figure_number, shaded};

/// Долей градуса в одном градусе.
const DEGREE: f64 = 60_000.0;

pub(super) fn points(emu: i64) -> String {
    rounded(emu as f64 / EMU_PER_POINT as f64)
}

pub(super) fn state(own: bool) -> &'static str {
    if own { "msoTrue" } else { "msoFalse" }
}

pub(super) fn turned(frame: &Frame) -> String {
    format!(".Rotation = {}", rounded(frame.rotation as f64 / DEGREE))
}

/// Копия, у которой всё, что умеет код, взято у образца.
fn leveled(was: &Shape, now: &Shape) -> Shape {
    let mut rest = now.clone();
    rest.name.clone_from(&was.name);
    rest.description.clone_from(&was.description);
    rest.geometry.clone_from(&was.geometry);
    rest.frame = was.frame;
    rest.own.clone_from(&was.own);
    rest.look.fill.clone_from(&was.look.fill);
    rest.look.line.clone_from(&was.look.line);
    rest.text.clone_from(&was.text);
    if let (Some(own), Some(known)) = (&mut rest.table, &was.table) {
        for (row, known) in own.rows.iter_mut().zip(&known.rows) {
            for (cell, known) in row.cells.iter_mut().zip(&known.cells) {
                cell.text.clone_from(&known.text);
            }
        }
    }
    rest
}

/// Отличается ли новая фигура от обычной только тем, что умеет код.
pub(super) fn is_plain(usual: &Shape, own: &Shape) -> bool {
    let mut rest = leveled(usual, own);
    // Это выводится из макета, когда фигура попадает на слайд.
    rest.id = usual.id;
    rest.levels.clone_from(&usual.levels);
    rest.anchor = usual.anchor;
    rest.insets = usual.insets;
    rest.flow = usual.flow;
    rest.wraps = usual.wraps;
    rest.shrinks = usual.shrinks;
    rest.shrink = usual.shrink;
    rest == *usual
}

/// Отличия фигуры. `None` — среди них есть то, чего код не выразит.
pub(super) fn changes(was: &Shape, now: &Shape) -> Option<Vec<String>> {
    if leveled(was, now) != *was {
        return None;
    }
    let mut output = Vec::new();
    let (old, new) = (was.frame, now.frame);
    for (name, old, new) in [
        ("Left", old.x, new.x),
        ("Top", old.y, new.y),
        ("Width", old.width, new.width),
        ("Height", old.height, new.height),
    ] {
        if old != new {
            output.push(format!(".{name} = {}", points(new)));
        }
    }
    if old.rotation != new.rotation {
        output.push(turned(&new));
    }
    if old.flips.0 != new.flips.0 {
        output.push(".Flip msoFlipHorizontal".to_owned());
    }
    if old.flips.1 != new.flips.1 {
        output.push(".Flip msoFlipVertical".to_owned());
    }
    output.extend(common(was, now)?);
    // Имя меняется последним: до того к фигуре обращаются по прежнему.
    if was.name != now.name {
        output.push(format!(".Name = {}", literal(&now.name)));
    }
    Some(output)
}

/// Отличия, которые бывают и у новой фигуры: вид и текст.
pub(super) fn common(was: &Shape, now: &Shape) -> Option<Vec<String>> {
    let mut output = Vec::new();
    if was.description != now.description {
        let own = literal(&now.description);
        output.push(format!(".AlternativeText = {own}"));
    }
    if was.geometry != now.geometry {
        let kind = figure_number(now);
        if kind <= 0 || kind == figure_number(was) {
            // Изменилась только форма углов: такой правки в коде нет.
            return None;
        }
        output.push(format!(".AutoShapeType = {kind}"));
    }
    if was.look.fill != now.look.fill {
        match &now.look.fill {
            Fill::None => output.push(".Fill.Visible = msoFalse".to_owned()),
            Fill::Solid(own) => {
                if !matches!(was.look.fill, Fill::Solid(_)) {
                    output.push(".Fill.Solid".to_owned());
                }
                output.extend(color(".Fill.ForeColor", own)?);
            }
            _ => return None,
        }
    }
    line(was, now, &mut output)?;
    match (&was.text, &now.text) {
        (Some(was), Some(new)) => {
            text::changes(".TextFrame.TextRange", (was, new), &now.levels, &mut output)?;
        }
        (None, None) => {}
        _ => return None,
    }
    if let (Some(was), Some(own)) = (&was.table, &now.table) {
        for (row, (old, new)) in was.rows.iter().zip(&own.rows).enumerate() {
            for (column, (old, new)) in old.cells.iter().zip(&new.cells).enumerate() {
                let target = format!(
                    ".Table.Cell({}, {}).Shape.TextFrame.TextRange",
                    row + 1,
                    column + 1
                );
                text::changes(&target, (&old.text, &new.text), &now.levels, &mut output)?;
            }
        }
    }
    Some(output)
}

fn line(was: &Shape, now: &Shape, output: &mut Vec<String>) -> Option<()> {
    let (old, new) = (&was.look.line, &now.look.line);
    if old == new {
        return Some(());
    }
    if new.fill.is_none() {
        output.push(".Line.Visible = msoFalse".to_owned());
        return Some(());
    }
    let mut rest = new.clone();
    rest.fill.clone_from(&old.fill);
    rest.width = old.width;
    // Штрих и наконечники пишутся номерами, которых здесь не угадать.
    if rest != *old {
        return None;
    }
    if old.fill.is_none() {
        output.push(".Line.Visible = msoTrue".to_owned());
    }
    if old.width != new.width {
        output.push(format!(".Line.Weight = {}", points(new.width)));
    }
    if old.fill != new.fill {
        let Fill::Solid(own) = &new.fill else {
            return None;
        };
        output.extend(color(".Line.ForeColor", own)?);
    }
    Some(())
}

/// Цвет. `None` — у него есть поправки, которых в объектной модели нет.
pub(super) fn color(target: &str, own: &Color) -> Option<Vec<String>> {
    let base = Color {
        base: own.base,
        changes: Vec::new(),
    };
    let mut output = vec![match own.base {
        Base::Rgb(own) => format!("{target}.RGB = {}", rgb(own)),
        Base::Theme(slot) => format!("{target}.ObjectThemeColor = {}", theme(slot)),
    }];
    if !own.changes.is_empty() {
        let part = brightness(own);
        if shaded(base, part) != *own {
            return None;
        }
        output.push(format!("{target}.Brightness = {}", rounded(part)));
    }
    Some(output)
}

fn theme(slot: Slot) -> &'static str {
    match slot {
        Slot::Dark1 => "msoThemeColorDark1",
        Slot::Light1 => "msoThemeColorLight1",
        Slot::Dark2 => "msoThemeColorDark2",
        Slot::Light2 => "msoThemeColorLight2",
        Slot::Accent1 => "msoThemeColorAccent1",
        Slot::Accent2 => "msoThemeColorAccent2",
        Slot::Accent3 => "msoThemeColorAccent3",
        Slot::Accent4 => "msoThemeColorAccent4",
        Slot::Accent5 => "msoThemeColorAccent5",
        Slot::Accent6 => "msoThemeColorAccent6",
        Slot::Link => "msoThemeColorHyperlink",
        Slot::VisitedLink => "msoThemeColorFollowedHyperlink",
        Slot::Text1 => "msoThemeColorText1",
        Slot::Background1 => "msoThemeColorBackground1",
        Slot::Text2 => "msoThemeColorText2",
        Slot::Background2 => "msoThemeColorBackground2",
    }
}
