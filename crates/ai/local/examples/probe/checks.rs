//! Измеримые признаки результата пяти синтетических заданий.

use ro_ai_proposals::Proposal;
use ro_commands::Item;
use ro_documents::DocumentKind;
use ro_text::count_words;

/// Смотрим на предложенные замены независимо от пояснений модели.
pub(super) fn answer(proposal: &Proposal) -> Result<(), String> {
    let changes: Vec<_> = proposal
        .suggestions
        .iter()
        .flat_map(|s| &s.changes)
        .collect();
    if proposal.context.kind == DocumentKind::Sheets {
        if changes.len() != 2
            || !["!D2", "!D3"].iter().all(|at| {
                changes
                    .iter()
                    .any(|c| c.at.ends_with(at) && c.before.is_empty())
            })
        {
            return Err("нужны правки только двух пустых ячеек D2 и D3".into());
        }
        return Ok(());
    }
    let [change] = changes.as_slice() else {
        return Err("ожидалась одна замена".into());
    };
    let text = &change.after;
    match proposal.context.kind {
        DocumentKind::Writer => {
            let mut numbers: Vec<_> = text
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .collect();
            numbers.sort_unstable();
            if numbers != ["4", "50"] || count_words(text) >= count_words(&change.before) {
                return Err("нужен более короткий текст с исходными числами".into());
            }
        }
        DocumentKind::Slides => {
            let words = count_words(text);
            if !(3..=6).contains(&words) {
                return Err(format!("в заголовке {words} слов, ожидалось от 3 до 6"));
            }
        }
        DocumentKind::Markdown if text.to_lowercase().replace('ё', "е") != "# отчет за март" =>
        {
            return Err("нужно исправить опечатку и сохранить заголовок Markdown".into());
        }
        DocumentKind::Pdf
            if change.before != "сч3ту" || !matches!(text.as_str(), "счёту" | "счету") =>
        {
            return Err("нужно исправить только слово с ошибкой OCR".into());
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn sums(items: &[Item]) -> Result<(), String> {
    for (at, sum) in [("!D2", 50.0), ("!D3", 30.0)] {
        if !items.iter().any(|item| {
            item.at.ends_with(at)
                && item.details.contains_key("formula")
                && item
                    .details
                    .get("value_source")
                    .is_some_and(|s| s == "computed")
                && item.details.get("value").and_then(|v| v.as_f64()) == Some(sum)
        }) {
            return Err(format!("в {at} формула должна дать {sum}"));
        }
    }
    Ok(())
}
