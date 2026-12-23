use std::ops::Range;

use ro_i18n::Phrase;
use ro_source::{EditError, Operation, Source};

use crate::{Block, BlockKind, MarkdownTransaction, preview};

/// Заголовки вместе с вложенными в цитаты и списки.
pub fn headings(source: &Source) -> Vec<Block> {
    let mut output = Vec::new();
    collect(&preview(source.text()), &mut output, &|block| {
        matches!(block.kind, BlockKind::Heading(_))
    });
    output
}

/// Пункты-задачи в порядке документа.
pub fn tasks(source: &Source) -> Vec<Block> {
    let mut output = Vec::new();
    collect(&preview(source.text()), &mut output, &|block| {
        matches!(block.kind, BlockKind::Item(Some(_)))
    });
    output
}

/// Меняет текст заголовка. Решётки, отступы и закрывающая часть остаются.
pub fn set_heading(
    source: &Source,
    index: usize,
    text: &str,
) -> Result<MarkdownTransaction, EditError> {
    if text.contains(['\n', '\r']) {
        return Err(EditError::InvalidText(Phrase::new(
            "заголовок занимает одну строку",
            "a heading takes a single line",
        )));
    }
    let headings = headings(source);
    let heading = headings
        .get(index)
        .ok_or(EditError::NotFound(Phrase::new("заголовок", "heading")))?;
    let content = match (heading.inlines.first(), heading.inlines.last()) {
        (Some(first), Some(last)) => widen(source, first.range.start..last.range.end, heading),
        _ => {
            let line = source.text()[heading.range.clone()].trim_end().len();
            let end = heading.range.start + line;
            return Ok(source.replace(end..end, &format!(" {text}")));
        }
    };
    Ok(source.replace(content, text))
}

/// Расширяет диапазон текста до внешней разметки: `**жирный**`, `[ссылка](…)`.
fn widen(source: &Source, inner: Range<usize>, heading: &Block) -> Range<usize> {
    let text = source.text();
    let block = &text[heading.range.clone()];
    let first_line = block.lines().next().unwrap_or_default();
    let is_atx = first_line.trim_start().starts_with('#');
    let line_end = heading.range.start + first_line.len();
    if !is_atx {
        // Заголовок с подчёркиванием: правим все строки текста над чертой.
        let underline = block.trim_end().rfind('\n').unwrap_or(block.len());
        let above = block[..underline].trim_end();
        return heading.range.start..heading.range.start + above.len();
    }
    let marks = first_line.len() - first_line.trim_start().trim_start_matches('#').len();
    let start = heading.range.start + marks;
    let start = start + text[start..line_end].len() - text[start..line_end].trim_start().len();
    let tail = text[start..line_end].trim_end();
    let without_marks = tail.trim_end_matches('#');
    let end = if without_marks.len() < tail.len() && without_marks.ends_with([' ', '\t']) {
        start + without_marks.trim_end().len()
    } else {
        start + tail.len()
    };
    start.min(inner.start)..end.max(inner.end)
}

pub fn set_task(
    source: &Source,
    index: usize,
    done: bool,
) -> Result<MarkdownTransaction, EditError> {
    let tasks = tasks(source);
    let Some(BlockKind::Item(Some((_, marker)))) = tasks.get(index).map(|task| &task.kind) else {
        return Err(EditError::NotFound(Phrase::new("задача", "task")));
    };
    let with = if done { "[x]" } else { "[ ]" };
    Ok(MarkdownTransaction::single(
        Phrase::new("Отметка задачи", "Toggle task"),
        Operation {
            range: marker.clone(),
            with: with.into(),
        },
    ))
}

fn collect(blocks: &[Block], output: &mut Vec<Block>, accept: &dyn Fn(&Block) -> bool) {
    for block in blocks {
        if accept(block) {
            output.push(block.clone());
        }
        collect(&block.children, output, accept);
    }
}
