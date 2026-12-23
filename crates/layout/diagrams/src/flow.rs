//! Блок-схема: узлы стоят рядами, длинные связи огибают чужие узлы.

use ro_diagrams::{Direction, Flow, Link, NodeShape, Stroke};

use crate::Measure;
use crate::order::{Edge, arrange, ranks, reversed};
use crate::scene::{Anchor, Item, Outline, Paint, Point, Rect, Scene};
use crate::spread::spread;

/// Промежутки между узлами ряда и между рядами.
const BESIDE: f32 = 32.0;
const BETWEEN: f32 = 44.0;
/// Промежуток между связями, которые идут рядом.
const NARROW: f32 = 14.0;
/// Поле рамки группы и место её заголовка.
const PAD: f32 = 14.0;
const TITLE: f32 = 24.0;
/// Больше изгибов связи у читаемой схемы не бывает.
const MOST_BENDS: usize = 2000;
/// Точек на скруглении одного угла связи.
const BEND: usize = 6;

/// Узел или изгиб связи на пути через ряд.
struct Stop {
    /// Поперёк и вдоль направления схемы.
    size: (f32, f32),
    group: Option<usize>,
    is_node: bool,
}

pub fn layout(flow: &Flow, measure: Measure<'_>) -> Option<Scene> {
    let is_side = matches!(flow.direction, Direction::Left | Direction::Right);
    // Ряды считаются сверху вниз. Боковая схема получается перестановкой осей.
    let turned = |(width, height): (f32, f32)| match is_side {
        true => (height, width),
        false => (width, height),
    };
    let sizes: Vec<(f32, f32)> = flow
        .nodes
        .iter()
        .map(|node| node_size(node.shape, measure(&node.label), is_side))
        .collect();
    let labels: Vec<Option<(f32, f32)>> = flow
        .links
        .iter()
        .map(|link| (!link.label.is_empty()).then(|| measure(&link.label)))
        .collect();
    let mut stops: Vec<Stop> = flow
        .nodes
        .iter()
        .zip(&sizes)
        .map(|(node, size)| Stop {
            size: turned(*size),
            group: node.group,
            is_node: true,
        })
        .collect();
    let paths = paths(flow, &labels, &turned, &mut stops)?;
    let rows = &paths.rows;
    let widths: Vec<f32> = stops.iter().map(|stop| stop.size.0).collect();
    let gap = |a: usize, b: usize| {
        let (a, b) = (&stops[a], &stops[b]);
        let edge = if a.group == b.group { 0.0 } else { 2.0 * PAD };
        edge + if a.is_node || b.is_node {
            BESIDE
        } else {
            NARROW
        }
    };
    let across = spread(rows, &paths.pairs, &widths, &gap);
    let along = depths(rows, &stops, !flow.groups.is_empty());
    let point = |stop: usize, shift: f32| -> Point {
        let (x, y) = (across[stop], along[stop] + shift);
        match flow.direction {
            Direction::Down => (x, y),
            Direction::Up => (x, -y),
            Direction::Right => (y, x),
            Direction::Left => (-y, x),
        }
    };
    let places: Vec<Rect> = sizes
        .iter()
        .enumerate()
        .map(|(at, size)| Rect::around(point(at, 0.0), *size))
        .collect();
    let mut items = Vec::new();
    let mut area = places.iter().copied().reduce(|a, b| a.union(&b));
    let area = area.get_or_insert_default();
    groups(flow, &places, measure, &mut items, area);
    let mut texts = Vec::new();
    for (at, link) in flow.links.iter().enumerate() {
        let path = &paths.links[at];
        let mut points: Vec<Point> = Vec::with_capacity(path.stops.len() + 2);
        match path.stops.as_slice() {
            // Связь узла с самим собой обходит его угол.
            [node] => points.extend(own_loop(&places[*node])),
            stops => {
                points.extend(stops.iter().map(|stop| point(*stop, 0.0)));
                let last = points.len() - 1;
                let (first, end) = (places[link.from], places[link.to]);
                points[0] = edge(flow.nodes[link.from].shape, &first, points[1]);
                points[last] = edge(flow.nodes[link.to].shape, &end, points[last - 1]);
            }
        }
        if let Some(size) = labels[at] {
            let middle = match path.label {
                Some(stop) => point(stop, 0.0),
                None => points[points.len() / 2],
            };
            *area = area.union(&Rect::around(middle, size));
            if link.stroke != Stroke::Hidden {
                texts.push(Item::Text {
                    text: link.label.clone(),
                    at: middle,
                    anchor: Anchor::Center,
                    is_bold: false,
                    is_covering: true,
                });
            }
        }
        for (x, y) in &points {
            *area = area.union(&Rect::around((*x, *y), (0.0, 0.0)));
        }
        if link.stroke != Stroke::Hidden {
            items.push(line(link, &points));
        }
    }
    for (node, rect) in flow.nodes.iter().zip(&places) {
        items.push(Item::Shape {
            outline: Outline::Node(node.shape),
            rect: *rect,
            paint: Paint::Node,
        });
        if !node.label.is_empty() {
            items.push(Item::text(node.label.clone(), text_place(node.shape, rect)));
        }
    }
    items.append(&mut texts);
    Some(Scene::within(items, area.grown(4.0)))
}

