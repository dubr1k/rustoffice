//! Сноски заметки: что в них написано и в каком порядке их назвали.

use ro_markdown::{Block, BlockKind};

/// Сноска с меткой из исходника.
pub(crate) struct Footnote<'a> {
    pub label: &'a str,
    pub block: &'a Block,
    /// Сколько знаков в тексте ведут к ней.
    pub marks: usize,
}

/// Сноски в порядке документа. Если метка повторяется, верна первая.
pub(crate) fn collect(blocks: &[Block]) -> Vec<Footnote<'_>> {
    let mut output = Vec::new();
    gather(blocks, &mut output);
    output
}

fn gather<'a>(blocks: &'a [Block], output: &mut Vec<Footnote<'a>>) {
    for block in blocks {
        if let BlockKind::Footnote(label) = &block.kind
            && output.iter().all(|known| known.label != label)
        {
            output.push(Footnote {
                label,
                block,
                marks: 0,
            });
        }
        gather(&block.children, output);
    }
}

/// Метка из текста знака: `[метка]`.
pub(crate) fn label(mark: &str) -> &str {
    let inner = mark.strip_prefix('[');
    let inner = inner.and_then(|rest| rest.strip_suffix(']'));
    inner.unwrap_or(mark)
}
