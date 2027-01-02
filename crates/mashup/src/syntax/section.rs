//! Раздел `section Section1; shared Имя = …;` — в таком виде запросы лежат в книге.

use super::lex::{Kind, quote_name, tokens};
use crate::fault::Fault;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub text: String,
    /// Описание перед запросом вместе со скобками: `[ Description = "…" ]`.
    pub attributes: String,
}

pub fn split_section(source: &str) -> Result<Vec<Member>, Fault> {
    let tokens = tokens(source)?;
    let mut at = 0;
    let is = |at: usize, name: &str| matches!(&tokens[at].kind, Kind::Name(own) if &**own == name);
    let wrong = |at: usize| {
        Fault::syntax(
            tokens[at].start,
            source,
            "раздел запросов записан с ошибкой",
            "malformed query section",
        )
    };
    let skip = |mut at: usize| -> Option<usize> {
        let mut depth = 0i32;
        loop {
            match &tokens[at].kind {
                Kind::End => return None,
                Kind::Sign("(" | "[" | "{") => depth += 1,
                Kind::Sign(")" | "]" | "}") => depth -= 1,
                Kind::Sign(";") if depth <= 0 => return Some(at),
                _ => {}
            }
            at += 1;
        }
    };
    let mut attributes = String::new();
    if is(at, "section") {
        at = skip(at).ok_or_else(|| wrong(at))? + 1;
    }
    let mut output = Vec::new();
    while tokens[at].kind != Kind::End {
        if tokens[at].kind == Kind::Sign("[") {
            let start = at;
            let mut depth = 0;
            loop {
                match &tokens[at].kind {
                    Kind::Sign("[") => depth += 1,
                    Kind::Sign("]") => depth -= 1,
                    Kind::End => return Err(wrong(start)),
                    _ => {}
                }
                at += 1;
                if depth == 0 {
                    break;
                }
            }
            source[tokens[start].start..tokens[at - 1].end].clone_into(&mut attributes);
            continue;
        }
        if is(at, "section") {
            at = skip(at).ok_or_else(|| wrong(at))? + 1;
            attributes.clear();
            continue;
        }
        if is(at, "shared") {
            at += 1;
        }
        let (Kind::Name(name) | Kind::Quoted(name)) = &tokens[at].kind else {
            return Err(wrong(at));
        };
        if tokens[at + 1].kind != Kind::Sign("=") {
            return Err(wrong(at + 1));
        }
        let first = at + 2;
        at = skip(first).ok_or_else(|| wrong(first))?;
        output.push(Member {
            name: name.to_string(),
            text: source[tokens[first].start..tokens[at].start]
                .trim_end()
                .to_owned(),
            attributes: std::mem::take(&mut attributes),
        });
        at += 1;
    }
    Ok(output)
}

pub fn print_section(members: &[Member]) -> String {
    let mut output = String::from("section Section1;\r\n");
    for member in members {
        output.push_str("\r\n");
        if !member.attributes.is_empty() {
            output.push_str(&member.attributes);
            output.push_str("\r\n");
        }
        output.push_str("shared ");
        output.push_str(&quote_name(&member.name));
        output.push_str(" = ");
        output.push_str(&member.text);
        // Примечание до конца строки не должно поглотить точку с запятой.
        if member
            .text
            .lines()
            .last()
            .is_some_and(|line| line.contains("//"))
        {
            output.push_str("\r\n");
        }
        output.push_str(";\r\n");
    }
    output
}