fn line(link: &Link, points: &[Point]) -> Item {
    Item::Line {
        points: rounded(points),
        stroke: link.stroke,
        tail: link.tail,
        head: link.head,
    }
}

/// Путь связи через ряды.
struct Path {
    /// От начала связи к концу. Одна остановка — связь узла с самим собой.
    stops: Vec<usize>,
    /// Остановка, на которой стоит подпись.
    label: Option<usize>,
}

struct Paths {
    rows: Vec<Vec<usize>>,
    /// Соседние остановки: верхняя и нижняя.
    pairs: Vec<(usize, usize)>,
    links: Vec<Path>,
}

fn paths(
    flow: &Flow,
    labels: &[Option<(f32, f32)>],
    turned: &dyn Fn((f32, f32)) -> (f32, f32),
    stops: &mut Vec<Stop>,
) -> Option<Paths> {
    let count = flow.nodes.len();
    let edges: Vec<Edge> = flow
        .links
        .iter()
        .zip(labels)
        .map(|(link, label)| Edge {
            from: link.from,
            to: link.to,
            // Подписи нужен свой ряд между узлами.
            length: link.length.max(1 + usize::from(label.is_some())),
        })
        .collect();
    let is_back = reversed(count, &edges);
    let forward: Vec<Edge> = edges
        .iter()
        .zip(&is_back)
        .map(|(edge, is_back)| match is_back {
            true => Edge {
                from: edge.to,
                to: edge.from,
                ..*edge
            },
            false => *edge,
        })
        .collect();
    let straight: Vec<Edge> = forward
        .iter()
        .copied()
        .filter(|edge| edge.from != edge.to)
        .collect();
    let ranks = ranks(count, &straight);
    let depth = ranks.iter().max().map_or(0, |last| last + 1);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); depth];
    for (node, rank) in ranks.iter().enumerate() {
        rows[*rank].push(node);
    }
    let bends = straight
        .iter()
        .map(|edge| ranks[edge.to] - ranks[edge.from] - 1);
    if bends.sum::<usize>() > MOST_BENDS {
        return None;
    }
    let mut pairs = Vec::new();
    let mut links = Vec::with_capacity(edges.len());
    for (at, edge) in forward.iter().enumerate() {
        if edge.from == edge.to {
            links.push(Path {
                stops: vec![edge.from],
                label: None,
            });
            continue;
        }
        let (top, bottom) = (ranks[edge.from], ranks[edge.to]);
        let middle = labels[at].map(|size| ((top + bottom) / 2, turned(size)));
        let group = flow.nodes[edge.from].group;
        let group = group.filter(|_| flow.nodes[edge.to].group == group);
        let mut path = vec![edge.from];
        let mut label = None;
        for (rank, row) in rows.iter_mut().enumerate().take(bottom).skip(top + 1) {
            let own = middle.filter(|(place, _)| *place == rank);
            stops.push(Stop {
                size: own.map_or((0.0, 0.0), |(_, size)| (size.0 + 8.0, size.1)),
                group,
                is_node: false,
            });
            let stop = stops.len() - 1;
            label = label.or(own.map(|_| stop));
            row.push(stop);
            path.push(stop);
        }
        path.push(edge.to);
        pairs.extend(path.windows(2).map(|pair| (pair[0], pair[1])));
        if is_back[at] {
            path.reverse();
        }
        links.push(Path { stops: path, label });
    }
    let groups: Vec<Option<usize>> = stops.iter().map(|stop| stop.group).collect();
    arrange(&mut rows, &pairs, &groups);
    Some(Paths { rows, pairs, links })
}

/// Середины рядов вдоль направления схемы.
fn depths(rows: &[Vec<usize>], stops: &[Stop], has_groups: bool) -> Vec<f32> {
    let mut output = vec![0.0; stops.len()];
    let between = BETWEEN + if has_groups { TITLE } else { 0.0 };
    let mut at = 0.0;
    for row in rows {
        let height = row
            .iter()
            .map(|stop| stops[*stop].size.1)
            .fold(0.0, f32::max);
        // Ряд из одних изгибов не должен раздвигать узлы вдвое.
        let is_bend = row.iter().all(|stop| !stops[*stop].is_node);
        for stop in row {
            output[*stop] = at + height / 2.0;
        }
        at += height + if is_bend { between * 0.6 } else { between };
    }
    output
}

