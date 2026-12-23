//! Фрагмент разметкой LaTeX.

use ro_excerpt::{Align, Block, Excerpt, Item, Kind, Look, Paragraph, Piece, Script, Table};
use ro_source::{EditError, SourceSession};

use crate::steps::Steps;

/// Вставляет фрагмент вместо выделения. Возвращает число рисунков: в исходнике
/// рисунок — отдельный файл, из буфера его взять неоткуда.
pub(crate) fn paste(session: &mut SourceSession, excerpt: &Excerpt) -> Result<usize, EditError> {
    let mut steps = Steps::new(session);
    let edit = steps
        .model()
        .insert_text(session.selection(), &write(excerpt));
    steps.run(edit)?;
    steps.finish(session);
    let paragraphs = excerpt.blocks.iter().flat_map(|block| match block {
        Block::Paragraph(paragraph) => vec![paragraph],
        Block::Table(table) => {
            let cells = table.rows.iter().flatten();
            cells.flat_map(|cell| &cell.paragraphs).collect()
        }
    });
    let pieces = paragraphs.flat_map(|paragraph| &paragraph.pieces);
    Ok(pieces
        .filter(|piece| matches!(piece, Piece::Picture(_)))
        .count())
}

fn write(excerpt: &Excerpt) -> String {
    if let [Block::Paragraph(paragraph)] = excerpt.blocks.as_slice()
        && paragraph.kind == Kind::Plain
        && paragraph.item.is_none()
    {
        return words(paragraph);
    }
    let mut output = String::new();
    // Открытые списки: у каждого вид, вложенность — их число.
    let mut lists: Vec<bool> = Vec::new();
    let mut is_code = false;
    for block in &excerpt.blocks {
        let paragraph = match block {
            Block::Paragraph(paragraph) if paragraph.is_empty() => continue,
            Block::Paragraph(paragraph) => Some(paragraph),
            Block::Table(_) => None,
        };
        let is_next_code = paragraph.is_some_and(|own| own.kind == Kind::Code);
        if is_code && !is_next_code {
            output.push_str("\\end{verbatim}\n\n");
        }
        let item = paragraph.and_then(|own| own.item);
        nest(&mut output, &mut lists, item);
        match block {
            Block::Table(source) => output.push_str(&table(source)),
            Block::Paragraph(paragraph) => match (item, paragraph.kind) {
                (Some(_), _) => {
                    let indent = "  ".repeat(lists.len());
                    output.push_str(&format!("{indent}\\item {}\n", words(paragraph)));
                }
                (None, Kind::Code) => {
                    if !is_code {
                        output.push_str("\\begin{verbatim}\n");
                    }
                    output.push_str(&paragraph.text());
                    output.push('\n');
                }
                (None, Kind::Heading(level)) => {
                    let name = match level {
                        0 | 1 => "section",
                        2 => "subsection",
                        3 => "subsubsection",
                        4 => "paragraph",
                        _ => "subparagraph",
                    };
                    output.push_str(&format!("\\{name}{{{}}}\n\n", words(paragraph)));
                }
                (None, Kind::Quote) => {
                    let text = words(paragraph);
                    output.push_str(&format!("\\begin{{quote}}\n{text}\n\\end{{quote}}\n\n"));
                }
                (None, Kind::Plain) => output.push_str(&format!("{}\n\n", words(paragraph))),
            },
        }
        is_code = is_next_code;
    }
    if is_code {
        output.push_str("\\end{verbatim}\n");
    }
    nest(&mut output, &mut lists, None);
    output
}

/// Открывает и закрывает списки до уровня пункта.
fn nest(output: &mut String, lists: &mut Vec<bool>, item: Option<Item>) {
    let name = |is_numbered: bool| if is_numbered { "enumerate" } else { "itemize" };
    // Глубже четырёх списков LaTeX не вкладывает.
    let depth = item.map_or(0, |item| usize::from(item.level).min(3) + 1);
    let close = |output: &mut String, lists: &mut Vec<bool>| {
        if let Some(last) = lists.pop() {
            let indent = "  ".repeat(lists.len());
            output.push_str(&format!("{indent}\\end{{{}}}\n", name(last)));
            if lists.is_empty() {
                output.push('\n');
            }
        }
    };
    while lists.len() > depth {
        close(output, lists);
    }
    let Some(item) = item else {
        return;
    };
    if lists.len() == depth && lists.last() != Some(&item.is_numbered) {
        close(output, lists);
    }
    while lists.len() < depth {
        let indent = "  ".repeat(lists.len());
        output.push_str(&format!("{indent}\\begin{{{}}}\n", name(item.is_numbered)));
        lists.push(item.is_numbered);
        if lists.len() < depth {
            // Вложенный список стоит внутри пункта.
            output.push_str(&format!("{}\\item\n", "  ".repeat(lists.len())));
        }
    }
}

