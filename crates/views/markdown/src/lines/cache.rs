//! Разреженные контрольные точки перед строками. Разбираем ровно до
//! запрошенной строки. Когда входное состояние снова совпало, весь
//! неизменённый хвост можно переиспользовать.
use super::Lines;
use crate::{
    code,
    highlight::{self, Fence},
};
use std::collections::BTreeMap;

const LIMIT: usize = 4096;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct State {
    block: highlight::BlockState,
    code: code::State,
}

#[derive(Default)]
pub(super) struct Cache {
    points: BTreeMap<usize, State>,
    /// До этой строки точки верны, после — только кандидаты на повтор.
    valid: usize,
    /// После нескольких правок совпадение проверяем за последней из них.
    match_from: usize,
    next: Option<(usize, State)>,
    /// Вход последней раскрашенной строки нужен для проверки слов в том же кадре.
    current: Option<(usize, code::State)>,
}

impl Cache {
    pub fn splice(&mut self, first: usize, removed: usize, added: usize) {
        self.current = None;
        let after = first + removed;
        let shift = |line: usize| line.saturating_sub(after) + first + added;
        let tail = self.points.split_off(&after);
        drop(self.points.split_off(&(first + 1)));
        self.points
            .extend(tail.into_iter().map(|(i, state)| (shift(i), state)));
        self.valid = self.valid.min(first);
        self.match_from = shift(self.match_from);
        self.next = self.next.filter(|(i, _)| *i <= first);
    }

    fn before(&mut self, lines: &Lines, target: usize) -> State {
        let last = target.min(self.valid);
        let (mut row, mut state) = self
            .points
            .range(..=last)
            .next_back()
            .map(|(&i, &state)| (i, state))
            .unwrap_or_default();
        if let Some((i, hot)) = self.next
            && i > row
            && i <= last
        {
            row = i;
            state = hot;
        }
        let stride = lines.len().div_ceil(LIMIT / 2).max(64);
        while row < target {
            // До очередной точки сравнивать состояния не с чем. После
            // вставок старые точки могут оказаться между шагами сетки.
            let stop = target.min(row + stride - row % stride);
            let saved = self
                .points
                .range(row + 1..=stop)
                .next()
                .map(|(&i, &s)| (i, s));
            let end = saved.map_or(stop, |(i, _)| i);
            while row < end {
                let text = &lines.text[lines.range(row)];
                if let Some(lang) = lines.language {
                    code::scan(text, lang, &mut state.code, None);
                } else {
                    highlight::fence(text, row, &mut state.block);
                }
                row += 1;
            }
            if row > self.valid && row >= self.match_from && saved == Some((row, state)) {
                self.valid = self.points.last_key_value().map_or(row, |(&i, _)| i);
                self.match_from = 0;
                if let Some((&i, &saved)) = self.points.range(row..=target).next_back() {
                    row = i;
                    state = saved;
                }
            }
            self.valid = self.valid.max(row);
            if row.is_multiple_of(stride) || self.points.contains_key(&row) {
                if self.points.len() >= LIMIT {
                    self.points.retain(|i, _| i.is_multiple_of(stride));
                }
                self.points.insert(row, state);
            }
        }
        state
    }

    fn remember(&mut self, row: usize, state: State) {
        if row + 1 > self.valid
            && row + 1 >= self.match_from
            && self.points.get(&(row + 1)) == Some(&state)
        {
            self.valid = self.points.last_key_value().map_or(row + 1, |(&i, _)| i);
            self.match_from = 0;
        }
        self.valid = self.valid.max(row + 1);
        self.next = Some((row + 1, state));
        if self.points.contains_key(&(row + 1))
            || ((row + 1).is_multiple_of(64) && self.points.len() < LIMIT)
        {
            self.points.insert(row + 1, state);
        }
    }
}

impl Lines {
    pub fn fence(&self, row: usize) -> Fence {
        if self.grammar.is_some() {
            return Fence::Outside;
        }
        let mut cache = self.cache.borrow_mut();
        let mut state = cache.before(self, row);
        let result = highlight::fence(&self.text[self.range(row)], row, &mut state.block);
        cache.remember(row, state);
        result
    }

    pub fn code_state(&self, row: usize) -> code::State {
        if !self.is_code() {
            return code::State::Plain;
        }
        let mut cache = self.cache.borrow_mut();
        if let Some((index, state)) = cache.current
            && row == index
        {
            return state;
        }
        cache.before(self, row).code
    }

    pub fn colors(&self, row: usize) -> Vec<(std::ops::Range<usize>, Option<crate::grammar::Ink>)> {
        let range = self.range(row);
        let Some(lang) = self.language else {
            return crate::grammar::within(&self.inks, range);
        };
        // У TXT нет многострочных конструкций. Переход на последнюю
        // строку не должен проходить все предыдущие ради пустого состояния.
        if lang == ro_markdown::CodeLanguage::Plain {
            return crate::grammar::within(&[], 0..range.len());
        }
        let mut cache = self.cache.borrow_mut();
        let mut state = cache.before(self, row);
        cache.current = Some((row, state.code));
        let mut inks = Vec::new();
        code::scan(
            &self.text[range.clone()],
            lang,
            &mut state.code,
            Some(&mut inks),
        );
        cache.remember(row, state);
        crate::grammar::within(&inks, 0..range.len())
    }
}
