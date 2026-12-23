//! Имена шагов верхнего let. Выражения M не вычисляем, к источникам не обращаемся.

use super::{quoted, without_notes};

/// Если границы привязок неясны, оставляем только исходный текст запроса.
pub(super) fn names(text: &str) -> Option<Vec<String>> {
    let mut rest = without_notes(text).strip_prefix("let")?;
    if rest.starts_with(ident) {
        return None;
    }
    let mut names = Vec::new();
    loop {
        rest = without_notes(rest);
        let name = if let Some(q) = rest.strip_prefix('#').filter(|s| s.starts_with('"')) {
            let end = quoted(q);
            rest = &q[end..];
            q[..end].strip_suffix('"')?.get(1..)?.replace("\"\"", "\"")
        } else {
            let end = rest.find(|c| !ident(c))?;
            let name = rest[..end].to_owned();
            rest = &rest[end..];
            name
        };
        if name.is_empty() || name.len() > 1024 || names.len() >= 256 {
            return None;
        }
        names.push(name);
        rest = without_notes(rest).strip_prefix('=')?;
        let (tail, last) = after_expression(rest)?;
        if last {
            return (!without_notes(tail).is_empty()).then_some(names);
        }
        rest = tail;
    }
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.')
}

/// Пропускаем запятые в вызовах функций, записях, списках и вложенных let.
fn after_expression(mut rest: &str) -> Option<(&str, bool)> {
    let mut closing = Vec::new();
    let mut nested = 0usize;
    let mut started = false;
    loop {
        rest = without_notes(rest);
        let first = rest.chars().next()?;
        if ident(first) {
            let end = rest.find(|c| !ident(c)).unwrap_or(rest.len());
            let word = &rest[..end];
            rest = &rest[end..];
            if closing.is_empty() {
                match word {
                    "let" => nested += 1,
                    "in" if nested == 0 => return started.then_some((rest, true)),
                    "in" => nested -= 1,
                    _ => {}
                }
            }
        } else if first == '"' {
            rest = &rest[quoted(rest)..];
        } else {
            rest = &rest[first.len_utf8()..];
            match first {
                '(' => closing.push(')'),
                '[' => closing.push(']'),
                '{' => closing.push('}'),
                ')' | ']' | '}' if closing.pop()? != first => return None,
                ',' if closing.is_empty() && nested == 0 => {
                    return started.then_some((rest, false));
                }
                _ => {}
            }
            if closing.len() > 256 {
                return None;
            }
        }
        started = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_outer_steps_are_shown() {
        let text = r#"let Источник = let x = 1, y = 2 in x,
            // in, ignored
            #"Продажи, ""шт""" = Table.SelectRows(Источник, each [City] = "in,"),
            Итого = {[a=1,b=2], 3} /* , in */ in Итого"#;
        assert_eq!(
            names(text).unwrap(),
            ["Источник", "Продажи, \"шт\"", "Итого"]
        );
    }

    #[test]
    fn unsupported_or_incomplete_expression_stays_text() {
        for text in [
            "1",
            "letter = 1 in x",
            "let x = (1] in x",
            "let x = in x",
            "let x = 1 in",
            "let x = 1, y =",
        ] {
            assert_eq!(names(text), None);
        }
    }
}
