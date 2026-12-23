//! Враждебная вложенность не должна останавливать программу.

use ro_markdown::{Block, Source, preview};

fn depth(blocks: &[Block]) -> usize {
    let inner = blocks.iter().map(|block| depth(&block.children));
    inner.max().map_or(0, |inner| inner + 1)
}

#[test]
fn deep_nesting_is_flattened_without_losing_text() {
    for text in [
        ">".repeat(200_000) + " слово",
        "- ".repeat(50_000) + "слово",
        "*".repeat(100_000) + "слово" + &"*".repeat(100_000),
        "[".repeat(100_000) + "слово",
    ] {
        let blocks = preview(&text);
        assert!(depth(&blocks) < 200);
        fn has(blocks: &[Block]) -> bool {
            blocks
                .iter()
                .any(|block| block.text().contains("слово") || has(&block.children))
        }
        assert!(has(&blocks), "{}", &text[..4]);
        assert!(ro_markdown::headings(&Source::new(text)).is_empty());
    }
}
