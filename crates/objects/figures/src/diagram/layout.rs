//! Раскладка схемы: список, процесс, цикл и иерархия.

use std::f64::consts::TAU;
use std::sync::Arc;

use ro_shapes::{
    Color, ColorChange, Definition, Fill, Geometry, Line, Look, PathDefinition, Shade, Slot, Step,
};

use super::{DiagramKind, Node};
use crate::{Anchor, BREAK, Body, Figure, Frame, Paragraph, Part, Run, Side, Style, TURN};

/// Кегль текста в пунктах, из которого подбирается подходящий.
const LARGEST: u32 = 40;
const SMALLEST_TEXT: u32 = 5;
/// Поля текста внутри блока в пунктах.
const INSET: f64 = 4.0;
/// Средняя ширина буквы и высота строки в долях кегля.
const LETTER: f64 = 0.56;
const LINE: f64 = 1.22;

/// Блок с узлом и его подпунктами, в пунктах.
struct Block {
    frame: Frame,
    lines: Vec<String>,
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// Фигуры схемы в долях рамки.
pub(super) fn parts(
    kind: DiagramKind,
    color: &Color,
    nodes: &[Node],
    (width, height): (f64, f64),
) -> Vec<Part> {
    let size = (width.max(1.0), height.max(1.0));
    let mut output = Vec::new();
    let blocks = match kind {
        DiagramKind::List => list(nodes, size),
        DiagramKind::Process => process(nodes, size, color, &mut output),
        DiagramKind::Cycle => cycle(nodes, size, color, &mut output),
        DiagramKind::Hierarchy => hierarchy(nodes, size, color, &mut output),
    };
    // Все блоки набраны одним кеглем, как в Office.
    let text = blocks.iter().map(fitting).min().unwrap_or(LARGEST);
    output.extend(blocks.into_iter().map(|own| Part {
        frame: own.frame,
        figure: block(&own.lines, text, color),
    }));
    for part in &mut output {
        part.frame.x /= size.0;
        part.frame.width /= size.0;
        part.frame.y /= size.1;
        part.frame.height /= size.1;
    }
    output
}

/// Узлы верхнего уровня вместе с подпунктами.
fn groups(nodes: &[Node]) -> Vec<Vec<String>> {
    let mut output: Vec<Vec<String>> = Vec::new();
    for node in nodes {
        match output.last_mut() {
            Some(own) if node.level > 0 => {
                let indent = "\u{a0}\u{a0}".repeat(node.level - 1);
                own.push(format!("{indent}•\u{a0}{}", node.text));
            }
            _ => output.push(vec![node.text.clone()]),
        }
    }
    output
}

fn list(nodes: &[Node], (width, height): (f64, f64)) -> Vec<Block> {
    const GAP: f64 = 0.15;
    let groups = groups(nodes);
    let count = groups.len().max(1) as f64;
    let own = height / (count + GAP * (count - 1.0));
    let place = |index: usize| frame(0.0, index as f64 * own * (1.0 + GAP), width, own);
    let blocks = groups.into_iter().enumerate();
    blocks
        .map(|(index, lines)| Block {
            frame: place(index),
            lines,
        })
        .collect()
}

fn process(
    nodes: &[Node],
    (width, height): (f64, f64),
    color: &Color,
    output: &mut Vec<Part>,
) -> Vec<Block> {
    const GAP: f64 = 0.4;
    let groups = groups(nodes);
    let count = groups.len().max(1) as f64;
    let own = width / (count + GAP * (count - 1.0));
    let is_plain = groups.iter().all(|lines| lines.len() == 1);
    let high = height.min(own * if is_plain { 0.6 } else { 1.5 });
    let top = (height - high) / 2.0;
    let mut blocks = Vec::new();
    for (index, lines) in groups.into_iter().enumerate() {
        let left = index as f64 * own * (1.0 + GAP);
        if index > 0 {
            let size = (own * 0.22, own * 0.25);
            let middle = (left - own * GAP / 2.0, height / 2.0);
            output.push(arrow(middle, size, 0, color));
        }
        blocks.push(Block {
            frame: frame(left, top, own, high),
            lines,
        });
    }
    blocks
}

fn cycle(
    nodes: &[Node],
    (width, height): (f64, f64),
    color: &Color,
    output: &mut Vec<Part>,
) -> Vec<Block> {
    const TALL: f64 = 0.65;
    let groups = groups(nodes);
    let count = groups.len().max(1);
    if count == 1 {
        let own = width.min(height / TALL) * 0.6;
        let place = frame(
            (width - own) / 2.0,
            (height - own * TALL) / 2.0,
            own,
            own * TALL,
        );
        let blocks = groups.into_iter();
        return blocks
            .map(|lines| Block {
                frame: place,
                lines,
            })
            .collect();
    }
    let step = TAU / count as f64;
    // Ширина блока в долях радиуса: между соседями остаётся место стрелке.
    let share = (2.0 * (step / 2.0).sin() * 0.62).min(1.1);
    let radius = (height / (2.0 + TALL * share)).min(width / (2.0 + share));
    let own = (radius * share, radius * share * TALL);
    let point = |turn: f64| {
        let (sin, cos) = (turn * step).sin_cos();
        (width / 2.0 + radius * sin, height / 2.0 - radius * cos)
    };
    let mut blocks = Vec::new();
    for (index, lines) in groups.into_iter().enumerate() {
        let (x, y) = point(index as f64);
        let turn = (index as f64 + 0.5) / count as f64 * TURN as f64;
        let size = (own.0 * 0.24, own.0 * 0.28);
        output.push(arrow(
            point(index as f64 + 0.5),
            size,
            turn.round() as i64,
            color,
        ));
        blocks.push(Block {
            frame: frame(x - own.0 / 2.0, y - own.1 / 2.0, own.0, own.1),
            lines,
        });
    }
    blocks
}

fn hierarchy(
    nodes: &[Node],
    (width, height): (f64, f64),
    color: &Color,
    output: &mut Vec<Part>,
) -> Vec<Block> {
    const GAP: f64 = 0.2;
    const ROW: f64 = 0.4;
    const TALL: f64 = 0.6;
    let parents = parents(nodes);
    // Середины блоков в столбцах: лист занимает свой, родитель стоит над
    // серединой детей.
    let mut centers = vec![0.0; nodes.len()];
    let mut leaves = 0.0;
    for index in (0..nodes.len()).rev() {
        let mut children = (index + 1..nodes.len()).filter(|at| parents[*at] == Some(index));
        centers[index] = match children.next() {
            Some(first) => {
                let last = children.next_back().unwrap_or(first);
                (centers[first] + centers[last]) / 2.0
            }
            None => {
                leaves += 1.0;
                -leaves
            }
        };
    }
    let rows = nodes.iter().map(|node| node.level).max().unwrap_or(0) as f64 + 1.0;
    let columns = f64::max(leaves, 1.0);
    let across = width / (columns + GAP * (columns - 1.0));
    let down = height / (TALL * (rows + ROW * (rows - 1.0)));
    let own = across.min(down);
    let high = own * TALL;
    let whole = own * (columns + GAP * (columns - 1.0));
    let left = (width - whole) / 2.0;
    let top = (height - high * (rows + ROW * (rows - 1.0))) / 2.0;
    let place = |index: usize| {
        let column = centers[index] + columns;
        let row = nodes[index].level as f64;
        frame(
            left + column * own * (1.0 + GAP),
            top + row * high * (1.0 + ROW),
            own,
            high,
        )
    };
    for (index, parent) in parents.iter().enumerate() {
        if let Some(parent) = parent {
            output.push(connector(&place(*parent), &place(index), color));
        }
    }
    let blocks = nodes.iter().enumerate();
    blocks
        .map(|(index, node)| Block {
            frame: place(index),
            lines: vec![node.text.clone()],
        })
        .collect()
}

/// Ближайший предыдущий узел уровнем выше.
pub(super) fn parents(nodes: &[Node]) -> Vec<Option<usize>> {
    let mut path: Vec<usize> = Vec::new();
    let mut output = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        path.truncate(node.level);
        output.push(path.last().copied());
        path.push(index);
    }
    output
}

