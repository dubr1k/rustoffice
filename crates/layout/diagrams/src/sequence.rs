//! Диаграмма последовательности: участники столбцами, сообщения сверху вниз.

use ro_diagrams::{End, Message, Note, NoteSide, Sequence, Step, Stroke};

use crate::Measure;
use crate::scene::{Anchor, Item, Outline, Paint, Rect, Scene};

const GAP: f32 = 36.0;
const LEAST: f32 = 110.0;
/// Место между соседними шагами.
const STEP: f32 = 16.0;
/// Ширина петли сообщения самому себе.
const LOOP: f32 = 36.0;

/// Открытая рамка: верх, вложенность и крайние участники.
struct Frame {
    top: f32,
    kind: String,
    title: String,
    left: f32,
    right: f32,
    /// Черты между частями с их условиями.
    parts: Vec<(f32, String)>,
}

struct Page<'a> {
    measure: Measure<'a>,
    /// Середины столбцов.
    columns: Vec<f32>,
    y: f32,
    items: Vec<Item>,
    frames: Vec<Frame>,
    area: Rect,
}

pub fn layout(sequence: &Sequence, measure: Measure<'_>) -> Scene {
    let heads: Vec<(f32, f32)> = sequence
        .people
        .iter()
        .map(|(name, is_actor)| {
            let (width, height) = measure(name);
            let figure = if *is_actor { 34.0 } else { 0.0 };
            ((width + 28.0).max(LEAST), height + 18.0 + figure)
        })
        .collect();
    let columns = columns(sequence, &heads, measure);
    let head = heads.iter().map(|(_, height)| *height).fold(0.0, f32::max);
    let title = match sequence.title.is_empty() {
        true => 0.0,
        false => measure(&sequence.title).1 + 16.0,
    };
    let left = columns[0] - heads[0].0 / 2.0;
    let last = columns.len() - 1;
    let right = columns[last] + heads[last].0 / 2.0;
    let mut page = Page {
        measure,
        columns,
        y: title + head + STEP,
        items: Vec::new(),
        frames: Vec::new(),
        area: Rect {
            left,
            top: 0.0,
            width: right - left,
            height: 0.0,
        },
    };
    if title > 0.0 {
        page.items.push(Item::Text {
            text: sequence.title.clone(),
            at: ((left + right) / 2.0, (title - 16.0) / 2.0),
            anchor: Anchor::Center,
            is_bold: true,
            is_covering: false,
        });
    }
    for step in &sequence.steps {
        match step {
            Step::Message(message) => page.message(message),
            Step::Note(note) => page.note(note),
            Step::Open(block) => page.open(&block.kind, &block.title),
            Step::Next(title) => page.next(title),
            Step::Close => page.close(),
        }
    }
    let bottom = page.y + 4.0;
    let mut items = Vec::new();
    for (at, (name, is_actor)) in sequence.people.iter().enumerate() {
        let x = page.columns[at];
        items.push(Item::Line {
            points: vec![(x, title + head), (x, bottom)],
            stroke: Stroke::Dotted,
            tail: End::None,
            head: End::None,
        });
        person(&mut items, name, *is_actor, (x, title + head), heads[at]);
    }
    items.append(&mut page.items);
    page.area.height = bottom.max(page.area.bottom());
    Scene::within(items, page.area.grown(4.0))
}

/// Участник над своей линией. `(x, bottom)` — её начало.
fn person(
    items: &mut Vec<Item>,
    name: &str,
    is_actor: bool,
    (x, bottom): (f32, f32),
    (width, height): (f32, f32),
) {
    let rect = Rect::around((x, bottom - height / 2.0), (width, height));
    if is_actor {
        items.push(Item::Shape {
            outline: Outline::Person,
            rect: Rect::around((x, rect.top + 18.0), (24.0, 34.0)),
            paint: Paint::Node,
        });
        let text = (height - 34.0) / 2.0;
        items.push(Item::text(name, (x, bottom - text)));
        return;
    }
    items.push(Item::Shape {
        outline: Outline::Node(ro_diagrams::NodeShape::Box),
        rect,
        paint: Paint::Node,
    });
    items.push(Item::text(name, rect.center()));
}

/// Столбцы раздвигаются так, чтобы подписи сообщений поместились.
fn columns(sequence: &Sequence, heads: &[(f32, f32)], measure: Measure<'_>) -> Vec<f32> {
    let mut gaps: Vec<f32> = heads
        .windows(2)
        .map(|pair| (pair[0].0 + pair[1].0) / 2.0 + GAP)
        .collect();
    for step in &sequence.steps {
        let (from, to, width) = match step {
            Step::Message(own) if own.from == own.to => {
                (own.from, own.from + 1, measure(&own.text).0 + LOOP + 16.0)
            }
            Step::Message(own) => {
                let (from, to) = (own.from.min(own.to), own.from.max(own.to));
                (from, to, measure(&own.text).0 + 24.0)
            }
            Step::Note(own) if own.side == NoteSide::Right => {
                (own.to, own.to + 1, measure(&own.text).0 + 40.0)
            }
            Step::Note(own) if own.side == NoteSide::Left && own.from > 0 => {
                (own.from - 1, own.from, measure(&own.text).0 + 40.0)
            }
            _ => continue,
        };
        if to >= heads.len() {
            continue;
        }
        let known: f32 = gaps[from..to].iter().sum();
        let missing = (width - known).max(0.0) / (to - from) as f32;
        for gap in &mut gaps[from..to] {
            *gap += missing;
        }
    }
    let mut at = 0.0;
    let mut output = vec![0.0];
    for gap in gaps {
        at += gap;
        output.push(at);
    }
    output
}

