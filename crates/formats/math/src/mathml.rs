//! Уравнение в разметке MathML, которую браузер рисует сам.

use ro_codecs::xml::{escape_attribute, escape_text};
use ro_equations::{Equation, Node, Placement, Row, Style};

/// Невидимый знак между именем функции и её аргументом.
const APPLY: &str = "<mo>&#x2061;</mo>";

/// `is_display` — формула стоит отдельной строкой. Исходная запись остаётся в
/// пояснении, чтобы формулу можно было скопировать.
pub fn math(equation: &Equation, source: &str, is_display: bool) -> String {
    let display = if is_display { "block" } else { "inline" };
    let (body, source) = (row(equation.row()), escape_text(source.trim()));
    format!(
        "<math display=\"{display}\"><semantics>{body}\
         <annotation encoding=\"application/x-tex\">{source}</annotation></semantics></math>"
    )
}

fn row(row: &Row) -> String {
    let body: String = row.nodes().iter().map(node).collect();
    format!("<mrow>{body}</mrow>")
}

fn node(node: &Node) -> String {
    match node {
        Node::Text { text, style } => self::text(text, *style),
        Node::Fraction { top, bottom } => format!("<mfrac>{}{}</mfrac>", row(top), row(bottom)),
        Node::Script { base, sub, sup } => {
            scripts(&row(base), sub.as_ref(), sup.as_ref(), Placement::Side)
        }
        Node::Root { degree, body } => match degree {
            Some(degree) => format!("<mroot>{}{}</mroot>", row(body), row(degree)),
            None => format!("<msqrt>{}</msqrt>", row(body)),
        },
        Node::Operator {
            symbol,
            placement,
            sub,
            sup,
            body,
        } => {
            let symbol = escape(*symbol);
            let base = format!("<mo largeop=\"true\" movablelimits=\"false\">{symbol}</mo>");
            let sign = scripts(&base, sub.as_ref(), sup.as_ref(), *placement);
            format!("{sign}{}", row(body))
        }
        Node::Fence {
            open,
            separator,
            close,
            parts,
        } => {
            let side = |symbol: Option<char>, form: &str| {
                symbol.map_or(String::new(), |symbol| {
                    let symbol = escape(symbol);
                    format!("<mo form=\"{form}\" fence=\"true\" stretchy=\"true\">{symbol}</mo>")
                })
            };
            let separator = escape(*separator);
            let separator = format!("<mo separator=\"true\" stretchy=\"true\">{separator}</mo>");
            let parts: Vec<String> = parts.iter().map(row).collect();
            let parts = parts.join(&separator);
            let (open, close) = (side(*open, "prefix"), side(*close, "postfix"));
            format!("<mrow>{open}{parts}{close}</mrow>")
        }
        Node::Matrix(rows) => {
            let line = |cells: &Vec<Row>| {
                let cells: String = cells.iter().map(|cell| cell_of(&row(cell), "")).collect();
                format!("<mtr>{cells}</mtr>")
            };
            format!(
                "<mtable>{}</mtable>",
                rows.iter().map(line).collect::<String>()
            )
        }
        Node::Lines(rows) => {
            let lines: String = rows.iter().map(line).collect();
            format!("<mtable displaystyle=\"true\">{lines}</mtable>")
        }
        Node::Function {
            name,
            low,
            high,
            body,
        } => {
            let name = format!("<mi mathvariant=\"normal\">{}</mi>", escape_text(name));
            let name = match (low, high) {
                (Some(low), None) => format!("<munder>{name}{}</munder>", row(low)),
                _ => scripts(&name, low.as_ref(), high.as_ref(), Placement::Side),
            };
            format!("{name}{APPLY}{}", row(body))
        }
        Node::Accent { mark, body } => {
            let mark = spacing(*mark);
            format!(
                "<mover accent=\"true\">{}<mo stretchy=\"false\">{mark}</mo></mover>",
                row(body)
            )
        }
        Node::Bar { is_over, body } => {
            let (name, line) = if *is_over {
                ("mover", '\u{203E}')
            } else {
                ("munder", '_')
            };
            format!(
                "<{name}>{}<mo stretchy=\"true\">{line}</mo></{name}>",
                row(body)
            )
        }
    }
}

fn scripts(base: &str, sub: Option<&Row>, sup: Option<&Row>, placement: Placement) -> String {
    let (under, over, both) = match placement {
        Placement::UnderOver => ("munder", "mover", "munderover"),
        Placement::Side => ("msub", "msup", "msubsup"),
    };
    match (sub, sup) {
        (None, None) => base.to_owned(),
        (Some(sub), None) => format!("<{under}>{base}{}</{under}>", row(sub)),
        (None, Some(sup)) => format!("<{over}>{base}{}</{over}>", row(sup)),
        (Some(sub), Some(sup)) => format!("<{both}>{base}{}{}</{both}>", row(sub), row(sup)),
    }
}