/// Самый крупный кегль, с которым текст помещается в блок.
fn fitting(own: &Block) -> u32 {
    let width = (own.frame.width - 2.0 * INSET).max(1.0);
    let height = (own.frame.height - 2.0 * INSET).max(1.0);
    let fits = |size: &u32| {
        let size = f64::from(*size);
        let letters = width / (size * LETTER);
        let mut rows = 0;
        for line in own.lines.iter().flat_map(|line| line.split(BREAK)) {
            rows += 1;
            let mut used = 0.0;
            for word in line.split(' ') {
                let word = word.chars().count() as f64;
                if word > letters {
                    return false;
                }
                if used > 0.0 && used + 1.0 + word > letters {
                    rows += 1;
                    used = word;
                } else {
                    used += word + if used > 0.0 { 1.0 } else { 0.0 };
                }
            }
        }
        f64::from(rows) * size * LINE <= height
    };
    let sizes = (SMALLEST_TEXT..=LARGEST).rev();
    sizes.into_iter().find(fits).unwrap_or(SMALLEST_TEXT)
}

fn block(lines: &[String], size: u32, color: &Color) -> Figure {
    let style = Style {
        color: Some(Color::theme(Slot::Light1)),
        ..Style::sized(size * 100)
    };
    let side = match lines.len() {
        0 | 1 => Side::Center,
        _ => Side::Start,
    };
    let paragraphs = lines.iter().map(|text| {
        let run = (!text.is_empty()).then(|| Run {
            text: text.clone(),
            style: style.clone(),
        });
        Paragraph::new(side, run.into_iter().collect(), style.clone())
    });
    let inset = (INSET * crate::EMU) as i64;
    Figure {
        geometry: Geometry::preset("roundRect"),
        look: Look {
            fill: Fill::Solid(color.clone()),
            line: Line::solid(Color::theme(Slot::Light1), 12_700),
            ..Look::default()
        },
        body: Some(Body {
            paragraphs: paragraphs.collect(),
            anchor: Anchor::Middle,
            insets: [inset; 4],
            ..Body::default()
        }),
        ..Figure::default()
    }
}

