//! Первая несогласованная скобка или незакрытая многострочная конструкция.
//! Это подсказка для редактора. Исходник не исполняется и не компилируется.
use super::{Kind, Lang, Source, State, Syntax, scan};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Issue {
    /// Байт первого символа и строка с единицы.
    pub offset: usize,
    pub line: usize,
    /// Какого закрывающего знака не хватает. None — лишняя скобка.
    pub expected: Option<&'static str>,
}

pub fn first_issue(source: &Source) -> Option<Issue> {
    let Syntax::Code(lang) = source.syntax() else {
        return None;
    };
    // В оболочке есть case ... pattern), в YAML скобки в обычном тексте.
    if matches!(lang, Lang::Plain | Lang::Shell | Lang::Yaml) {
        return None;
    }
    let mut stack = Vec::<Issue>::new();
    let mut state = State::default();
    let mut start = 0;
    let mut open = None;
    for (index, raw) in source.text().split_inclusive('\n').enumerate() {
        let line = raw.trim_end_matches(['\r', '\n']);
        let issue = |at, expected| Issue {
            offset: start + at,
            line: index + 1,
            expected,
        };
        let mut last = None;
        let mut bad = None;
        let mut ambiguous = false;
        scan(line, lang, &mut state, |part, kind| {
            if kind != Kind::Code {
                last = Some(part.start);
                return;
            }
            for (i, ch) in line[part.clone()].char_indices() {
                if bad.is_some() || ambiguous {
                    break;
                }
                let at = part.start + i;
                let expected = match ch {
                    '(' => ")",
                    '[' => "]",
                    '{' => "}",
                    ')' | ']' | '}' => {
                        let top = stack.pop().and_then(|opener| opener.expected);
                        if !top.is_some_and(|s| s.starts_with(ch)) {
                            bad = Some(issue(at, top));
                        }
                        continue;
                    }
                    // В регулярном выражении JS и в разметке JSX действуют
                    // другие правила. Не выдаём догадку за ошибку.
                    '/' if matches!(lang, Lang::JavaScript | Lang::TypeScript)
                        && (line[..at]
                            .trim_end()
                            .ends_with(['=', '(', ',', ':', '>', '<'])
                            || line[..at].trim().is_empty()) =>
                    {
                        ambiguous = true;
                        break;
                    }
                    _ => continue,
                };
                if stack.len() >= 4096 {
                    ambiguous = true;
                    break;
                }
                stack.push(issue(at, Some(expected)));
            }
        });
        if ambiguous {
            return None;
        }
        if bad.is_some() {
            return bad;
        }
        match state {
            State::Plain => open = None,
            _ if open.is_none() || last.is_some_and(|at| at > 0) => {
                let delimiter = match state {
                    State::Block(_) => "*/",
                    State::String(delimiter) | State::Raw(delimiter) => delimiter,
                    State::Plain => unreachable!(),
                };
                open = Some(issue(last.unwrap_or_default(), Some(delimiter)));
            }
            _ => {}
        }
        start += raw.len();
    }
    open.or_else(|| stack.pop())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(text: &str, lang: Lang) -> Option<Issue> {
        first_issue(&Source::new(text).with_syntax(Syntax::Code(lang)))
    }

    #[test]
    fn brackets_are_checked_only_in_code() {
        let input = "print(')') # (\r\nимя = [1, 2)";
        let found = issue(input, Lang::Python).unwrap();
        assert_eq!(
            (found.offset, found.line, found.expected),
            (input.len() - 1, 2, Some("]"))
        );
        assert_eq!(issue("fn f() { /* ] */ }", Lang::Rust), None);
        assert_eq!(issue("let s = /[)]/;", Lang::JavaScript), None);
        assert_eq!(issue(") текст", Lang::Plain), None);
        assert_eq!(issue("print(1", Lang::Python).unwrap().offset, 5);
        assert_eq!(issue("]", Lang::Json).unwrap().expected, None);
        assert_eq!(
            issue("/* (\n/* */", Lang::Rust).unwrap().expected,
            Some("*/")
        );
        assert_eq!(issue("s = \"\"\"\nx", Lang::Python).unwrap().offset, 4);
        assert_eq!(issue(&"(".repeat(8192), Lang::Python), None);
    }
}
