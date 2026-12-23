//! Вёрстка узлов формулы.

use egui::{Color32, Context, pos2, vec2};
use ro_equations::{Equation, Node, Placement, Row, Style, is_limit_name, usual_placement};
use ro_view_kit::Fonts;

use crate::block::{Block, Drawing};
use crate::sign;
use crate::text::{Before, Letters};

/// Высота оси над базовой линией в долях кегля: на ней стоят черта дроби,
/// минус и середина скобок.
const AXIS: f32 = 0.26;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    /// Формула на собственной строке.
    Display,
    Inline,
    Script,
    /// Индекс у индекса. Мельче уже не читается.
    Tiny,
}

#[derive(Clone, Copy)]
struct Scale {
    level: Level,
    /// Кегль основного текста.
    size: f32,
}

impl Scale {
    fn em(self) -> f32 {
        self.size
            * match self.level {
                Level::Display | Level::Inline => 1.0,
                Level::Script => 0.72,
                Level::Tiny => 0.55,
            }
    }

    fn axis(self) -> f32 {
        AXIS * self.em()
    }

    fn thin(self) -> f32 {
        (self.em() / 18.0).max(1.0)
    }

    fn is_tight(self) -> bool {
        matches!(self.level, Level::Script | Level::Tiny)
    }

    fn at(self, level: Level) -> Self {
        Self { level, ..self }
    }

    fn script(self) -> Self {
        self.at(match self.level {
            Level::Display | Level::Inline => Level::Script,
            Level::Script | Level::Tiny => Level::Tiny,
        })
    }

    /// Числитель и знаменатель.
    fn part(self) -> Self {
        self.at(match self.level {
            Level::Display => Level::Inline,
            Level::Inline => Level::Script,
            Level::Script | Level::Tiny => Level::Tiny,
        })
    }

    /// Ячейки матрицы и системы.
    fn cell(self) -> Self {
        match self.level {
            Level::Display => self.at(Level::Inline),
            _ => self,
        }
    }
}

/// Верстает формулу кеглем `size`. `is_display` — формула стоит отдельной
/// строкой, поэтому дроби и пределы крупнее.
pub fn draw(
    ctx: &Context,
    fonts: &mut Fonts,
    equation: &Equation,
    size: f32,
    color: Color32,
    is_display: bool,
) -> Drawing {
    let level = match is_display {
        true => Level::Display,
        false => Level::Inline,
    };
    let mut letters = Letters { ctx, fonts, color };
    let block = row(&mut letters, equation.row(), Scale { level, size });
    Drawing { block, color }
}

fn row(letters: &mut Letters<'_>, row: &Row, scale: Scale) -> Block {
    nodes(letters, row.nodes(), scale, Before::Nothing)
}

fn nodes(letters: &mut Letters<'_>, nodes: &[Node], scale: Scale, mut before: Before) -> Block {
    let mut output = Block::default();
    for node in nodes {
        if let Node::Text { text, style } = node {
            let (em, is_tight) = (scale.em(), scale.is_tight());
            before = letters.append(&mut output, text, *style, em, is_tight, before);
            continue;
        }
        // Функция и большой оператор не прилипают к множителю слева.
        let is_word = matches!(node, Node::Function { .. } | Node::Operator { .. });
        if is_word && before == Before::Operand {
            output.append(Block::space(0.17 * scale.em()));
        }
        output.append(part(letters, node, scale));
        before = Before::Operand;
    }
    output
}

