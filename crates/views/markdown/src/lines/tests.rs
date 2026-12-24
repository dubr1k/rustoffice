use super::*;
use crate::code;
use ro_markdown::CodeLanguage as Lang;

fn indexed(language: Option<Lang>) -> Lines {
    Lines {
        language,
        grammar: language.map(code::grammar),
        ..Lines::default()
    }
}

fn compare_full(lines: &Lines, text: &str) {
    let mut state = code::State::default();
    let mut block = None;
    let mut at = 0;
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        assert_eq!(lines.range(i), at..at + line.len());
        at += raw.len() + 1;
        if let Some(language) = lines.language {
            let mut inks = Vec::new();
            code::scan(line, language, &mut state, Some(&mut inks));
            assert_eq!(
                lines.colors(i),
                crate::grammar::within(&inks, 0..line.len())
            );
        } else {
            assert_eq!(lines.fence(i), crate::highlight::fence(line, i, &mut block));
        }
    }
    assert_eq!(lines.len(), text.split('\n').count());
}

#[test]
fn incremental_matches_rebuild_across_multiline_edits() {
    for (lang, start, end) in [
        (None, "````rust", "````"),
        (Some(Lang::Python), "s = \"\"\"", "\"\"\""),
        (Some(Lang::Rust), "/* /* x */", "*/"),
    ] {
        let mut lines = indexed(lang);
        for prefix in [start, "", start, "\n", start] {
            let text = format!("{prefix}\r\nreturn 1\r\n{end}\nfn пример() {{}}\n");
            lines.update(&text, 90, 18., false);
            let _ = lines.colors(lines.len() - 1);
            let _ = lines.fence(lines.len() - 1);
            compare_full(&lines, &text);
        }
    }
}

#[test]
#[ignore = "полная сверка больших исходников в release"]
fn large_files_match_full_scan_after_jump() {
    for mib in [1, 4, 20] {
        for (language, start, end) in [
            (Some(Lang::Rust), "/*", "*/"),
            (Some(Lang::Python), "\"\"\"", "\"\"\""),
            (None, "```rust", "```"),
        ] {
            let mut text = format!("{start}\n{}\n", "я".repeat(65536));
            let tail = format!("\n{end}\nfn target() {{}}");
            let size = mib * 1024 * 1024;
            let unit = "    return 123456789 # example text\n";
            text.push_str(&unit.repeat((size - text.len() - tail.len()) / unit.len()));
            text.push_str(&" ".repeat(size - text.len() - tail.len()));
            text.push_str(&tail);
            let mut lines = indexed(language);
            lines.update(&text, 120, 18., false);
            for prefix in ["", start] {
                text.replace_range(..text.find('\n').unwrap(), prefix);
                lines.update(&text, 120, 18., false);
                let last = lines.line_of(text.rfind("fn target").unwrap());
                assert_eq!(&text[lines.range(last)], "fn target() {}");
                let _ = lines.colors(last);
                let _ = lines.fence(last);
                compare_full(&lines, &text);
            }
        }
    }
}

#[test]
fn jumps_across_old_checkpoints_after_several_changes() {
    for (lang, open, close) in [
        (Some(Lang::Python), "\"\"\"", "\"\"\""),
        (Some(Lang::Rust), "/*", "*/"),
        (None, "~~~", "~~~"),
    ] {
        let mut lines = indexed(lang);
        let mut text = format!(
            "{open}\n{}{close}\n{}",
            "return 1\n".repeat(220),
            "fn valid() {{}}\n".repeat(270)
        );
        lines.update(&text, 90, 18., false);
        compare_full(&lines, &text);
        for prefix in ["", "\n\n", open] {
            text.replace_range(..text.find('\n').unwrap(), prefix);
            lines.update(&text, 90, 18., false);
            let _ = lines.fence(155);
            let _ = lines.colors(155);
        }
        let _ = lines.colors(430);
        let _ = lines.fence(430);
        compare_full(&lines, &text);
    }
}