impl Page<'_> {
    /// Расширяет диаграмму и открытые рамки.
    fn cover(&mut self, left: f32, right: f32) {
        let depth = self.frames.len();
        for (at, frame) in self.frames.iter_mut().enumerate() {
            // Внешняя рамка шире внутренней.
            let pad = 10.0 + 8.0 * (depth - at) as f32;
            frame.left = frame.left.min(left - pad);
            frame.right = frame.right.max(right + pad);
        }
        let pad = if depth > 0 {
            10.0 + 8.0 * depth as f32
        } else {
            0.0
        };
        let area = &mut self.area;
        let end = area.right().max(right + pad);
        area.left = area.left.min(left - pad);
        area.width = end - area.left;
    }

    fn message(&mut self, own: &Message) {
        let (from, to) = (self.columns[own.from], self.columns[own.to]);
        let (width, height) = match own.text.is_empty() {
            true => (0.0, 0.0),
            false => (self.measure)(&own.text),
        };
        let stroke = match own.is_dotted {
            true => Stroke::Dotted,
            false => Stroke::Solid,
        };
        let is_own = own.from == own.to;
        let points = if is_own {
            let (top, bottom) = (self.y + 4.0, self.y + 24.0_f32.max(height + 8.0));
            let far = from + LOOP;
            if height > 0.0 {
                self.items.push(Item::Text {
                    text: own.text.clone(),
                    at: (far + 6.0, (top + bottom) / 2.0),
                    anchor: Anchor::Left,
                    is_bold: false,
                    is_covering: true,
                });
            }
            self.cover(from, far + 6.0 + width);
            self.y = bottom;
            vec![(from, top), (far, top), (far, bottom), (from, bottom)]
        } else {
            let middle = (from + to) / 2.0;
            if height > 0.0 {
                let mut text = Item::text(own.text.clone(), (middle, self.y + height / 2.0));
                if let Item::Text { is_covering, .. } = &mut text {
                    *is_covering = true;
                }
                self.items.push(text);
            }
            self.cover(
                from.min(to).min(middle - width / 2.0),
                from.max(to).max(middle + width / 2.0),
            );
            self.y += height + 5.0;
            vec![(from, self.y), (to, self.y)]
        };
        self.items.push(Item::Line {
            points,
            stroke,
            tail: own.tail,
            head: own.head,
        });
        self.y += STEP;
    }

    fn note(&mut self, own: &Note) {
        let (width, height) = (self.measure)(&own.text);
        let (width, height) = (width + 20.0, height + 12.0);
        let (from, to) = (self.columns[own.from], self.columns[own.to]);
        let rect = match own.side {
            NoteSide::Left => Rect::around((from - 10.0 - width / 2.0, 0.0), (width, height)),
            NoteSide::Right => Rect::around((to + 10.0 + width / 2.0, 0.0), (width, height)),
            NoteSide::Over => {
                let whole = width.max(to - from + 40.0);
                Rect::around(((from + to) / 2.0, 0.0), (whole, height))
            }
        };
        let rect = Rect {
            top: self.y,
            ..rect
        };
        self.cover(rect.left, rect.right());
        self.items.push(Item::Shape {
            outline: Outline::Note,
            rect,
            paint: Paint::Note,
        });
        self.items.push(Item::text(own.text.clone(), rect.center()));
        self.y = rect.bottom() + STEP;
    }

    fn open(&mut self, kind: &str, title: &str) {
        self.frames.push(Frame {
            top: self.y,
            kind: kind.to_owned(),
            title: title.to_owned(),
            left: f32::INFINITY,
            right: f32::NEG_INFINITY,
            parts: Vec::new(),
        });
        self.y += (self.measure)(&format!("{kind} {title}")).1 + STEP;
    }

    fn next(&mut self, title: &str) {
        let height = (self.measure)(title).1;
        if let Some(frame) = self.frames.last_mut() {
            frame.parts.push((self.y, title.to_owned()));
        }
        self.y += height + STEP;
    }

    fn close(&mut self) {
        let Some(mut frame) = self.frames.pop() else {
            return;
        };
        if frame.left > frame.right {
            // Пустая рамка стоит у первого участника.
            (frame.left, frame.right) = (self.columns[0] - 40.0, self.columns[0] + 40.0);
        }
        let name = match frame.title.is_empty() {
            true => frame.kind.clone(),
            false => format!("{} [{}]", frame.kind, frame.title),
        };
        let mut texts = vec![(frame.top, name, true)];
        for (top, title) in frame.parts {
            self.items.push(Item::Line {
                points: vec![(frame.left, top), (frame.right, top)],
                stroke: Stroke::Dotted,
                tail: End::None,
                head: End::None,
            });
            if !title.is_empty() {
                texts.push((top, format!("[{title}]"), false));
            }
        }
        for (top, text, is_bold) in texts {
            let (width, height) = (self.measure)(&text);
            frame.right = frame.right.max(frame.left + width + 16.0);
            self.items.push(Item::Text {
                text,
                at: (frame.left + 6.0, top + 4.0 + height / 2.0),
                anchor: Anchor::Left,
                is_bold,
                is_covering: true,
            });
        }
        let rect = Rect {
            left: frame.left,
            top: frame.top,
            width: frame.right - frame.left,
            height: self.y - frame.top,
        };
        // Рамка лежит под своими сообщениями.
        self.items.insert(
            0,
            Item::Shape {
                outline: Outline::Frame,
                rect,
                paint: Paint::Group,
            },
        );
        self.cover(rect.left, rect.right());
        self.y += STEP;
    }
}
