//! Круговая диаграмма.

use super::MAX_PARTS;
use super::label::clean;
use crate::Pie;

pub fn parse(head: &str, lines: &[String]) -> Option<Pie> {
    let mut pie = Pie::default();
    let head = head.trim();
    let head = match head.strip_prefix("showData") {
        Some(rest) => {
            pie.shows_values = true;
            rest.trim()
        }
        None => head,
    };
    let own = (!head.is_empty()).then_some(head);
    for line in own.into_iter().chain(lines.iter().map(String::as_str)) {
        if line == "showData" {
            pie.shows_values = true;
        } else if let Some(title) = line.strip_prefix("title") {
            pie.title = clean(title);
        } else if !line.starts_with("acc") {
            let (name, value) = line.rsplit_once(':')?;
            let value: f64 = value.trim().parse().ok()?;
            let is_part = value.is_finite() && value >= 0.0;
            is_part.then(|| pie.parts.push((clean(name), value)))?;
        }
    }
    let total: f64 = pie.parts.iter().map(|(_, value)| value).sum();
    let is_whole = total > 0.0 && total.is_finite() && pie.parts.len() <= MAX_PARTS;
    is_whole.then_some(pie)
}
