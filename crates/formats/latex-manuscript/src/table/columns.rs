//! Описание столбцов: `l|c|p{3cm}`, пакеты `array`, `tabularx` и `dcolumn`.

use ro_manuscript::{Align, VerticalAlign};

use crate::args::unwrapped;
use crate::engine::Engine;
use crate::measure::twips;
use crate::token::{Kind, Token};

/// Столбцов в таблице Word не бывает больше.
pub(super) const MAX_COLUMNS: usize = 63;
/// Свои виды столбцов раскрываются друг через друга не глубже.
const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub side: Align,
    pub vertical: VerticalAlign,
    /// Ширина, которую задал документ.
    pub width: Option<i32>,
    /// Занимает оставшееся место.
    pub is_stretched: bool,
    /// Команды перед содержимым каждой ячейки и после него.
    pub before: Vec<Token>,
    pub after: Vec<Token>,
    /// Вертикальные линии слева и справа.
    pub has_left: bool,
    pub has_right: bool,
}

impl Default for Column {
    fn default() -> Self {
        Self {
            side: Align::Start,
            vertical: VerticalAlign::Top,
            width: None,
            is_stretched: false,
            before: Vec::new(),
            after: Vec::new(),
            has_left: false,
            has_right: false,
        }
    }
}

/// Знаки описания, из которых забирают группы.
struct Spec<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl Spec<'_> {
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    /// Следующая группа без скобок или один знак.
    fn group(&mut self) -> Vec<Token> {
        while self
            .tokens
            .get(self.at)
            .is_some_and(|own| own.kind == Kind::Space)
        {
            self.at += 1;
        }
        let start = self.at;
        let mut depth = 0_i32;
        while let Some(token) = self.next() {
            match token.kind {
                Kind::Open => depth += 1,
                Kind::Close => depth -= 1,
                _ => {}
            }
            if depth <= 0 {
                break;
            }
        }
        let end = self.at.min(self.tokens.len());
        unwrapped(&self.tokens[start.min(end)..end]).to_vec()
    }
}

impl Engine<'_> {
    /// `\newcolumntype{R}[1]{>{\raggedleft}p{#1}}`.
    pub(crate) fn new_column(&mut self) {
        let name = self.name();
        let count = self.optional().map_or(0, |own| self.number(&own));
        let body = self.required();
        if let Some(name) = name.chars().next() {
            let count = usize::try_from(count).unwrap_or(0).min(9);
            self.columns.insert(name, (count, body));
        }
    }

    pub(crate) fn read_columns(&mut self, tokens: &[Token]) -> Vec<Column> {
        let mut output = Vec::new();
        self.collect_columns(tokens, &mut output, 0);
        output.truncate(MAX_COLUMNS);
        output
    }

    fn collect_columns(&mut self, tokens: &[Token], output: &mut Vec<Column>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let mut spec = Spec { tokens, at: 0 };
        let mut before = Vec::new();
        let mut has_left = false;
        while let Some(token) = spec.next() {
            if output.len() > MAX_COLUMNS {
                return;
            }
            let Kind::Char(symbol) = token.kind else {
                continue;
            };
            let mut column = Column::default();
            match symbol {
                '|' => {
                    match output.last_mut() {
                        Some(last) => last.has_right = true,
                        None => has_left = true,
                    }
                    continue;
                }
                '>' => {
                    before.extend(spec.group());
                    continue;
                }
                '<' => {
                    let after = spec.group();
                    if let Some(last) = output.last_mut() {
                        last.after.extend(after);
                    }
                    continue;
                }
                '@' | '!' => {
                    let text = spec.group();
                    let is_space = |token: &Token| {
                        let name = token.name().map(|own| &**own);
                        matches!(name, Some("hspace" | "extracolsep" | "vrule" | "hskip"))
                    };
                    let has_text = !text.is_empty() && !text.iter().any(is_space);
                    if let Some(last) = output.last_mut().filter(|_| has_text) {
                        last.after.extend(text);
                    }
                    continue;
                }
                '*' => {
                    let count = spec.group();
                    let count = self.number(&count).clamp(0, MAX_COLUMNS as i64);
                    let inner = spec.group();
                    for _ in 0..count {
                        self.collect_columns(&inner, output, depth + 1);
                    }
                    continue;
                }
                _ if self.columns.contains_key(&symbol) => {
                    let (count, body) = self.columns[&symbol].clone();
                    let arguments: Vec<Vec<Token>> = (0..count).map(|_| spec.group()).collect();
                    let body = crate::define::filled(&body, &arguments, self.place);
                    let first = output.len();
                    self.collect_columns(&body, output, depth + 1);
                    if let Some(own) = output.get_mut(first) {
                        let mut all = std::mem::take(&mut before);
                        all.append(&mut own.before);
                        own.before = all;
                        own.has_left |= std::mem::take(&mut has_left);
                    }
                    continue;
                }
                'l' | 'L' => column.side = Align::Start,
                'c' | 'C' => column.side = Align::Center,
                'r' | 'R' | 'S' | 's' => column.side = Align::End,
                'D' => {
                    for _ in 0..3 {
                        spec.group();
                    }
                    column.side = Align::End;
                }
                'p' | 'm' | 'b' | 'w' | 'W' => {
                    if matches!(symbol, 'w' | 'W') {
                        let side = spec.group();
                        column.side = match side.first().map(|own| &own.kind) {
                            Some(Kind::Char('c')) => Align::Center,
                            Some(Kind::Char('r')) => Align::End,
                            _ => Align::Start,
                        };
                    }
                    let width = spec.group();
                    column.width = Some(twips(self.amount(&width)).max(100));
                    column.vertical = match symbol {
                        'm' => VerticalAlign::Center,
                        'b' => VerticalAlign::Bottom,
                        _ => VerticalAlign::Top,
                    };
                }
                'X' | 'J' => column.is_stretched = true,
                _ => continue,
            }
            column.before = std::mem::take(&mut before);
            column.has_left = std::mem::take(&mut has_left);
            // Выравнивание столбца задают и командой перед ним.
            for token in &column.before {
                match token.name().map(|own| &**own) {
                    Some("centering") => column.side = Align::Center,
                    Some("raggedleft") => column.side = Align::End,
                    _ => {}
                }
            }
            output.push(column);
        }
    }
}
