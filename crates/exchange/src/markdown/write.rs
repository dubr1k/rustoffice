//! Фрагмент разметкой Markdown.

use ro_excerpt::{Align, Block, Excerpt, Item, Kind, Look, Paragraph, Piece, Table};

/// Один абзац без своих свойств: он встаёт прямо в строку.
pub(super) fn is_inline(excerpt: &Excerpt) -> bool {
    match excerpt.blocks.as_slice() {
        [Block::Paragraph(paragraph)] => paragraph.kind == Kind::Plain && paragraph.item.is_none(),
        _ => false,
    }
}

pub(super) fn write(excerpt: &Excerpt) -> String {
    if let [Block::Paragraph(paragraph)] = excerpt.blocks.as_slice()
        && is_inline(excerpt)
    {
        return words(paragraph, "\\\n");
    }
    let mut output = String::new();
    let mut lists = Lists::default();
    let mut previous: Option<&Paragraph> = None;
    for block in &excerpt.blocks {
        let text = match block {
            Block::Table(source) => {
                previous = None;
                lists.0.clear();
                gap(&mut output, 2);
                table(source)
            }
            Block::Paragraph(paragraph) if paragraph.is_empty() => continue,
            Block::Paragraph(paragraph) => {
                let is_joined = previous.is_some_and(|known| is_joined(known, paragraph));
                gap(&mut output, if is_joined { 1 } else { 2 });
                let is_code = previous.is_some_and(|known| known.kind == Kind::Code);
                previous = Some(paragraph);
                if paragraph.item.is_none() {
                    lists.0.clear();
                }
                if is_code && paragraph.kind == Kind::Code {
                    // Соседние строки кода — один блок.
                    continue_code(&mut output, paragraph);
                    continue;
                }
                line(paragraph, &mut lists)
            }
        };
        output.push_str(&text);
    }
    output
}

fn gap(output: &mut String, lines: usize) {
    if !output.is_empty() {
        output.push_str(&"\n".repeat(lines));
    }
}

fn is_joined(above: &Paragraph, below: &Paragraph) -> bool {
    let are_items = above.item.is_some() && below.item.is_some();
    are_items || (above.kind == Kind::Code && below.kind == Kind::Code)
}

/// Отступ содержимого и номер последнего пункта каждого уровня.
#[derive(Default)]
struct Lists(Vec<(usize, usize, bool)>);

impl Lists {
    fn mark(&mut self, item: Item) -> String {
        let depth = usize::from(item.level);
        self.0.truncate(depth + 1);
        if self.0.last().is_some_and(|last| last.2 != item.is_numbered) && self.0.len() > depth {
            self.0.pop();
        }
        if self.0.len() <= depth {
            // Пропущенный уровень вложить не во что.
            let indent = self.0.last().map_or(0, |last| last.0);
            self.0.push((indent, 0, item.is_numbered));
        }
        let at = self.0.len() - 1;
        let start = match at {
            0 => 0,
            _ => self.0[at - 1].0,
        };
        let own = &mut self.0[at];
        own.1 += 1;
        let mark = match item.is_numbered {
            true => format!("{}. ", own.1),
            false => "- ".to_owned(),
        };
        own.0 = start + mark.len();
        format!("{}{mark}", " ".repeat(start))
    }
}

fn line(paragraph: &Paragraph, lists: &mut Lists) -> String {
    if let Some(item) = paragraph.item {
        let mark = lists.mark(item);
        let indent = lists.0.last().map_or(0, |last| last.0);
        let next = format!("\\\n{}", " ".repeat(indent));
        return mark + &words(paragraph, &next);
    }
    match paragraph.kind {
        Kind::Plain => guard(words(paragraph, "\\\n")),
        Kind::Heading(level) => {
            let mark = "#".repeat(usize::from(level.clamp(1, 6)));
            format!("{mark} {}", words(paragraph, " "))
        }
        Kind::Quote => format!("> {}", guard(words(paragraph, "\\\n> "))),
        Kind::Code => {
            let text = paragraph.text();
            let fence = fence(&text, 3);
            format!("{fence}\n{text}\n{fence}")
        }
    }
}

/// Ограда длиннее любой цепочки обратных кавычек внутри.
fn fence(text: &str, least: usize) -> String {
    let runs = text.split(|c| c != '`').map(str::len);
    "`".repeat(runs.max().map_or(least, |longest| least.max(longest + 1)))
}

fn continue_code(output: &mut String, paragraph: &Paragraph) {
    let text = paragraph.text();
    let body = output.trim_end();
    let known = body.rfind('\n').map_or("", |at| &body[at + 1..]).to_owned();
    // Ограда прежнего блока может быть короче нужной.
    if fence(&text, 3).len() > known.len() {
        let fence = fence(&text, 3);
        output.push_str(&format!("\n{fence}\n{text}\n{fence}"));
        return;
    }
    let end = body.len() - known.len();
    output.truncate(end);
    output.push_str(&format!("{text}\n{known}"));
}