fn arrow((x, y): (f64, f64), size: (f64, f64), rotation: i64, color: &Color) -> Part {
    Part {
        frame: frame(x - size.0 / 2.0, y - size.1 / 2.0, size.0, size.1),
        figure: Figure {
            geometry: Geometry::preset("rightArrow"),
            look: Look {
                fill: Fill::Solid(color.clone().with(ColorChange::Tint, 60_000)),
                ..Look::default()
            },
            rotation,
            ..Figure::default()
        },
    }
}

/// Ломаная от низа родителя к верху узла.
fn connector(from: &Frame, to: &Frame, color: &Color) -> Part {
    let start = (from.x + from.width / 2.0, from.y + from.height);
    let end = (to.x + to.width / 2.0, to.y);
    let (a, b) = match start.0 <= end.0 {
        true => ("0", "100"),
        false => ("100", "0"),
    };
    let point = |x: &str, y: &str| [x.to_owned(), y.to_owned()];
    let path = PathDefinition {
        width: Some(100),
        height: Some(100),
        shade: Shade::None,
        is_stroked: true,
        steps: vec![
            Step::Move(point(a, "0")),
            Step::Line(point(a, "50")),
            Step::Line(point(b, "50")),
            Step::Line(point(b, "100")),
        ],
    };
    let definition = Definition {
        paths: vec![path],
        ..Definition::default()
    };
    Part {
        frame: frame(
            start.0.min(end.0),
            start.1,
            (end.0 - start.0).abs(),
            end.1 - start.1,
        ),
        figure: Figure {
            geometry: Geometry::Custom(Arc::new(definition)),
            look: Look {
                line: Line::solid(color.clone(), 12_700),
                ..Look::default()
            },
            ..Figure::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Diagram, FigureChange};

    #[test]
    fn every_kind_stays_inside_its_frame() {
        let text = "Первый узел\n\tподпункт\n\tещё один\nВторой\nТретий";
        let change = FigureChange {
            text: Some(text.to_owned()),
            ..FigureChange::default()
        };
        for kind in DiagramKind::ALL {
            let own = Diagram::new(kind).changed(&change).unwrap();
            for size in [(400.0, 200.0), (120.0, 300.0)] {
                let parts = own.parts(size);
                let texts = parts.iter().filter(|own| own.figure.body.is_some());
                assert!(texts.count() >= 3);
                for part in parts.iter() {
                    let own = part.frame;
                    let far = (own.x + own.width).max(own.y + own.height);
                    assert!(own.x.min(own.y) > -1e-6 && far < 1.0 + 1e-6, "{kind:?}");
                }
            }
        }
    }
}
