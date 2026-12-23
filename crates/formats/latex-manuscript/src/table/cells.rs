//! Ячейки: объединение, свой край и заливка.

use ro_manuscript::{Align, Block, Cell, VerticalAlign};

use super::columns::Column;
use super::{empty, line};
use crate::engine::Engine;
use crate::token::{Kind, Token, trim};

/// Собранная ячейка и её место.
pub(super) struct Ready {
    pub at: usize,
    pub columns: usize,
    pub rows: usize,
    fill: Option<[u8; 3]>,
    vertical: Option<VerticalAlign>,
    /// Линии слева и справа, если их задал `\multicolumn`.
    sides: Option<[bool; 2]>,
    pub blocks: Vec<Block>,
}

impl Ready {
    pub fn empty(at: usize) -> Self {
        Self {
            at,
            columns: 1,
            rows: 1,
            fill: None,
            vertical: None,
            sides: None,
            blocks: empty(),
        }
    }

    pub fn into_cell(self, columns: &[Column], fill: Option<[u8; 3]>) -> Cell {
        let first = columns.get(self.at);
        let last = columns.get(self.at + self.columns - 1);
        let [left, right] = self.sides.unwrap_or([
            first.is_some_and(|own| own.has_left),
            last.is_some_and(|own| own.has_right),
        ]);
        // Линия между столбцами рисуется справа, а слева — только у первого.
        let before = self.at.checked_sub(1).and_then(|at| columns.get(at));
        let left = left || self.sides.is_none() && before.is_some_and(|own| own.has_right);
        let edge = |is_there: bool| is_there.then(|| line(4));
        let vertical = self.vertical.or(first.map(|own| own.vertical));
        Cell {
            columns: self.columns,
            edges: [None, edge(right), None, edge(left)],
            fill: self.fill.or(fill),
            align: vertical.unwrap_or_default(),
            blocks: self.blocks,
            ..Cell::default()
        }
    }
}

impl Engine<'_> {
    pub(super) fn cell(&mut self, tokens: &[Token], columns: &[Column], at: usize) -> Ready {
        let mut ready = Ready::empty(at);
        let mut column = columns.get(at).cloned().unwrap_or_default();
        let mut tokens = tokens.to_vec();
        tokens.push(Token::new(Kind::Stop, self.place));
        self.mouth.push(tokens);
        while let Some(token) = self.next() {
            match &token.kind {
                Kind::Space | Kind::Par => continue,
                Kind::Command(name) => match &**name {
                    "multicolumn" => {
                        let count = self.required();
                        let most = columns.len().saturating_sub(at).max(1);
                        let count = usize::try_from(self.number(&count)).unwrap_or(1);
                        ready.columns = count.clamp(1, most);
                        let spec = self.required();
                        column = self
                            .read_columns(&spec)
                            .into_iter()
                            .next()
                            .unwrap_or(column);
                        ready.sides = Some([column.has_left, column.has_right]);
                        let text = self.required();
                        self.mouth.push(text);
                        continue;
                    }
                    "multirow" => {
                        self.optional();
                        let count = self.required();
                        let count = self.number(&count).unsigned_abs();
                        ready.rows = usize::try_from(count).unwrap_or(1).clamp(1, 1000);
                        ready.vertical = Some(VerticalAlign::Center);
                        self.optional();
                        self.required();
                        self.optional();
                        let text = self.required();
                        self.mouth.push(text);
                        continue;
                    }
                    "cellcolor" => {
                        ready.fill = self.color();
                        self.optional();
                        self.optional();
                        continue;
                    }
                    _ if self.expand(&token) => continue,
                    _ => {}
                },
                _ => {}
            }
            self.mouth.back(token);
            break;
        }
        let text = self.until(|_| false);
        self.next();
        let text = trim(&text);
        if text.is_empty() {
            return ready;
        }
        self.open("");
        self.scope.align = match (column.side, column.width) {
            // Текст в столбце с шириной выравнивается по обоим краям.
            (Align::Start, Some(_)) => None,
            (side, _) if column.is_stretched && side == Align::Start => None,
            (side, _) => Some(side),
        };
        if let Some(width) = column.width {
            self.scope.width = width;
        }
        let mut all = column.before;
        all.extend_from_slice(text);
        all.extend(column.after);
        ready.blocks = self.blocks(all);
        self.close();
        if ready.blocks.is_empty() {
            ready.blocks = empty();
        }
        ready
    }
}
