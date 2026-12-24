//! Строки исходника Markdown и LaTeX. Адрес — `12`, `12:20`, заголовок `h2` или
//! задача Markdown `t1`.

use std::ops::Range;

use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_markdown::BlockKind;
use ro_source::{Source, Syntax};
use serde_json::Map;

mod table;
pub(crate) use table::accepts as is_table_edit;

use super::{choose, latex, message, occurrences, on_off, parse_span, unsuitable};
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, Item, Overview};

/// Номер заголовка или задачи, считая с единицы.
fn numbered(at: &str, mark: char) -> Option<usize> {
    at.strip_prefix(mark)?.parse::<usize>().ok()?.checked_sub(1)
}

/// Строки, которые называет адрес.
fn lines(source: &Source, at: &str) -> Result<(usize, usize), CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let is_latex = source.syntax() == Syntax::Latex;
    let block = match (numbered(at, 'h'), numbered(at, 't')) {
        (Some(index), _) if is_latex => latex::section(source, index),
        _ if source.syntax() != Syntax::Markdown => None,
        (Some(index), _) => ro_markdown::headings(source)
            .get(index)
            .map(|block| block.range.clone()),
        (_, Some(index)) => ro_markdown::tasks(source)
            .get(index)
            .map(|block| block.range.clone()),
        _ => None,
    };
    if let Some(range) = block {
        let text = source.text()[range.clone()].trim_end();
        let first = source.line_of(range.start);
        return Ok((first, source.line_of(range.start + text.len())));
    }
    let (first, last) = parse_span(at).ok_or_else(unknown)?;
    let exists = first > 0 && source.line_range(last).is_some();
    exists.then_some((first, last)).ok_or_else(unknown)
}

/// Диапазон строк без последнего перевода строки.
fn bytes(source: &Source, (first, last): (usize, usize)) -> Option<Range<usize>> {
    Some(source.line_range(first)?.start..source.line_range(last)?.end)
}

fn describe(number: usize, text: &str) -> Item {
    Item::new(number.to_string(), "line", text.trim_end_matches('\r'))
}

impl Surface for Source {
    fn visit(&self, _: Language, sink: &mut dyn FnMut(Item) -> bool) {
        let mut lines = self.text().split('\n').enumerate();
        let _ = lines.all(|(index, line)| sink(describe(index + 1, line)));
    }

    fn select(
        &self,
        at: &str,
        _: Language,
        sink: &mut dyn FnMut(Item) -> bool,
    ) -> Result<(), CommandError> {
        let (first, last) = lines(self, at)?;
        let text = self.text().split('\n').enumerate();
        let mut wanted = text.skip(first - 1).take(last - first + 1);
        let _ = wanted.all(|(index, line)| sink(describe(index + 1, line)));
        Ok(())
    }

    fn selected(&self, selection: &ro_source::Selection) -> Vec<String> {
        let range = selection.range();
        let (first, mut last) = (self.line_of(range.start), self.line_of(range.end));
        // Выделение строки вместе с переводом следующую строку не задевает.
        if last > first
            && self
                .line_range(last)
                .is_some_and(|line| line.start == range.end)
        {
            last -= 1;
        }
        vec![match first == last {
            true => first.to_string(),
            false => format!("{first}:{last}"),
        }]
    }

    fn place(&self, at: &str) -> Option<ro_source::Selection> {
        let range = bytes(self, lines(self, at).ok()?)?;
        Some(ro_source::Selection {
            anchor: range.start,
            head: range.end,
        })
    }

    fn covers(&self, scope: &str, edit: &Edit) -> bool {
        let (Edit::SetText { at, .. }
        | Edit::InsertAfter { at, .. }
        | Edit::Delete { at }
        | Edit::SetTask { at, .. }
        | Edit::ReplaceText { at: Some(at), .. }) = edit
        else {
            return false;
        };
        match (lines(self, scope), lines(self, at)) {
            (Ok(scope), Ok(at)) => scope.0 <= at.0 && at.1 <= scope.1,
            _ => false,
        }
    }

    fn overview(&self, _: Language) -> Overview {
        if self.syntax() == Syntax::Latex {
            return latex::overview(self);
        }
        if let Syntax::Code(code) = self.syntax() {
            let mut counts = Map::new();
            counts.insert("lines".into(), self.text_counts().0.into());
            return Overview {
                counts,
                outline: vec![Item::new("source", "language", code.name())],
            };
        }
        let (headings, tasks) = (ro_markdown::headings(self), ro_markdown::tasks(self));
        let mut counts = Map::new();
        counts.insert("lines".into(), self.text().split('\n').count().into());
        counts.insert("headings".into(), headings.len().into());
        counts.insert("tasks".into(), tasks.len().into());
        let line = |block: &ro_markdown::Block| self.line_of(block.range.start);
        let mut outline: Vec<Item> = headings
            .iter()
            .enumerate()
            .map(|(index, block)| {
                let level = match block.kind {
                    BlockKind::Heading(level) => level,
                    _ => 0,
                };
                Item::new(format!("h{}", index + 1), "heading", block.text())
                    .with("level", level)
                    .with("line", line(block))
            })
            .collect();
        outline.extend(tasks.iter().enumerate().map(|(index, block)| {
            let done = matches!(block.kind, BlockKind::Item(Some((true, _))));
            let text: String = block
                .children
                .first()
                .map(|child| child.text())
                .unwrap_or_default();
            let text = if block.inlines.is_empty() {
                text
            } else {
                block.text()
            };
            Item::new(format!("t{}", index + 1), "task", text)
                .with("done", done)
                .with("line", line(block))
        }));
        Overview { counts, outline }
    }

