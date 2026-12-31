//! Клавиатура в исходнике.

use egui::{Ui, vec2};
use ro_markdown::{EditError, MarkdownSession, MarkdownTransaction, Selection};
use ro_view_kit::{Input, Kit, Motion, caret};

use crate::editor::{Editor, Metrics};
use crate::lists;

impl Editor {
    pub fn input(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut MarkdownSession,
        input: Input,
        metrics: Metrics,
        editable: bool,
    ) -> Result<(), EditError> {
        let selection = *session.selection();
        self.attend(session, true);
        if self.boundary(&input, session) {
            return Ok(());
        }
        if let Input::Move { motion, extend } = input {
            let head = self.moved(ui, kit, session, motion, extend, metrics);
            let anchor = if extend { selection.anchor } else { head };
            session.select(Selection { anchor, head });
            self.burst += 1;
            return Ok(());
        }
        if input == Input::Escape {
            self.preedit.clear();
            session.select(Selection::caret(selection.head));
            return Ok(());
        }
        if !editable {
            return Ok(());
        }
        self.goal = None;
        let source = session.model();
        let line = self.lines.range(self.lines.line_of(selection.head));
        let code = self.lines.is_code();
        let step = self.lines.style(kit.code).indent;
        match input {
            Input::Text(text) => {
                self.preedit.clear();
                if !selection.range().is_empty() {
                    self.burst += 1;
                }
                let close = match text.as_bytes() {
                    [ch @ (b')' | b']' | b'}')] if code => Some(*ch),
                    _ => None,
                };
                let edit = close
                    .and_then(|ch| self.lines.dedent(source, selection, step, Some(ch)))
                    .unwrap_or_else(|| source.insert_text(&selection, &text));
                if close.is_some() {
                    self.burst += 1;
                }
                commit(session, edit, Some(self.burst))?;
                // Слово с пробелом после него — один шаг отмены.
                if text.ends_with(char::is_whitespace) {
                    self.burst += 1;
                }
                Ok(())
            }
            Input::Commit(text) => {
                self.preedit.clear();
                self.burst += 1;
                let edit = source.insert_text(&selection, &text);
                commit(session, edit, None)
            }
            Input::Preedit(text) => {
                self.preedit = text;
                Ok(())
            }
            Input::Enter { shift } => {
                self.burst += 1;
                let edit = match (shift, self.lines.grammar) {
                    (true, _) => source.insert_text(&selection, "\n"),
                    (false, _) if code => {
                        let first = self.lines.line_of(selection.range().start);
                        crate::code::indent::enter(
                            source,
                            &selection,
                            self.lines.range(first),
                            step,
                            self.lines.code_state(first),
                        )
                    }
                    (false, Some(grammar)) => (grammar.enter)(source, &selection, line),
                    (false, None) => {
                        let row = self.lines.line_of(selection.head);
                        let literal = match self.lines.fence(row) {
                            crate::highlight::Fence::Inside(depth) => Some(depth),
                            _ => None,
                        };
                        lists::enter(source, &selection, line, literal)
                    }
                };
                commit(session, edit, None)
            }
            Input::Tab { back } => {
                self.burst += 1;
                if code {
                    let edit = self.lines.tab(source, selection, step, back);
                    return commit(session, edit, None);
                }
                let range = selection.range();
                let first = self.lines.line_of(range.start);
                let last = self.lines.line_of(range.end);
                let content = source.text()[line].trim_start();
                let grammar = self.lines.grammar;
                let is_item = grammar.is_none() && lists::marker(content).is_some();
                let edit = if first != last || is_item || back {
                    let lines: Vec<_> = (first..=last).map(|line| self.lines.range(line)).collect();
                    lists::indent(source, &selection, &lines, back)
                } else {
                    let step = grammar.map_or("    ", |grammar| grammar.step);
                    source.insert_text(&selection, step)
                };
                commit(session, edit, None)
            }
            Input::Backspace { word } => {
                if code
                    && !word
                    && let Some(edit) = self.lines.dedent(source, selection, step, None)
                {
                    self.burst += 1;
                    return commit(session, edit, None);
                }
                let edit = match word && selection.range().is_empty() && selection.head > line.start
                {
                    true => {
                        let head = ro_text::previous_word(source.text(), selection.head);
                        source.replace(head.max(line.start)..selection.head, "")
                    }
                    false => source.delete_backward(&selection),
                };
                commit(session, edit, Some(u64::MAX - self.burst))
            }
            Input::Delete { word } => {
                let range = match selection.range() {
                    range if !range.is_empty() => range,
                    range => range.start..self.next(source.text(), range.start, word),
                };
                let edit = source.replace(range.clone(), "");
                let edit = edit.select(Selection::caret(range.start));
                commit(session, edit, Some(u64::MAX - self.burst))
            }
            Input::Move { .. } | Input::Escape => Ok(()),
        }
    }

