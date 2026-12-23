//! Чтение строки по частям: имена, подписи и связи.

use super::label::clean;
use crate::{End, NodeShape, Stroke};

pub struct Scan<'a> {
    pub rest: &'a str,
}

/// Связь в записи блок-схемы.
pub struct Arrow {
    pub label: String,
    pub stroke: Stroke,
    pub tail: End,
    pub head: End,
    pub length: usize,
}

/// Скобки узла. Длинные идут раньше коротких с тем же началом.
const SHAPES: [(&str, &str, NodeShape); 14] = [
    ("(((", ")))", NodeShape::DoubleCircle),
    ("((", "))", NodeShape::Circle),
    ("([", "])", NodeShape::Stadium),
    ("[[", "]]", NodeShape::Subroutine),
    ("[(", ")]", NodeShape::Cylinder),
    ("{{", "}}", NodeShape::Hexagon),
    ("[/", "/]", NodeShape::Parallelogram),
    ("[/", "\\]", NodeShape::Trapezoid),
    ("[\\", "\\]", NodeShape::ParallelogramBack),
    ("[\\", "/]", NodeShape::TrapezoidBack),
    ("[", "]", NodeShape::Box),
    ("(", ")", NodeShape::Round),
    ("{", "}", NodeShape::Diamond),
    (">", "]", NodeShape::Flag),
];

impl<'a> Scan<'a> {
    pub fn new(rest: &'a str) -> Self {
        Self { rest: rest.trim() }
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// Пропускает `mark`, если с него начинается остаток.
    pub fn skip(&mut self, mark: &str) -> bool {
        let found = self.rest.strip_prefix(mark);
        if let Some(rest) = found {
            self.rest = rest;
        }
        found.is_some()
    }

    pub fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// Имя узла. Черта и точка входят в него, только если дальше идёт буква:
    /// иначе с них начинается связь.
    pub fn name(&mut self) -> Option<&'a str> {
        let is_plain = |symbol: char| symbol.is_alphanumeric() || symbol == '_';
        let mut end = 0;
        let mut symbols = self.rest.char_indices().peekable();
        while let Some((at, symbol)) = symbols.next() {
            let next = symbols.peek().is_some_and(|(_, next)| is_plain(*next));
            let is_inner = matches!(symbol, '-' | '.') && at > 0 && next;
            if !is_plain(symbol) && !is_inner {
                break;
            }
            end = at + symbol.len_utf8();
        }
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        (!name.is_empty()).then_some(name)
    }

    /// Подпись узла в скобках. Внешнее `None` — скобка не закрыта.
    #[expect(clippy::option_option, reason = "ошибка отличается от отсутствия")]
    pub fn shape(&mut self) -> Option<Option<(String, NodeShape)>> {
        let mut is_open = false;
        let mut best: Option<(usize, usize, NodeShape)> = None;
        for (open, close, shape) in &SHAPES {
            let Some(inner) = self.rest.strip_prefix(open) else {
                continue;
            };
            // Более короткая скобка — только если длинная не подошла.
            if best.is_some_and(|(start, ..)| start > open.len()) {
                break;
            }
            is_open = true;
            let quoted = inner.trim_start();
            let from = match quoted.strip_prefix('"') {
                Some(text) => inner.len() - text.len() + text.find('"')? + 1,
                None => 0,
            };
            let Some(end) = inner[from..].find(close) else {
                continue;
            };
            let end = open.len() + from + end;
            if best.is_none_or(|(_, known, _)| end < known) {
                best = Some((open.len(), end, *shape));
            }
        }
        let Some((start, end, shape)) = best else {
            return (!is_open).then_some(None);
        };
        let label = clean(&self.rest[start..end]);
        let close = match shape {
            NodeShape::DoubleCircle => 3,
            NodeShape::Box | NodeShape::Round | NodeShape::Diamond | NodeShape::Flag => 1,
            _ => 2,
        };
        self.rest = &self.rest[end + close..];
        Some(Some((label, shape)))
    }