    fn edit(
        scratch: &mut Scratch<Self>,
        edit: &Edit,
        language: Language,
    ) -> Result<Vec<Change>, CommandError> {
        let source = scratch.model();
        match edit {
            Edit::ReplaceText {
                at,
                find,
                with,
                occurrence,
            } => {
                let text = source.text();
                let area = match at {
                    Some(at) => bytes(source, lines(source, at)?)
                        .ok_or_else(|| CommandError::unknown_address(at))?,
                    None => 0..text.len(),
                };
                let found = occurrences(&text[area.clone()], find);
                let line =
                    |range: &Range<usize>| source.line_of(area.start + range.start).to_string();
                let found = choose(&found, *occurrence, line)?;
                let range = area.start + found.start..area.start + found.end;
                replace(scratch, range, with)
            }
            Edit::SetText { at, text } => match numbered(at, 'h') {
                Some(_) if matches!(source.syntax(), Syntax::Code(_)) => {
                    Err(CommandError::unknown_address(at))
                }
                Some(index) if source.syntax() == Syntax::Latex => {
                    let before = latex::title(source, index);
                    let edit = ro_latex::set_title(source, index, text);
                    scratch.commit(edit.map_err(|e| message(&e))?)?;
                    Ok(vec![Change {
                        at: at.clone(),
                        before,
                        after: latex::title(scratch.model(), index),
                        ..Change::default()
                    }])
                }
                Some(index) => {
                    let before = ro_markdown::headings(source)
                        .get(index)
                        .map(|block| block.text());
                    let edit =
                        ro_markdown::set_heading(source, index, text).map_err(|e| message(&e))?;
                    scratch.commit(edit)?;
                    let after = ro_markdown::headings(scratch.model())
                        .get(index)
                        .map(|block| block.text());
                    Ok(vec![Change {
                        at: at.clone(),
                        before: before.unwrap_or_default(),
                        after: after.unwrap_or_default(),
                        ..Change::default()
                    }])
                }
                None => {
                    let range = bytes(source, lines(source, at)?);
                    let range = range.ok_or_else(|| CommandError::unknown_address(at))?;
                    replace(scratch, range, text)
                }
            },
            Edit::InsertAfter {
                at,
                text,
                style: None,
            } => {
                if at == "0" {
                    return replace(scratch, 0..0, &format!("{text}\n"));
                }
                let range = bytes(source, lines(source, at)?);
                let end = range.ok_or_else(|| CommandError::unknown_address(at))?.end;
                replace(scratch, end..end, &format!("\n{text}"))
            }
            Edit::Delete { at } => {
                let (first, last) = lines(source, at)?;
                let range = bytes(source, (first, last));
                let mut range = range.ok_or_else(|| CommandError::unknown_address(at))?;
                // Вместе со строкой уходит её перевод строки.
                match source.line_range(last + 1) {
                    Some(next) => range.end = next.start,
                    None => {
                        range.start = match first {
                            1 => 0,
                            _ => source.line_range(first - 1).map_or(0, |line| line.end),
                        }
                    }
                }
                replace(scratch, range, "")
            }
            edit if self::table::accepts(edit) && source.syntax() == Syntax::Markdown => {
                table::apply(scratch, edit)
            }
            Edit::SetTask { at, done } if source.syntax() == Syntax::Markdown => {
                let index = numbered(at, 't').ok_or_else(|| CommandError::unknown_address(at))?;
                let state = |source: &Source| {
                    let tasks = ro_markdown::tasks(source);
                    tasks
                        .get(index)
                        .is_some_and(|task| matches!(task.kind, BlockKind::Item(Some((true, _)))))
                };
                let before = state(source);
                let edit = ro_markdown::set_task(source, index, *done).map_err(|e| message(&e))?;
                scratch.commit(edit)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before: on_off(before, language),
                    after: on_off(state(scratch.model()), language),
                    ..Change::default()
                }])
            }
            other => {
                let kind = match source.syntax() {
                    Syntax::Markdown | Syntax::Code(_) => DocumentKind::Markdown,
                    Syntax::Latex => DocumentKind::Latex,
                };
                Err(unsuitable(other, kind.name()))
            }
        }
    }
}

fn replace(
    scratch: &mut Scratch<Source>,
    range: Range<usize>,
    with: &str,
) -> Result<Vec<Change>, CommandError> {
    let source = scratch.model();
    let at = source.line_of(range.start).to_string();
    let before = source.text()[range.clone()].to_owned();
    let length = source.text().len();
    let edit = source.replace(range.clone(), with);
    scratch.commit(edit)?;
    let text = scratch.model().text();
    let end = range.end + text.len() - length;
    Ok(vec![Change {
        at,
        before,
        after: text[range.start..end].to_owned(),
        ..Change::default()
    }])
}
