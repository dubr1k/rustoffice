//! Таблицы веб-страницы значениями: их читает запрос Power Query. Сценарии не
//! выполняются, поэтому таблица, которую строит сама страница, не видна.

use super::charset;
use crate::read::tree::{self, Node};

/// Больше ячеек одна страница не отдаёт.
const MAX_CELLS: usize = 2_000_000;
/// Шире объединение ячеек не бывает.
const MAX_SPAN: usize = 1_000;
/// Глубже вложенная страница обычным сайтом не бывает.
const MAX_DEPTH: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageTable {
    pub caption: String,
    pub id: String,
    pub class: String,
    /// Строки одной ширины. Объединённая ячейка повторяется на всех местах.
    pub rows: Vec<Vec<String>>,
    /// Первая строка состоит из заголовков.
    pub has_header: bool,
}

/// Таблицы страницы по порядку. Вложенная идёт после внешней.
pub fn page_tables(bytes: &[u8]) -> Vec<PageTable> {
    let text = charset(bytes).decode(bytes).0;
    let nodes = tree::parse(&text);
    let mut output = Vec::new();
    let mut left = MAX_CELLS;
    let mut stack = vec![0];
    while let Some(id) = stack.pop() {
        if nodes[id].tag() == "table" {
            let own = table(&nodes, id, &mut left);
            if !own.rows.is_empty() {
                output.push(own);
            }
        }
        stack.extend(nodes[id].children.iter().rev());
    }
    output
}

/// Строки самой таблицы без вложенных.
fn lines(nodes: &[Node], table: usize) -> Vec<usize> {
    let mut output = Vec::new();
    for child in &nodes[table].children {
        match nodes[*child].tag() {
            "tr" => output.push(*child),
            "thead" | "tbody" | "tfoot" => {
                let rows = nodes[*child].children.iter();
                output.extend(rows.filter(|own| nodes[**own].tag() == "tr"));
            }
            _ => {}
        }
    }
    output
}

fn table(nodes: &[Node], id: usize, left: &mut usize) -> PageTable {
    let attribute = |name| nodes[id].attribute(name).unwrap_or_default().to_owned();
    let caption = nodes[id].children.iter();
    let caption = caption.copied().find(|own| nodes[*own].tag() == "caption");
    let mut output = PageTable {
        caption: caption.map_or_else(String::new, |own| content(nodes, own)),
        id: attribute("id"),
        class: attribute("class"),
        ..PageTable::default()
    };
    let lines = lines(nodes, id);
    // Ячейки, которые тянутся сверху: сколько строк ещё и какой текст.
    let mut above: Vec<Option<(usize, String)>> = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        let mut row: Vec<String> = Vec::new();
        let mut is_header = true;
        let hang = |row: &mut Vec<String>, above: &mut Vec<Option<(usize, String)>>| {
            while let Some(Some((rest, text))) = above.get_mut(row.len()) {
                row.push(text.clone());
                *rest -= 1;
                if *rest == 0 {
                    above[row.len() - 1] = None;
                }
            }
        };
        for cell in &nodes[*line].children {
            let node = &nodes[*cell];
            if !matches!(node.tag(), "td" | "th") {
                continue;
            }
            hang(&mut row, &mut above);
            is_header &= node.tag() == "th";
            let span = |name| {
                let own = node.attribute(name).and_then(|own| own.trim().parse().ok());
                own.unwrap_or(1usize).clamp(1, MAX_SPAN)
            };
            let text = content(nodes, *cell);
            // Ноль строк означает «до конца таблицы».
            let down = match node.attribute("rowspan").map(str::trim) {
                Some("0") => MAX_SPAN,
                _ => span("rowspan"),
            };
            let down = down.min(lines.len() - number);
            for _ in 0..span("colspan") {
                if *left == 0 {
                    return output;
                }
                *left -= 1;
                let at = row.len();
                row.push(text.clone());
                if down > 1 {
                    above.resize(above.len().max(at + 1), None);
                    above[at] = Some((down - 1, text.clone()));
                }
            }
        }
        hang(&mut row, &mut above);
        if row.is_empty() {
            continue;
        }
        if output.rows.is_empty() {
            output.has_header = is_header && lines.len() > 1;
        }
        output.rows.push(row);
    }
    let width = output.rows.iter().map(Vec::len).max().unwrap_or(0);
    for row in &mut output.rows {
        row.resize(width, String::new());
    }
    output
}

/// Текст узла: пробелы подряд сжаты, `<br>` начинает строку.
pub(super) fn content(nodes: &[Node], id: usize) -> String {
    let mut output = String::new();
    let mut stack: Vec<(usize, usize)> = vec![(id, 0)];
    while let Some((id, depth)) = stack.pop() {
        let node = &nodes[id];
        match node.tag() {
            "script" | "style" | "template" => continue,
            "br" => output.push('\u{1}'),
            "p" | "div" | "li" if !output.is_empty() => output.push('\u{1}'),
            _ => {}
        }
        if node.is_text() {
            output.push_str(&node.text);
        }
        if depth < MAX_DEPTH {
            stack.extend(node.children.iter().rev().map(|own| (*own, depth + 1)));
        }
    }
    let lines = output.split('\u{1}').map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.join(" ")
    });
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_headers_and_nested_tables_are_read() {
        let page = "<html><body><p>Курсы</p><table id=a class='x y'><caption> На\n сегодня </caption>\
            <thead><tr><th>Валюта<th>Курс</tr></thead><tbody>\
            <tr><td rowspan=2>USD</td><td>80,5<script>1</script></td></tr>\
            <tr><td>81<br>вечером</td></tr><tr><td colspan=2><table><tr><td>внутри</table></td></tr>\
            </table></body></html>";
        let found = page_tables(page.as_bytes());
        assert_eq!(found.len(), 2);
        let own = &found[0];
        assert_eq!((own.caption.as_str(), own.id.as_str()), ("На сегодня", "a"));
        assert!(own.has_header && !found[1].has_header);
        let rows: Vec<String> = own.rows.iter().map(|row| row.join("|")).collect();
        assert_eq!(
            rows,
            [
                "Валюта|Курс",
                "USD|80,5",
                "USD|81\nвечером",
                "внутри|внутри"
            ]
        );
        assert_eq!(found[1].rows, [["внутри"]]);
    }

    #[test]
    fn broken_and_huge_pages_stay_within_limits() {
        for page in [
            "",
            "<table>",
            "<table><tr><td rowspan=0 colspan=99999999>x<tr><td>",
            "<td>",
        ] {
            let found = page_tables(page.as_bytes());
            assert!(found.iter().all(|own| own.rows[0].len() <= MAX_SPAN + 1));
        }
        let deep = "<div>".repeat(5_000) + "<table><tr><td>дно";
        page_tables(deep.as_bytes());
    }
}
