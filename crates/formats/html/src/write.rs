//! Фрагмент документа в HTML для буфера обмена.

use std::fmt::Write;

use ro_excerpt::{Align, Block, Cell, Excerpt, Item, Kind, Look, Paragraph, Piece, Script, Table};

use ro_codecs::base64;

pub fn write(excerpt: &Excerpt) -> String {
    let mut output = String::from("<meta charset=\"utf-8\">");
    let mut lists = Lists::default();
    for block in &excerpt.blocks {
        match block {
            Block::Paragraph(paragraph) => {
                match paragraph.item {
                    Some(item) => lists.item(item, &mut output),
                    None => lists.close(0, &mut output),
                }
                block_text(paragraph, &mut output);
            }
            Block::Table(table) => {
                lists.close(0, &mut output);
                write_table(table, &mut output);
            }
        }
    }
    lists.close(0, &mut output);
    output
}

/// Открытые списки от внешнего к внутреннему. Внутри каждого открыт пункт.
#[derive(Default)]
struct Lists(Vec<bool>);

impl Lists {
    fn item(&mut self, item: Item, output: &mut String) {
        let depth = usize::from(item.level) + 1;
        self.close(depth, output);
        if self.0.len() == depth {
            if self.0.last() == Some(&item.is_numbered) {
                output.push_str("</li><li>");
                return;
            }
            self.close(depth - 1, output);
        }
        while self.0.len() < depth {
            output.push_str(if item.is_numbered {
                "<ol><li>"
            } else {
                "<ul><li>"
            });
            self.0.push(item.is_numbered);
        }
    }

    /// Закрывает списки глубже `depth`.
    fn close(&mut self, depth: usize, output: &mut String) {
        while self.0.len() > depth {
            let is_numbered = self.0.pop() == Some(true);
            output.push_str(if is_numbered {
                "</li></ol>"
            } else {
                "</li></ul>"
            });
        }
    }
}

fn block_text(paragraph: &Paragraph, output: &mut String) {
    let heading;
    let tag = match paragraph.kind {
        // Пункт списка уже открыт.
        Kind::Plain if paragraph.item.is_some() => "",
        Kind::Plain | Kind::Quote => "p",
        Kind::Code => "pre",
        Kind::Heading(level) => {
            heading = format!("h{}", level.clamp(1, 6));
            &heading
        }
    };
    let is_quote = paragraph.kind == Kind::Quote;
    if is_quote {
        output.push_str("<blockquote>");
    }
    if !tag.is_empty() {
        output.push('<');
        output.push_str(tag);
        style(&paragraph_style(paragraph), output);
        output.push('>');
    }
    pieces(paragraph, output);
    if !tag.is_empty() {
        let _ = write!(output, "</{tag}>");
    }
    if is_quote {
        output.push_str("</blockquote>");
    }
}

fn paragraph_style(paragraph: &Paragraph) -> String {
    let mut output = String::new();
    if let Some(align) = paragraph.align {
        let align = match align {
            Align::Start => "left",
            Align::Center => "center",
            Align::End => "right",
            Align::Justify => "justify",
        };
        let _ = write!(output, "text-align:{align};");
    }
    let text = paragraph.text();
    let has_spaces = text.contains('\t') || text.contains("  ") || text.starts_with(' ');
    if has_spaces && paragraph.kind != Kind::Code {
        output.push_str("white-space:pre-wrap;");
    }
    output
}

fn style(text: &str, output: &mut String) {
    if !text.is_empty() {
        let _ = write!(output, " style=\"{}\"", text.trim_end_matches(';'));
    }
}

fn pieces(paragraph: &Paragraph, output: &mut String) {
    if paragraph.is_empty() {
        output.push_str("<br>");
    }
    for piece in &paragraph.pieces {
        match piece {
            Piece::Text(text, look) => {
                let closing = open(look, output);
                let is_code = paragraph.kind == Kind::Code;
                escape(text, is_code, output);
                output.push_str(&closing);
            }
            Piece::Picture(picture) => {
                let kind = match &*picture.data {
                    [0xFF, 0xD8, ..] => "jpeg",
                    [b'G', b'I', b'F', ..] => "gif",
                    _ => "png",
                };
                let _ = write!(output, "<img src=\"data:image/{kind};base64,");
                base64::encode(&picture.data, output);
                output.push_str("\" alt=\"");
                escape(&picture.description, true, output);
                output.push('"');
                if let Some((width, height)) = picture.size {
                    let pixels = |points: f32| (points / 0.75).round();
                    let (width, height) = (pixels(width), pixels(height));
                    let _ = write!(output, " width=\"{width}\" height=\"{height}\"");
                }
                output.push('>');
            }
        }
    }
}