fn words(paragraph: &Paragraph) -> String {
    let mut output = String::new();
    let has_bold = !matches!(paragraph.kind, Kind::Heading(_));
    for piece in &paragraph.pieces {
        if let Piece::Text(text, look) = piece {
            output.push_str(&dressed(text, look, has_bold));
        }
    }
    output
}

fn dressed(text: &str, look: &Look, has_bold: bool) -> String {
    let body = text.trim();
    if body.is_empty() {
        return text.replace('\n', "\\\\\n");
    }
    // Команды стоят вплотную к словам, пробелы остаются снаружи.
    let start = text.len() - text.trim_start().len();
    let (before, after) = (&text[..start], &text[start + body.len()..]);
    let mut inner = escape(body).replace('\n', "\\\\\n");
    let marks = [
        (look.code, "texttt"),
        (look.script == Some(Script::Above), "textsuperscript"),
        (look.script == Some(Script::Below), "textsubscript"),
        (look.strike, "sout"),
        (look.underline && look.link.is_none(), "underline"),
        (look.italic, "textit"),
        (look.bold && has_bold, "textbf"),
    ];
    for (_, name) in marks.iter().filter(|(is_on, _)| *is_on) {
        inner = format!("\\{name}{{{inner}}}");
    }
    if let Some(link) = &look.link {
        let link = link.replace(['{', '}', '\n', '\\'], "");
        inner = format!("\\href{{{link}}}{{{inner}}}");
    }
    let line = |text: &str| text.replace('\n', "\\\\\n");
    format!("{}{inner}{}", line(before), line(after))
}

/// Знаки, которые LaTeX понял бы как команды.
fn escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for symbol in text.chars() {
        match symbol {
            '\\' => output.push_str("\\textbackslash{}"),
            '~' => output.push_str("\\textasciitilde{}"),
            '^' => output.push_str("\\textasciicircum{}"),
            '{' | '}' | '$' | '&' | '#' | '_' | '%' => {
                output.push('\\');
                output.push(symbol);
            }
            '\u{A0}' => output.push('~'),
            symbol => output.push(symbol),
        }
    }
    output
}

fn table(table: &Table) -> String {
    let (cells, rows, columns) = table.grid();
    let mut aligns = vec!['l'; columns];
    let mut lines: Vec<Vec<(usize, u32, String)>> = vec![Vec::new(); rows];
    for placed in cells {
        let all = placed.cell.paragraphs.iter().map(words);
        // Перевод строки внутри ячейки начал бы новую строку таблицы.
        let text = all.collect::<Vec<_>>().join(" ").replace("\\\\\n", " ");
        let text = match placed.cell.is_heading {
            true if !text.is_empty() => format!("\\textbf{{{text}}}"),
            _ => text,
        };
        if placed.row <= 1 {
            let first = placed.cell.paragraphs.first();
            aligns[placed.column] = match first.and_then(|own| own.align) {
                Some(Align::Center) => 'c',
                Some(Align::End) => 'r',
                _ => 'l',
            };
        }
        lines[placed.row].push((placed.column, placed.cell.columns.max(1), text));
    }
    let aligns: String = aligns.iter().collect();
    let mut output = format!("\\begin{{tabular}}{{{aligns}}}\n\\hline\n");
    for line in lines {
        let mut texts = Vec::new();
        let mut at = 0;
        for (column, span, text) in line {
            // Место под ячейкой, которая тянется сверху, остаётся пустым.
            while at < column {
                texts.push(String::new());
                at += 1;
            }
            at += span as usize;
            texts.push(match span {
                1 => text,
                span => format!("\\multicolumn{{{span}}}{{l}}{{{text}}}"),
            });
        }
        output.push_str(&format!("{} \\\\\n", texts.join(" & ")));
    }
    output + "\\hline\n\\end{tabular}\n\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph(text: &str, look: &Look, item: Option<Item>) -> Block {
        let mut output = Paragraph {
            item,
            ..Paragraph::default()
        };
        output.push(text, look);
        Block::Paragraph(output)
    }

    #[test]
    fn marks_and_lists_are_written() {
        let bold = Look {
            bold: true,
            ..Look::default()
        };
        let one = Excerpt {
            blocks: vec![paragraph("5 % ", &bold, None)],
        };
        assert_eq!(write(&one), "\\textbf{5 \\%} ");
        let item = |level, is_numbered| Some(Item { level, is_numbered });
        let plain = Look::default();
        let list = Excerpt {
            blocks: vec![
                paragraph("a", &plain, item(0, false)),
                paragraph("b", &plain, item(1, true)),
                paragraph("c", &plain, item(0, false)),
                paragraph("d", &plain, None),
            ],
        };
        assert_eq!(
            write(&list),
            "\\begin{itemize}\n  \\item a\n  \\begin{enumerate}\n    \\item b\n  \\end{enumerate}\n  \
             \\item c\n\\end{itemize}\n\nd\n\n"
        );
    }
}