fn part(letters: &mut Letters<'_>, node: &Node, scale: Scale) -> Block {
    let em = scale.em();
    match node {
        Node::Text { .. } => nodes(letters, std::slice::from_ref(node), scale, Before::Nothing),
        Node::Fraction { top, bottom } => {
            let top = row(letters, top, scale.part());
            let bottom = row(letters, bottom, scale.part());
            fraction(top, bottom, scale)
        }
        Node::Script { base, sub, sup } => {
            let base = row(letters, base, scale);
            let mut small = |part: &Option<Row>| {
                let part = part.as_ref()?;
                Some(row(letters, part, scale.script()))
            };
            let (sub, sup) = (small(sub), small(sup));
            scripts(base, sub, sup, em, 0.0)
        }
        Node::Root { degree, body } => {
            let body = row(letters, body, scale);
            let root = sign::radical(body, em, scale.thin());
            let Some(degree) = degree else { return root };
            let degree = row(letters, degree, scale.at(Level::Tiny));
            // Показатель стоит над коротким плечом знака и сдвигает его вправо.
            let left = (degree.width - 0.2 * em).max(0.0);
            let lift = (0.5 * root.height() - root.down + 0.12 * em + degree.down).max(0.3 * em);
            let mut output = Block::default();
            output.put(vec2(left, 0.0), root);
            output.put(vec2(0.0, -lift), degree);
            output
        }
        Node::Operator {
            symbol,
            placement,
            sub,
            sup,
            body,
        } => {
            let is_display = scale.level == Level::Display;
            // Интеграл выше суммы.
            let grow = match (is_display, usual_placement(*symbol)) {
                (true, Placement::Side) => 2.0,
                (true, Placement::UnderOver) => 1.6,
                (false, Placement::Side) => 1.35,
                (false, Placement::UnderOver) => 1.15,
            };
            let text = symbol.encode_utf8(&mut [0; 4]).to_owned();
            let glyph = letters.word(&text, false, false, em * grow);
            let shift = (glyph.up - glyph.down) / 2.0 - scale.axis();
            let mut base = Block::default();
            base.put(vec2(0.0, shift), glyph);
            let mut small = |part: &Option<Row>| {
                let part = part.as_ref()?;
                Some(row(letters, part, scale.script()))
            };
            let (low, high) = (small(sub), small(sup));
            let mut output = match placement {
                Placement::UnderOver if is_display => stacked(base, low, high, em),
                // Знак интеграла наклонён, нижний предел стоит ближе к нему.
                Placement::Side => scripts(base, low, high, em, 0.2 * em * grow),
                Placement::UnderOver => scripts(base, low, high, em, 0.0),
            };
            output.append(Block::space(0.17 * em));
            output.append(row(letters, body, scale));
            output
        }
        Node::Fence {
            open,
            separator,
            close,
            parts,
        } => {
            let parts: Vec<Block> = parts.iter().map(|part| row(letters, part, scale)).collect();
            fence(letters, (*open, *separator, *close), parts, scale)
        }
        Node::Matrix(rows) => {
            let cell = scale.cell();
            let rows = rows.iter().map(|cells| {
                let cells = cells.iter().map(|part| row(letters, part, cell));
                cells.collect()
            });
            table(rows.collect(), |_| Side::Center, 0.9 * em, scale)
        }
        Node::Lines(lines) => {
            let cell = scale.cell();
            let rows = lines.iter().map(|line| {
                let cells = cells(line).into_iter().enumerate();
                let cells = cells.map(|(index, part)| {
                    // Знак равенства в начале второй части сохраняет промежуток.
                    let before = match index {
                        0 => Before::Nothing,
                        _ => Before::Operand,
                    };
                    let lead = matches!(part.first(), Some(Node::Text { text, style })
                        if index > 0 && *style != Style::Words && text.starts_with(is_relation));
                    let mut output = Block::space(if lead { 0.26 * em } else { 0.0 });
                    output.append(nodes(letters, &part, cell, before));
                    output
                });
                cells.collect()
            });
            let is_aligned = lines.iter().any(|line| cells(line).len() > 1);
            let side = |column: usize| match column % 2 {
                _ if !is_aligned => Side::Left,
                0 => Side::Right,
                _ => Side::Left,
            };
            table(rows.collect(), side, 0.0, scale)
        }
        Node::Function {
            name,
            low,
            high,
            body,
        } => {
            // Под именем предела стоит условие, у синуса сбоку — степень.
            let has_limits = is_limit_name(name);
            let name = letters.word(name, false, false, em);
            let mut small = |part: &Option<Row>| {
                let part = part.as_ref()?;
                Some(row(letters, part, scale.script()))
            };
            let (low, high) = (small(low), small(high));
            let mut output = match has_limits {
                true => stacked(name, low, high, em),
                false => scripts(name, low, high, em, 0.0),
            };
            if !body.is_empty() {
                // Скобка аргумента стоит вплотную к имени.
                let is_fenced = matches!(body.nodes(), [Node::Fence { .. }, ..]);
                output.append(Block::space(if is_fenced { 0.04 } else { 0.17 } * em));
                output.append(row(letters, body, scale));
            }
            output
        }
        Node::Accent { mark, body } => {
            let body = row(letters, body, scale);
            let (width, up) = (body.width, body.up);
            let mark = match sign::accent(*mark, width, em, scale.thin()) {
                Some(mark) => mark,
                None => {
                    let text = format!("\u{A0}{mark}");
                    let mut centered = Block::default();
                    let glyph = letters.word(&text, false, false, em);
                    centered.put(vec2(-glyph.width / 2.0, 0.0), glyph);
                    centered
                }
            };
            let mut output = body;
            output.put(vec2(width / 2.0, -up - 0.08 * em), mark);
            output.width = width;
            output
        }
        Node::Bar { is_over, body } => {
            let mut output = row(letters, body, scale);
            let (gap, thin) = (0.1 * em, scale.thin());
            let y = match is_over {
                true => -output.up - gap,
                false => output.down + gap,
            };
            output.line(vec![pos2(0.0, y), pos2(output.width, y)], thin);
            match is_over {
                true => output.up += gap + thin,
                false => output.down += gap + thin,
            }
            output
        }
    }
}