/// Начало строки, которое Markdown принял бы за разметку блока.
fn guard(text: String) -> String {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &text[digits..];
    if digits > 0 && digits < 10 && (rest.starts_with(". ") || rest.starts_with(") ")) {
        return format!("{}\\{rest}", &text[..digits]);
    }
    let is_mark = text.starts_with(['#', '>', '+', '-', '=', '|', ':']);
    match is_mark {
        true => format!("\\{text}"),
        false => text,
    }
}

fn words(paragraph: &Paragraph, line: &str) -> String {
    let mut output = String::new();
    let has_bold = !matches!(paragraph.kind, Kind::Heading(_));
    for piece in &paragraph.pieces {
        if let Piece::Text(text, look) = piece {
            piece_text(text, look, has_bold, line, &mut output);
        }
    }
    output
}

fn piece_text(text: &str, look: &Look, has_bold: bool, line: &str, output: &mut String) {
    // Знаки оформления стоят вплотную к словам, пробелы остаются снаружи.
    let body = text.trim();
    if body.is_empty() {
        output.push_str(&text.replace('\n', line));
        return;
    }
    let start = text.len() - text.trim_start().len();
    let (before, after) = (&text[..start], &text[start + body.len()..]);
    let mut marks = Vec::new();
    if look.bold && has_bold {
        marks.push("**");
    }
    if look.italic {
        marks.push("*");
    }
    if look.strike {
        marks.push("~~");
    }
    let mut inner = match look.code {
        true => {
            let fence = fence(body, 1);
            let space = match body.starts_with('`') || body.ends_with('`') {
                true => " ",
                false => "",
            };
            format!("{fence}{space}{}{space}{fence}", body.replace('\n', " "))
        }
        false => escape(body).replace('\n', line),
    };
    for mark in marks.iter().rev() {
        inner = format!("{mark}{inner}{mark}");
    }
    if let Some(link) = &look.link {
        let link = link.replace(['<', '>', '\n'], "");
        inner = match link.contains([' ', '(', ')']) {
            true => format!("[{inner}](<{link}>)"),
            false => format!("[{inner}]({link})"),
        };
    }
    output.push_str(&before.replace('\n', line));
    output.push_str(&inner);
    output.push_str(&after.replace('\n', line));
}

fn escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for symbol in text.chars() {
        if matches!(symbol, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '~' | '$') {
            output.push('\\');
        }
        output.push(symbol);
    }
    output
}

/// Первая строка таблицы Markdown всегда заголовок.
fn table(table: &Table) -> String {
    let (cells, rows, columns) = table.grid();
    let mut texts = vec![vec![String::new(); columns]; rows];
    let mut aligns = vec![None; columns];
    for placed in cells {
        let all = placed.cell.paragraphs.iter();
        let lines = all.map(|paragraph| words(paragraph, "<br>"));
        let text = lines.collect::<Vec<_>>().join("<br>");
        texts[placed.row][placed.column] = text.replace('|', "\\|");
        let first = placed.cell.paragraphs.first();
        // Выравнивание задаёт первая строка данных: шапка часто по центру.
        if placed.row <= 1 {
            aligns[placed.column] = first.and_then(|paragraph| paragraph.align);
        }
    }
    let row = |cells: &[String]| format!("| {} |", cells.join(" | "));
    let rule = aligns.iter().map(|align| {
        let rule = match align {
            Some(Align::Center) => ":---:",
            Some(Align::End) => "---:",
            _ => "---",
        };
        rule.to_owned()
    });
    let mut lines: Vec<String> = texts.iter().map(|cells| row(cells)).collect();
    if !lines.is_empty() {
        lines.insert(1, row(&rule.collect::<Vec<_>>()));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::super::read::copy;
    use super::*;

    #[test]
    fn notes_survive_the_round_trip() {
        let source = "## Итоги\n\nОбычный **важный** и [адрес](https://example.org).\n\n\
                      - один\n  1. вложенный\n  2. второй\n- два\n\n\
                      | Имя | Сумма |\n| --- | ---: |\n| а\\|б | 5 |\n\n> цитата\n\n\
                      ```\nlet a = 1;\n```";
        assert_eq!(write(&copy(source)), source);
    }

    #[test]
    fn plain_words_do_not_become_markup() {
        let mut paragraph = Paragraph::default();
        paragraph.push("# не *заголовок*", &Look::default());
        let excerpt = Excerpt {
            blocks: vec![
                Block::Paragraph(paragraph.clone()),
                Block::Paragraph(paragraph),
            ],
        };
        let line = "\\# не \\*заголовок\\*";
        assert_eq!(write(&excerpt), format!("{line}\n\n{line}"));
    }
}
