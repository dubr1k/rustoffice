//! Запись дерева строкой.

use crate::model::SEPARATOR;
use crate::symbols::{accent_name, is_command, operator_name, special, usual_placement};
use crate::{Node, Placement, Row, Style};

pub(crate) fn print(row: &Row) -> String {
    let mut output = String::new();
    nodes(row, false, &mut output);
    output
}

/// `is_line` — строка системы уравнений, где `&` не экранируется.
fn nodes(row: &Row, is_line: bool, output: &mut String) {
    for item in row.nodes() {
        node(item, is_line, output);
    }
}

fn group(row: &Row, output: &mut String) {
    output.push('{');
    nodes(row, false, output);
    output.push('}');
}

fn node(node: &Node, is_line: bool, output: &mut String) {
    match node {
        Node::Text { text, style } => self::text(text, *style, is_line, output),
        Node::Fraction { top, bottom } => {
            output.push_str("\\frac");
            group(top, output);
            group(bottom, output);
        }
        Node::Script { base, sub, sup } => {
            match is_simple(base) {
                true => nodes(base, false, output),
                false => group(base, output),
            }
            scripts(sub.as_ref(), sup.as_ref(), output);
        }
        Node::Root { degree, body } => {
            output.push_str("\\sqrt");
            if let Some(degree) = degree {
                let mut inner = String::new();
                nodes(degree, false, &mut inner);
                match inner.contains(']') {
                    true => output.push_str(&format!("[{{{inner}}}]")),
                    false => output.push_str(&format!("[{inner}]")),
                }
            }
            group(body, output);
        }
        Node::Operator {
            symbol,
            placement,
            sub,
            sup,
            body,
        } => {
            match operator_name(*symbol) {
                Some(name) => command(name, output),
                None => output.push(*symbol),
            }
            if *placement != usual_placement(*symbol) {
                output.push_str(match placement {
                    Placement::UnderOver => "\\limits",
                    Placement::Side => "\\nolimits",
                });
            }
            scripts(sub.as_ref(), sup.as_ref(), output);
            group(body, output);
        }
        Node::Fence {
            open,
            separator,
            close,
            parts,
        } => fence(*open, *separator, *close, parts, output),
        Node::Matrix(rows) => matrix("matrix", rows, output),
        Node::Lines(rows) => lines("aligned", rows, output),
        Node::Function {
            name,
            low,
            high,
            body,
        } => {
            match is_command(name) {
                true => command(name, output),
                false => output.push_str(&format!("\\operatorname{{{name}}}")),
            }
            scripts(low.as_ref(), high.as_ref(), output);
            group(body, output);
        }
        Node::Accent { mark, body } => {
            command(accent_name(*mark).unwrap_or_default(), output);
            group(body, output);
        }
        Node::Bar { is_over, body } => {
            command(if *is_over { "overline" } else { "underline" }, output);
            group(body, output);
        }
    }
}

fn command(name: &str, output: &mut String) {
    output.push('\\');
    output.push_str(name);
}

/// Основание, которое не нуждается в фигурных скобках перед индексом.
fn is_simple(base: &Row) -> bool {
    match base.nodes() {
        [
            Node::Text {
                text,
                style: Style::Italic,
            },
        ] => {
            let mut symbols = text.chars();
            symbols.next().is_some_and(char::is_alphanumeric) && symbols.next().is_none()
        }
        [Node::Fence { .. }] => true,
        _ => false,
    }
}

fn scripts(sub: Option<&Row>, sup: Option<&Row>, output: &mut String) {
    for (sign, row) in [('_', sub), ('^', sup)] {
        let Some(row) = row else { continue };
        output.push(sign);
        match is_simple(row) && matches!(row.nodes(), [Node::Text { .. }]) {
            true => nodes(row, false, output),
            false => group(row, output),
        }
    }
}