fn is_relation(symbol: char) -> bool {
    matches!(
        symbol,
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '→' | '⇒'
    )
}

fn fraction(top: Block, bottom: Block, scale: Scale) -> Block {
    let (em, thin) = (scale.em(), scale.thin());
    let gap = match scale.level {
        Level::Display => 0.22,
        _ => 0.12,
    } * em
        + thin / 2.0;
    let side = 0.08 * em;
    let width = top.width.max(bottom.width) + 2.0 * side;
    // Короткие буквы вроде «a» не подтягивают черту к себе.
    let body = 0.45 * scale.part().em();
    let mut output = Block::space(width + 2.0 * side);
    let axis = scale.axis();
    let middle = output.width / 2.0;
    output.line(vec![pos2(side, -axis), pos2(side + width, -axis)], thin);
    let rise = axis + gap + top.down;
    output.put(vec2(middle - top.width / 2.0, -rise), top);
    let drop = gap + bottom.up.max(body) - axis;
    output.put(vec2(middle - bottom.width / 2.0, drop), bottom);
    output
}

/// Индексы справа от основания. `tuck` сдвигает нижний влево.
fn scripts(base: Block, sub: Option<Block>, sup: Option<Block>, em: f32, tuck: f32) -> Block {
    let mut output = base;
    let (up, down) = (output.up, output.down);
    let at = output.width + 0.05 * em;
    let mut rise = (up - 0.28 * em).max(0.4 * em);
    let mut drop = (down + 0.1 * em).max(0.18 * em);
    if let (Some(sub), Some(sup)) = (&sub, &sup) {
        // Верхний и нижний индексы не касаются друг друга.
        let gap = rise - sup.down + drop - sub.up;
        let lack = (0.14 * em - gap).max(0.0) / 2.0;
        rise += lack;
        drop += lack;
    }
    if let Some(sup) = sup {
        output.put(vec2(at, -rise), sup);
    }
    if let Some(sub) = sub {
        output.put(vec2(at - tuck, drop), sub);
    }
    output
}

