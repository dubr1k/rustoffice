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

#[test]
fn raw_string_hides_brackets_and_comments_across_checkpoints() {
    let mut lines = indexed(Some(Lang::Rust));
    let mut text = format!(
        "fn main() {{\nlet s = br##\"\n{}\"# /* }}\n\"##;\n}}",
        "строка\n".repeat(150)
    );
    for hashes in ["##", "#", "##"] {
        let start = text.find("br").unwrap() + 2;
        text.replace_range(start..text.find('"').unwrap(), hashes);
        lines.update(&text, 80, 18., false);
        let last = lines.len() - 1;
        let _ = lines.colors(last);
        let brace = text.find('{').unwrap();
        let wanted = (hashes == "##").then_some([brace, text.len() - 1]);
        assert_eq!(lines.pair(brace), wanted);
        compare_full(&lines, &text);
    }
}

#[test]
fn plain_text_jump_needs_no_previous_lexical_state() {
    let mut lines = indexed(Some(Lang::Plain));
    let text = "/* \"\r\n".repeat(8192);
    lines.update(&text, 90, 18., false);
    assert_eq!(lines.colors(8100), vec![(0..4, None)]);
    assert_eq!(lines.code_state(8100), code::State::Plain);
}

#[test]
fn large_index_does_not_double_its_text_buffer_on_one_edit() {
    let mut lines = indexed(Some(Lang::Rust));
    let mut text = "fn f() {}\r\n".repeat(100_000);
    let count = text.lines().count() + 1;
    lines.reserve(count);
    lines.update(&text, 90, 18., false);
    assert!(lines.starts.capacity() < count + count / 8);
    text.insert(0, 'я');
    lines.update(&text, 90, 18., false);
    assert_eq!(lines.text, text);
    assert!(lines.text.capacity() <= text.len() + (text.len() / 8));
}

#[test]
fn distant_rust_states_match_full_color_scan_after_edits() {
    let mut lines = indexed(Some(Lang::Rust));
    let mut text = format!(
        "{}\r\n{}\n{}",
        "let x=1; ".repeat(2048),
        "foo(); // /*\n".repeat(500),
        "let s = br###\"\n\"## // /*\r\n\"###; /* /* */\n*/ fn target() {}"
    );
    for prefix in ["", "/*", "*/", "let s = r#\"", "\"#;", "\n\n"] {
        text.insert_str(0, prefix);
        lines.update(&text, 100, 19., false);
        let mut state = code::State::Plain;
        let mut expected = Vec::new();
        for line in text.split('\n') {
            expected.push(state);
            let mut output = Vec::new();
            code::scan(
                line.trim_end_matches('\r'),
                Lang::Rust,
                &mut state,
                Some(&mut output),
            );
        }
        for i in (0..lines.len()).rev().step_by(7).chain([0, 1, 200, 400]) {
            assert_eq!(lines.code_state(i), expected[i], "строка {i}");
        }
        compare_full(&lines, &text);
    }
}