fn cell_of(body: &str, align: &str) -> String {
    match align {
        "" => format!("<mtd>{body}</mtd>"),
        // Свойство `columnalign` браузеры не поддерживают.
        side => format!("<mtd style=\"text-align:{side}\">{body}</mtd>"),
    }
}

/// Строка системы: по знаку `&` столбцы прижимаются друг к другу.
fn line(own: &Row) -> String {
    let mut cells = vec![String::new()];
    for item in own.nodes() {
        let Node::Text { text, style } = item else {
            if let Some(cell) = cells.last_mut() {
                cell.push_str(&node(item));
            }
            continue;
        };
        for (index, piece) in text.split('&').enumerate() {
            if index > 0 {
                cells.push(String::new());
            }
            if let Some(cell) = cells.last_mut() {
                cell.push_str(&self::text(piece, *style));
            }
        }
    }
    let has_marks = cells.len() > 1;
    let cells = cells.iter().enumerate().map(|(index, body)| {
        let side = match index % 2 {
            0 if has_marks => "right",
            _ => "left",
        };
        cell_of(&format!("<mrow>{body}</mrow>"), side)
    });
    format!("<mtr>{}</mtr>", cells.collect::<String>())
}

/// Числа целиком, буквы по одной, остальное — знаки действий.
fn text(text: &str, style: Style) -> String {
    let look = match style {
        Style::Words => {
            // Обычные пробелы по краям браузер убирает.
            let words = escape_text(text).replace(' ', "\u{A0}");
            return format!("<mtext>{words}</mtext>");
        }
        Style::Italic => "",
        Style::Plain => " mathvariant=\"normal\"",
        Style::Bold => " mathvariant=\"normal\" style=\"font-weight:bold\"",
        Style::BoldItalic => " style=\"font-weight:bold\"",
    };
    let mut output = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let is_part = |symbol: char| symbol.is_ascii_digit() || matches!(symbol, '.' | ',');
        let len = if first.is_ascii_digit() {
            let end = rest.find(|symbol| !is_part(symbol)).unwrap_or(rest.len());
            // Точка и запятая в конце принадлежат предложению.
            rest[..end].trim_end_matches(['.', ',']).len()
        } else {
            first.len_utf8()
        };
        let (token, next) = rest.split_at(len);
        rest = next;
        let token = escape_text(token);
        output.push_str(&match first {
            _ if first.is_ascii_digit() => format!("<mn{look}>{token}</mn>"),
            _ if first.is_whitespace() => format!("<mtext>{token}</mtext>"),
            _ if first.is_alphabetic() || matches!(first, '∞' | '∅' | '…' | '⋯') => {
                format!("<mi{look}>{token}</mi>")
            }
            _ => format!("<mo>{token}</mo>"),
        });
    }
    output
}

fn escape(symbol: char) -> String {
    escape_attribute(symbol.encode_utf8(&mut [0; 4]))
}

/// Знак над буквой отдельным символом: сам по себе надстрочный знак лёг бы на
/// соседа.
fn spacing(mark: char) -> char {
    match mark {
        '\u{302}' => '^',
        '\u{30C}' => 'ˇ',
        '\u{303}' => '~',
        '\u{301}' => '´',
        '\u{300}' => '`',
        '\u{307}' => '˙',
        '\u{308}' => '¨',
        '\u{306}' => '˘',
        '\u{305}' => '¯',
        '\u{20D7}' => '→',
        '\u{20DB}' => '⋯',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> String {
        row(Equation::parse(text).unwrap().row())
    }

    #[test]
    fn numbers_stay_whole() {
        assert_eq!(
            body("x=3.14,"),
            "<mrow><mi>x</mi><mo>=</mo><mn>3.14</mn><mo>,</mo></mrow>"
        );
    }

    #[test]
    fn fraction_and_markup_signs() {
        let text = body(r"\frac{a}{b}<c");
        assert!(text.contains("<mfrac><mrow><mi>a</mi></mrow><mrow><mi>b</mi></mrow></mfrac>"));
        assert!(text.contains("<mo>&lt;</mo>"));
    }

    #[test]
    fn system_is_aligned_by_marks() {
        let text = body(r"\begin{aligned}x&=1\\y&=2\end{aligned}");
        assert_eq!(text.matches("<mtr>").count(), 2);
        assert_eq!(text.matches("text-align:right").count(), 2);
    }
}