/// Пределы над и под основанием.
fn stacked(base: Block, low: Option<Block>, high: Option<Block>, em: f32) -> Block {
    let width = |part: &Option<Block>| part.as_ref().map_or(0.0, |part| part.width);
    let widest = base.width.max(width(&low)).max(width(&high));
    let (up, down) = (base.up, base.down);
    let gap = 0.12 * em;
    let mut output = Block::default();
    let place = |part: &Block| (widest - part.width) / 2.0;
    output.put(vec2(place(&base), 0.0), base);
    if let Some(high) = high {
        output.put(vec2(place(&high), -(up + gap + high.down)), high);
    }
    if let Some(low) = low {
        output.put(vec2(place(&low), down + gap + low.up), low);
    }
    output.width = widest;
    output
}

fn fence(
    letters: &mut Letters<'_>,
    (open, separator, close): (Option<char>, char, Option<char>),
    parts: Vec<Block>,
    scale: Scale,
) -> Block {
    let (em, axis) = (scale.em(), scale.axis());
    let reach = |part: &Block| (part.up - axis).max(part.down + axis);
    let half = parts.iter().map(reach).fold(0.5 * em, f32::max) + 0.06 * em;
    let mut sign = |symbol: char| {
        let grown = (half > 0.72 * em)
            .then(|| sign::bracket(symbol, axis + half, half - axis, em, scale.thin()));
        grown
            .flatten()
            .unwrap_or_else(|| letters.word(symbol.encode_utf8(&mut [0; 4]), false, false, em))
    };
    let mut output = Block::default();
    if let Some(open) = open {
        output.append(sign(open));
    }
    for (index, part) in parts.into_iter().enumerate() {
        if index > 0 {
            output.append(sign(separator));
        }
        output.append(part);
    }
    if let Some(close) = close {
        output.append(sign(close));
    }
    output
}

enum Side {
    Left,
    Center,
    Right,
}

/// Ячейки рядами, середина — на оси.
fn table(rows: Vec<Vec<Block>>, side: impl Fn(usize) -> Side, gap: f32, scale: Scale) -> Block {
    let em = scale.em();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widest = |column: usize| {
        let cells = rows.iter().filter_map(|cells| cells.get(column));
        cells.map(|cell| cell.width).fold(0.0, f32::max)
    };
    let widths: Vec<f32> = (0..columns).map(widest).collect();
    // Ряд не ниже обычной строки, чтобы соседние ряды стояли ровно.
    let reach = |cells: &[Block]| {
        let up = cells.iter().map(|cell| cell.up).fold(0.66 * em, f32::max);
        let down = cells.iter().map(|cell| cell.down).fold(0.2 * em, f32::max);
        (up, down)
    };
    let between = 0.25 * em;
    let heights: Vec<(f32, f32)> = rows.iter().map(|cells| reach(cells)).collect();
    let total: f32 = heights.iter().map(|(up, down)| up + down).sum();
    let total = total + between * rows.len().saturating_sub(1) as f32;
    let mut y = -scale.axis() - total / 2.0;
    let mut output = Block::default();
    for (cells, (up, down)) in rows.into_iter().zip(heights) {
        let mut x = 0.0;
        for (column, (cell, width)) in cells.into_iter().zip(&widths).enumerate() {
            let free = width - cell.width;
            let inset = match side(column) {
                Side::Left => 0.0,
                Side::Center => free / 2.0,
                Side::Right => free,
            };
            output.put(vec2(x + inset, y + up), cell);
            x += width + gap;
        }
        y += up + down + between;
    }
    output.width = widths.iter().sum::<f32>() + gap * columns.saturating_sub(1) as f32;
    output
}

/// Делит строку системы по знакам выравнивания.
fn cells(line: &Row) -> Vec<Vec<Node>> {
    let mut output = vec![Vec::new()];
    for node in line.nodes() {
        let Node::Text { text, style } = node else {
            if let Some(last) = output.last_mut() {
                last.push(node.clone());
            }
            continue;
        };
        for (index, piece) in text.split('&').enumerate() {
            if index > 0 {
                output.push(Vec::new());
            }
            if let Some(last) = output.last_mut()
                && !piece.is_empty()
            {
                last.push(Node::Text {
                    text: piece.to_owned(),
                    style: *style,
                });
            }
        }
    }
    output
}