fn groups(
    flow: &Flow,
    places: &[Rect],
    measure: Measure<'_>,
    items: &mut Vec<Item>,
    area: &mut Rect,
) {
    let mut frames: Vec<Option<Rect>> = vec![None; flow.groups.len()];
    for (node, rect) in flow.nodes.iter().zip(places) {
        if let Some(group) = node.group {
            join(&mut frames[group], rect);
        }
    }
    // Вложенная группа записана позже внешней, поэтому обход с конца.
    for at in (0..flow.groups.len()).rev() {
        let Some(inner) = frames[at] else {
            continue;
        };
        let title = measure(&flow.groups[at].title);
        let mut frame = inner.grown(PAD);
        let height = title.1 + 6.0;
        (frame.top, frame.height) = (frame.top - height, frame.height + height);
        let missing = (title.0 + 2.0 * PAD - frame.width).max(0.0);
        (frame.left, frame.width) = (frame.left - missing / 2.0, frame.width + missing);
        frames[at] = Some(frame);
        if let Some(parent) = flow.groups[at].parent {
            join(&mut frames[parent], &frame);
        }
    }
    for (group, frame) in flow.groups.iter().zip(frames) {
        let Some(frame) = frame else {
            continue;
        };
        *area = area.union(&frame);
        items.push(Item::Shape {
            outline: Outline::Frame,
            rect: frame,
            paint: Paint::Group,
        });
        let height = measure(&group.title).1;
        let at = (frame.center().0, frame.top + 6.0 + height / 2.0);
        items.push(Item::text(group.title.clone(), at));
    }
}

fn join(known: &mut Option<Rect>, rect: &Rect) {
    *known = Some(known.map_or(*rect, |known| known.union(rect)));
}

/// Размер узла вокруг его подписи.
fn node_size(shape: NodeShape, (width, height): (f32, f32), is_side: bool) -> (f32, f32) {
    let (width, height) = (width + 28.0, height + 18.0);
    match shape {
        NodeShape::Circle | NodeShape::DoubleCircle => {
            let side = f32::hypot(width - 10.0, height - 6.0);
            let side = side
                + if shape == NodeShape::Circle {
                    0.0
                } else {
                    10.0
                };
            (side, side)
        }
        // Подпись занимает половину ромба по каждой оси.
        NodeShape::Diamond => {
            let side = (width + height * 1.2).max(36.0);
            (side, (height * 2.0).max(side * 0.55))
        }
        NodeShape::Hexagon => (width + height * 0.6, height),
        NodeShape::Parallelogram
        | NodeShape::ParallelogramBack
        | NodeShape::Trapezoid
        | NodeShape::TrapezoidBack => (width + height * 0.8, height),
        NodeShape::Flag => (width + height * 0.4, height),
        NodeShape::Cylinder => (width, height + 16.0),
        NodeShape::Subroutine => (width + 14.0, height),
        NodeShape::Start => (16.0, 16.0),
        NodeShape::Finish => (20.0, 20.0),
        NodeShape::Bar if is_side => (6.0, 70.0),
        NodeShape::Bar => (70.0, 6.0),
        NodeShape::Box | NodeShape::Round | NodeShape::Stadium => (width, height),
    }
}

fn text_place(shape: NodeShape, rect: &Rect) -> Point {
    let (x, y) = rect.center();
    match shape {
        NodeShape::Cylinder => (x, y + 6.0),
        NodeShape::Flag => (x + rect.height * 0.15, y),
        _ => (x, y),
    }
}

/// Точка на краю узла в сторону `to`.
fn edge(shape: NodeShape, rect: &Rect, to: Point) -> Point {
    let (x, y) = rect.center();
    let (dx, dy) = (to.0 - x, to.1 - y);
    let (half_x, half_y) = (rect.width / 2.0, rect.height / 2.0);
    if dx.abs() + dy.abs() < 0.01 {
        return (x, y);
    }
    let share = match shape {
        NodeShape::Circle | NodeShape::DoubleCircle | NodeShape::Start | NodeShape::Finish => {
            half_x / f32::hypot(dx, dy)
        }
        NodeShape::Diamond => 1.0 / (dx.abs() / half_x + dy.abs() / half_y),
        _ => {
            let side = |half: f32, way: f32| match way.abs() < 0.001 {
                true => f32::INFINITY,
                false => half / way.abs(),
            };
            side(half_x, dx).min(side(half_y, dy))
        }
    };
    let share = share.min(1.0);
    (x + dx * share, y + dy * share)
}

fn own_loop(rect: &Rect) -> [Point; 4] {
    let (right, top) = (rect.right(), rect.top);
    let y = rect.center().1;
    let x = right - rect.width.min(40.0) / 2.0;
    [(x, top), (x, top - 18.0), (right + 18.0, y), (right, y)]
}

/// Скругляет углы ломаной.
fn rounded(points: &[Point]) -> Vec<Point> {
    let middle = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let [first, .., last] = points else {
        return points.to_vec();
    };
    let mut output = vec![*first];
    for corner in points.windows(3) {
        let (from, to) = (middle(corner[0], corner[1]), middle(corner[1], corner[2]));
        for step in 0..=BEND {
            let share = step as f32 / BEND as f32;
            let back = 1.0 - share;
            let part = |a: f32, b: f32, c: f32| {
                back * back * a + 2.0 * back * share * b + share * share * c
            };
            output.push((
                part(from.0, corner[1].0, to.0),
                part(from.1, corner[1].1, to.1),
            ));
        }
    }
    output.push(*last);
    output
}