fn text(text: &str, style: Style, is_line: bool, output: &mut String) {
    let open = match style {
        Style::Italic => {
            for symbol in text.chars() {
                match symbol {
                    '&' if is_line => output.push('&'),
                    symbol => escape(symbol, output),
                }
            }
            return;
        }
        Style::Plain => "\\mathrm{",
        Style::Bold => "\\mathbf{",
        Style::BoldItalic => "\\boldsymbol{",
        Style::Words => "\\text{",
    };
    output.push_str(open);
    for symbol in text.chars() {
        match symbol {
            ' ' if style == Style::Words => output.push(' '),
            symbol => escape(symbol, output),
        }
    }
    output.push('}');
}

fn escape(symbol: char, output: &mut String) {
    match symbol {
        '{' | '}' | '_' | '&' | '%' | '#' | '$' | ' ' => {
            output.push('\\');
            output.push(symbol);
        }
        '\u{A0}' => output.push('~'),
        symbol => match special(symbol) {
            // Пробел отделяет команду от следующей буквы и сам не читается.
            Some(name) => output.push_str(&format!("\\{name}{{}}")),
            None => output.push(symbol),
        },
    }
}

fn fence(
    open: Option<char>,
    separator: char,
    close: Option<char>,
    parts: &[Row],
    output: &mut String,
) {
    if let [part] = parts {
        match (open, close, part.nodes()) {
            (Some('{'), None, [Node::Lines(rows)]) => return lines("cases", rows, output),
            (Some(open), Some(close), [Node::Matrix(rows)]) => {
                if let Some(name) = bracketed(open, close) {
                    return matrix(name, rows, output);
                }
            }
            _ => {}
        }
    }
    output.push_str("\\left");
    delimiter(open, output);
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            output.push_str("\\middle");
            delimiter(Some(separator), output);
        }
        nodes(part, false, output);
    }
    output.push_str("\\right");
    delimiter(close, output);
}

fn bracketed(open: char, close: char) -> Option<&'static str> {
    let found = MATRICES.iter().find(|(_, pair)| *pair == (open, close));
    found.map(|(name, _)| *name)
}

/// Матрицы вместе со скобками.
pub(crate) const MATRICES: &[(&str, (char, char))] = &[
    ("pmatrix", ('(', ')')),
    ("bmatrix", ('[', ']')),
    ("Bmatrix", ('{', '}')),
    ("vmatrix", (SEPARATOR, SEPARATOR)),
    ("Vmatrix", ('‖', '‖')),
];

/// Команды для скобок. Остальные знаки пишутся сами.
const DELIMITERS: &[(&str, char)] = &[
    ("langle", '⟨'),
    ("rangle", '⟩'),
    ("lfloor", '⌊'),
    ("rfloor", '⌋'),
    ("lceil", '⌈'),
    ("rceil", '⌉'),
];

fn delimiter(symbol: Option<char>, output: &mut String) {
    match symbol {
        None => output.push('.'),
        Some('{') => output.push_str("\\{"),
        Some('}') => output.push_str("\\}"),
        Some('‖') => output.push_str("\\|"),
        Some(symbol) => {
            let name = DELIMITERS.iter().find(|(_, known)| *known == symbol);
            match name {
                Some((name, _)) => output.push_str(&format!("\\{name} ")),
                None => output.push(symbol),
            }
        }
    }
}

fn matrix(name: &str, rows: &[Vec<Row>], output: &mut String) {
    output.push_str(&format!("\\begin{{{name}}}"));
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            output.push_str(" \\\\ ");
        }
        for (index, cell) in row.iter().enumerate() {
            if index > 0 {
                output.push_str(" & ");
            }
            nodes(cell, false, output);
        }
    }
    output.push_str(&format!("\\end{{{name}}}"));
}

fn lines(name: &str, rows: &[Row], output: &mut String) {
    output.push_str(&format!("\\begin{{{name}}}"));
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            output.push_str(" \\\\ ");
        }
        nodes(row, true, output);
    }
    output.push_str(&format!("\\end{{{name}}}"));
}