    /// Связь между узлами вместе с её подписью.
    pub fn arrow(&mut self) -> Option<Arrow> {
        self.space();
        if self.rest.starts_with("~~~") {
            let length = self.run('~') - 2;
            return Some(Arrow {
                label: String::new(),
                stroke: Stroke::Hidden,
                tail: End::None,
                head: End::None,
                length,
            });
        }
        let mut symbols = self.rest.chars();
        let first = symbols.next()?;
        let is_line = |symbol: Option<char>| matches!(symbol, Some('-' | '='));
        let tail = match first {
            '<' => End::Arrow,
            'o' if is_line(symbols.next()) => End::Circle,
            'x' if is_line(self.rest.chars().nth(1)) => End::Cross,
            _ => End::None,
        };
        if tail != End::None {
            self.rest = &self.rest[1..];
        }
        let (stroke, mut size, mut head) = self.line()?;
        let is_open = head == End::None && size == 2;
        let mut label = String::new();
        if is_open {
            // `-- подпись -->`: линия продолжается после текста.
            let mark = match stroke {
                Stroke::Dotted => ".-",
                Stroke::Thick => "==",
                _ => "--",
            };
            let from = match self.rest.trim_start().strip_prefix('"') {
                Some(text) => self.rest.len() - text.len() + text.find('"')? + 1,
                None => 0,
            };
            let end = from + self.rest[from..].find(mark)?;
            label = clean(&self.rest[..end]);
            self.rest = &self.rest[end..];
            if stroke == Stroke::Dotted {
                let dots = self.run('.');
                self.run('-');
                head = self.head();
                size = dots + 1 + usize::from(head == End::None);
            } else {
                size = self.run(if stroke == Stroke::Thick { '=' } else { '-' });
                head = self.head();
            }
        }
        self.space();
        if self.skip("|") {
            let end = self.rest.find('|')?;
            label = clean(&self.rest[..end]);
            self.rest = &self.rest[end + 1..];
        }
        // У связи без стрелки линия на один знак длиннее.
        let extra = if head == End::None { 2 } else { 1 };
        Some(Arrow {
            label,
            stroke,
            tail,
            head,
            length: size.saturating_sub(extra).clamp(1, 12),
        })
    }

    /// Начало связи: вид линии, её длина в знаках и конец. Длина 2 без конца —
    /// дальше идёт подпись.
    fn line(&mut self) -> Option<(Stroke, usize, End)> {
        if self.skip("-.") {
            let dots = 1 + self.run('.');
            if !self.rest.starts_with('-') {
                return Some((Stroke::Dotted, 2, End::None));
            }
            self.run('-');
            let head = self.head();
            return Some((
                Stroke::Dotted,
                dots + usize::from(head == End::None) + 1,
                head,
            ));
        }
        let (mark, stroke) = match self.rest.chars().next()? {
            '-' => ('-', Stroke::Solid),
            '=' => ('=', Stroke::Thick),
            _ => return None,
        };
        let size = self.run(mark);
        (size >= 2).then(|| (stroke, size, self.head()))
    }

    fn run(&mut self, mark: char) -> usize {
        let rest = self.rest.trim_start_matches(mark);
        let size = self.rest.len() - rest.len();
        self.rest = rest;
        size
    }

    /// Конец связи. Буква считается концом, если за ней пробел или подпись.
    fn head(&mut self) -> End {
        let mut symbols = self.rest.chars();
        let (first, next) = (symbols.next(), symbols.next());
        let is_apart = next.is_none_or(|next| next.is_whitespace() || next == '|');
        let head = match first {
            Some('>') => End::Arrow,
            Some('o') if is_apart => End::Circle,
            Some('x') if is_apart => End::Cross,
            _ => return End::None,
        };
        self.rest = &self.rest[1..];
        head
    }
}
