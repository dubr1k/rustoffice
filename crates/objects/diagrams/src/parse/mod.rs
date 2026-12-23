//! Разбор записи Mermaid.

mod flow;
mod label;
mod pie;
mod scan;
mod sequence;
mod state;

use crate::Diagram;

/// Более длинная запись не рисуется.
const MAX_LENGTH: usize = 64 << 10;
/// Больше узлов, связей или сообщений на экране не прочитать.
pub(crate) const MAX_PARTS: usize = 400;

/// Диаграмма из записи Mermaid. `None` — вид не поддержан или запись с ошибкой.
pub fn parse(source: &str) -> Option<Diagram> {
    if source.len() > MAX_LENGTH {
        return None;
    }
    let lines = statements(source);
    let (head, body) = lines.split_first()?;
    let mut words = head.split_whitespace();
    let name = words.next()?.trim_end_matches(':');
    match name {
        "graph" | "flowchart" | "flowchart-elk" => {
            flow::parse(words.next(), body).map(Diagram::Flow)
        }
        "stateDiagram" | "stateDiagram-v2" => state::parse(body).map(Diagram::Flow),
        "sequenceDiagram" => sequence::parse(body).map(Diagram::Sequence),
        "pie" => {
            let rest = head.trim_start().strip_prefix("pie")?;
            pie::parse(rest, body).map(Diagram::Pie)
        }
        _ => None,
    }
}

/// Строки записи без настроек, пояснений и пустых строк. Подпись в кавычках
/// может занимать несколько строк.
fn statements(source: &str) -> Vec<String> {
    let mut lines = source.lines().peekable();
    while lines.next_if(|line| line.trim().is_empty()).is_some() {}
    // Заголовок YAML задаёт оформление, на смысл схемы он не влияет.
    if lines.next_if(|line| line.trim() == "---").is_some() {
        lines.by_ref().find(|line| line.trim() == "---");
    }
    let mut output: Vec<String> = Vec::new();
    let mut is_quoted = false;
    let mut is_setting = false;
    for line in lines {
        let line = line.trim();
        if is_setting || line.starts_with("%%{") && !is_quoted {
            is_setting = !line.contains("}%%");
            continue;
        }
        if !is_quoted && (line.is_empty() || line.starts_with("%%")) {
            continue;
        }
        let is_odd = line.matches('"').count() % 2 == 1;
        match output.last_mut().filter(|_| is_quoted) {
            Some(last) => {
                last.push('\n');
                last.push_str(line);
            }
            None => output.push(line.to_owned()),
        }
        is_quoted ^= is_odd;
    }
    output
}