/// Открывает метки оформления и возвращает закрывающие.
fn open(look: &Look, output: &mut String) -> String {
    let mut closing = String::new();
    let mut tag = |name: &str, attributes: &str| {
        let _ = write!(output, "<{name}{attributes}>");
        closing.insert_str(0, &format!("</{name}>"));
    };
    if let Some(link) = &look.link {
        let mut attributes = " href=\"".to_owned();
        escape(link, true, &mut attributes);
        attributes.push('"');
        tag("a", &attributes);
    }
    let mut own = String::new();
    if let Some(size) = look.size {
        let _ = write!(own, "font-size:{size}pt;");
    }
    if let Some([red, green, blue]) = look.color {
        let _ = write!(own, "color:#{red:02x}{green:02x}{blue:02x};");
    }
    if let Some([red, green, blue]) = look.background {
        let _ = write!(own, "background-color:#{red:02x}{green:02x}{blue:02x};");
    }
    if let Some(font) = &look.font {
        // Имя из файла не должно закрыть кавычки или свойство.
        let clean = |symbol: &char| symbol.is_alphanumeric() || " -_.".contains(*symbol);
        let font: String = font.chars().filter(clean).collect();
        let _ = write!(own, "font-family:'{font}';");
    }
    if !own.is_empty() {
        let mut attributes = String::new();
        style(&own, &mut attributes);
        tag("span", &attributes);
    }
    for (is_on, name) in [
        (look.bold, "b"),
        (look.italic, "i"),
        (look.underline, "u"),
        (look.strike, "s"),
        (look.code, "code"),
        (look.script == Some(Script::Above), "sup"),
        (look.script == Some(Script::Below), "sub"),
    ] {
        if is_on {
            tag(name, "");
        }
    }
    closing
}

fn escape(text: &str, keeps_lines: bool, output: &mut String) {
    for symbol in text.chars() {
        match symbol {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\u{A0}' => output.push_str("&nbsp;"),
            '\n' if !keeps_lines => output.push_str("<br>"),
            symbol => output.push(symbol),
        }
    }
}

fn write_table(table: &Table, output: &mut String) {
    output.push_str("<table border=\"1\" style=\"border-collapse:collapse\">");
    for row in &table.rows {
        output.push_str("<tr>");
        for cell in row {
            write_cell(cell, output);
        }
        output.push_str("</tr>");
    }
    output.push_str("</table>");
}

fn write_cell(cell: &Cell, output: &mut String) {
    let tag = if cell.is_heading { "th" } else { "td" };
    output.push('<');
    output.push_str(tag);
    for (name, count) in [("colspan", cell.columns), ("rowspan", cell.rows)] {
        if count > 1 {
            let _ = write!(output, " {name}=\"{count}\"");
        }
    }
    let single = match &cell.paragraphs[..] {
        [one] if one.kind == Kind::Plain && one.item.is_none() => Some(one),
        _ => None,
    };
    let mut own = single.map(paragraph_style).unwrap_or_default();
    if let Some([red, green, blue]) = cell.fill {
        let _ = write!(own, "background-color:#{red:02x}{green:02x}{blue:02x};");
    }
    style(&own, output);
    output.push('>');
    match single {
        Some(one) if one.is_empty() => {}
        Some(one) => pieces(one, output),
        None => {
            let mut lists = Lists::default();
            for paragraph in &cell.paragraphs {
                match paragraph.item {
                    Some(item) => lists.item(item, output),
                    None => lists.close(0, output),
                }
                block_text(paragraph, output);
            }
            lists.close(0, output);
        }
    }
    let _ = write!(output, "</{tag}>");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph(text: &str, look: Look) -> Paragraph {
        let mut paragraph = Paragraph::default();
        paragraph.push(text, &look);
        paragraph
    }

    #[test]
    fn written_page_is_read_back() {
        let bold = Look {
            bold: true,
            size: Some(14.0),
            color: Some([200, 0, 0]),
            font: Some("Arial".into()),
            link: Some("https://example.com/?a=1&b=2".into()),
            ..Look::default()
        };
        let item = |level, is_numbered, text: &str| Paragraph {
            item: Some(Item { level, is_numbered }),
            ..paragraph(text, Look::default())
        };
        let cell = |text: &str, columns| Cell {
            paragraphs: vec![paragraph(text, Look::default())],
            columns,
            fill: Some([1, 2, 3]),
            ..Cell::default()
        };
        let table = Table {
            rows: vec![vec![cell("а < б", 2)], vec![cell("в\nг", 1), cell("", 1)]],
        };
        let excerpt = Excerpt {
            blocks: vec![
                Block::Paragraph(Paragraph {
                    align: Some(Align::Center),
                    ..paragraph("Текст  с пробелами", bold)
                }),
                Block::Paragraph(item(0, false, "один")),
                Block::Paragraph(item(1, true, "два")),
                Block::Paragraph(item(0, false, "три")),
                Block::Paragraph(Paragraph::default()),
                Block::Table(table),
            ],
        };
        assert_eq!(crate::read(&write(&excerpt)), excerpt);
    }
}
