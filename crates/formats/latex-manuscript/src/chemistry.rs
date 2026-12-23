//! Химические формулы пакета `mhchem`: `\ce{H2O}`, `\ce{SO4^2-}`.

/// Переводит запись `mhchem` в запись формулы LaTeX.
pub(crate) fn formula(text: &str) -> String {
    let symbols: Vec<char> = text.chars().collect();
    let mut output = String::new();
    let mut at = 0;
    // Цифра после буквы или скобки — индекс, в начале — коэффициент.
    let mut is_after_atom = false;
    while let Some(symbol) = symbols.get(at).copied() {
        let rest = |mark: &str| {
            let mark: Vec<char> = mark.chars().collect();
            symbols[at..].starts_with(&mark)
        };
        let arrows = [("<=>", "⇌"), ("<->", "↔"), ("->", "→"), ("<-", "←")];
        if let Some((mark, arrow)) = arrows.iter().find(|(mark, _)| rest(mark)) {
            at += mark.len();
            output.push(' ');
            output.push_str(arrow);
            // Условия над стрелкой и под ней.
            for place in ['^', '_'] {
                if symbols.get(at) != Some(&'[') {
                    break;
                }
                let end = symbols[at..].iter().position(|own| *own == ']');
                let Some(end) = end else { break };
                let inner: String = symbols[at + 1..at + end].iter().collect();
                output.push_str(&format!("{place}{{\\text{{{inner}}}}}"));
                at += end + 1;
            }
            output.push(' ');
            is_after_atom = false;
            continue;
        }
        at += 1;
        match symbol {
            '^' | '_' => {
                let mut inner = String::new();
                if symbols.get(at) == Some(&'{') {
                    at += 1;
                    while let Some(own) = symbols.get(at).filter(|own| **own != '}') {
                        inner.push(*own);
                        at += 1;
                    }
                    at += 1;
                } else {
                    while let Some(own) = symbols
                        .get(at)
                        .filter(|own| own.is_ascii_digit() || matches!(own, '+' | '-'))
                    {
                        inner.push(*own);
                        at += 1;
                    }
                }
                let inner = inner.replace('-', "−");
                output.push_str(&format!("{symbol}{{{inner}}}"));
            }
            digit if digit.is_ascii_digit() => {
                let mut digits = String::from(digit);
                while let Some(own) = symbols.get(at).filter(|own| own.is_ascii_digit()) {
                    digits.push(*own);
                    at += 1;
                }
                match is_after_atom {
                    true => output.push_str(&format!("_{{{digits}}}")),
                    false => output.push_str(&format!("{digits}\\,")),
                }
            }
            // Заряд в конце частицы.
            '+' | '-' if is_after_atom && symbols.get(at).is_none_or(|own| *own == ' ') => {
                let sign = if symbol == '-' { "−" } else { "+" };
                output.push_str(&format!("^{{{sign}}}"));
                is_after_atom = false;
            }
            '-' => output.push('−'),
            '*' | '.' => {
                output.push('·');
                is_after_atom = false;
            }
            ' ' => {
                output.push(' ');
                is_after_atom = false;
            }
            letter if letter.is_alphabetic() => {
                let mut name = String::from(letter);
                while let Some(own) = symbols.get(at).filter(|own| own.is_alphabetic()) {
                    name.push(*own);
                    at += 1;
                }
                output.push_str(&format!("\\mathrm{{{name}}}"));
                is_after_atom = true;
            }
            '(' | '[' | '=' | ',' => {
                output.push(symbol);
                is_after_atom = false;
            }
            ')' | ']' => {
                output.push(symbol);
                is_after_atom = true;
            }
            '#' => output.push('≡'),
            '+' | '|' | '/' | ':' => output.push(symbol),
            _ => {}
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_become_indexes() {
        assert_eq!(formula("H2O"), "\\mathrm{H}_{2}\\mathrm{O}");
        assert_eq!(formula("SO4^2-"), "\\mathrm{SO}_{4}^{2−}");
        assert_eq!(formula("Na+"), "\\mathrm{Na}^{+}");
        assert_eq!(
            formula("2H2 + O2 -> 2H2O"),
            "2\\,\\mathrm{H}_{2} + \\mathrm{O}_{2}  →  2\\,\\mathrm{H}_{2}\\mathrm{O}"
        );
    }
}