    /// Место после символа или слова. Конец строки с CRLF проходится целиком.
    fn next(&self, text: &str, offset: usize, word: bool) -> usize {
        let line = self.lines.range(self.lines.line_of(offset));
        if offset >= line.end {
            let rest = &text[offset..];
            let size = if rest.starts_with("\r\n") { 2 } else { 1 };
            return (offset + size).min(text.len());
        }
        match word {
            true => ro_text::next_word(text, offset).min(line.end),
            false => ro_text::next_symbol(text, offset),
        }
    }

    fn previous(&self, text: &str, offset: usize, word: bool) -> usize {
        let number = self.lines.line_of(offset);
        let line = self.lines.range(number);
        if offset <= line.start {
            return match number.checked_sub(1) {
                Some(previous) => self.lines.range(previous).end,
                None => 0,
            };
        }
        match word {
            true => ro_text::previous_word(text, offset).max(line.start),
            false => ro_text::previous_symbol(text, offset),
        }
    }

    fn moved(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &MarkdownSession,
        motion: Motion,
        extend: bool,
        metrics: Metrics,
    ) -> usize {
        let text = session.model().text();
        let selection = *session.selection();
        let (head, range) = (selection.head, selection.range());
        let collapses = !extend && !range.is_empty();
        let keeps_goal = matches!(
            motion,
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown
        );
        if !keeps_goal {
            self.goal = None;
        }
        match motion {
            Motion::Left if collapses => range.start,
            Motion::Right if collapses => range.end,
            Motion::Left => self.previous(text, head, false),
            Motion::Right => self.next(text, head, false),
            Motion::WordLeft => self.previous(text, head, true),
            Motion::WordRight => self.next(text, head, true),
            Motion::Start => 0,
            Motion::End => text.len(),
            Motion::LineStart | Motion::LineEnd => {
                let number = self.lines.line_of(head);
                let line = self.lines.range(number);
                let row = self.row(ui, text, number, metrics, kit);
                let content = &text[line.clone()];
                let symbol = row.symbol(content, head - line.start);
                let edge = caret::row_edge(&row.galley, symbol, motion == Motion::LineEnd);
                line.start + row.byte(content, edge)
            }
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown => {
                let Some(rect) = self.caret(ui, text, head, metrics, kit) else {
                    return head;
                };
                let x = *self.goal.get_or_insert(rect.left());
                let row = rect.height();
                let screen = (self.height - 2.0 * row).max(row);
                let y = match motion {
                    // Строки визуальной правки разной высоты: важна соседняя.
                    Motion::Up if self.visual.is_some() => rect.top() - 2.0,
                    Motion::Down if self.visual.is_some() => rect.bottom() + 2.0,
                    Motion::Up => rect.center().y - row,
                    Motion::Down => rect.center().y + row,
                    Motion::PageUp => rect.center().y - screen,
                    _ => rect.center().y + screen,
                };
                if y < 0.0 {
                    return 0;
                }
                if y > self.lines.stack.total() {
                    return self
                        .lines
                        .range(self.lines.visible_line(self.lines.len() - 1))
                        .end;
                }
                self.hit(ui, text, vec2(x, y), metrics, kit)
            }
        }
    }
}

fn commit(
    session: &mut MarkdownSession,
    edit: MarkdownTransaction,
    burst: Option<u64>,
) -> Result<(), EditError> {
    if edit.operations.is_empty() {
        return Ok(());
    }
    match burst {
        Some(key) => session.commit_merging(edit, ro_session::MergeKey(key)),
        None => session.commit(edit),
    }
}
