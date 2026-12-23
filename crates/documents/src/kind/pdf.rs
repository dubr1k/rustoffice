//! Положение заголовка PDF и его отличие от примера кода в Markdown.

use std::ops::Range;

use ro_markdown::{Block, BlockKind};

/// При повреждённой версии в начале файла сохраняем ошибку чтения PDF.
/// За посторонним текстом ищем строку заголовка с номером версии,
/// чтобы цитата «%PDF-1.7» в абзаце Markdown не меняла вид документа.
pub(super) fn has_header(bytes: &[u8]) -> bool {
    const MARK: &[u8] = b"%PDF-";
    const PROBE: usize = 1024;
    let original = &bytes[..bytes.len().min(PROBE)];
    // Одинаковое начало отсчёта у Markdown и поиска сигнатуры.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let head = original.strip_prefix(b"\xef\xbb\xbf").unwrap_or(original);
    if head.trim_ascii_start().starts_with(MARK) {
        return true;
    }
    let mut examples = None;
    head.windows(MARK.len()).enumerate().any(|(index, part)| {
        if part != MARK {
            return false;
        }
        let [b'0'..=b'9', b'.', b'0'..=b'9', rest @ ..] = &bytes[index + MARK.len()..] else {
            return false;
        };
        matches!(
            rest.iter()
                .take(PROBE)
                .find(|ch| !matches!(ch, b' ' | b'\t')),
            Some(b'\r' | b'\n')
        ) && !examples
            .get_or_insert_with(|| fenced_examples(head, head.len() == bytes.len()))
            .iter()
            .any(|range| range.contains(&index))
    })
}

/// В неоднозначном случае используем существующий разбор Markdown.
/// Читаем только окно поиска сигнатуры. Оборванному блоку не доверяем.
fn fenced_examples(head: &[u8], complete: bool) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    if !head.windows(3).any(|s| matches!(s, b"~~~" | b"```")) {
        return ranges;
    }
    // Если файл длиннее окна, последняя видимая строка может
    // оборваться на первых трёх символах ложного ограждения.
    let lines = if complete {
        head
    } else if let Some(end) = head.iter().rposition(|ch| matches!(ch, b'\r' | b'\n')) {
        &head[..=end]
    } else {
        return ranges;
    };
    let Ok(text) = std::str::from_utf8(lines) else {
        return ranges;
    };
    find_closed(text, &ro_markdown::preview(text), &mut ranges);
    ranges
}

fn find_closed(text: &str, blocks: &[Block], ranges: &mut Vec<Range<usize>>) {
    for block in blocks {
        if let BlockKind::Code(_) = block.kind
            && let Some(last) = block.inlines.last()
            && let Some(end) = text.get(last.range.end..block.range.end)
        {
            // Незакрытый блок тоже имеет вид Code, но его диапазон
            // заканчивается вместе с содержимым, без строки ограждения.
            // Внутри цитаты перед ограждением есть ещё знак >.
            let end = end.trim_end();
            if end.ends_with("```") || end.ends_with("~~~") {
                ranges.push(block.range.clone());
            }
        }
        find_closed(text, &block.children, ranges);
    }
}
