//! Проверка пути от решения пользователя до открытия изменённой копии.

use super::{RU, checks, samples};
use ro_ai_proposals::Proposal;
use ro_commands::{Item, items};
use ro_documents::{DocumentKind, OpenDocument};

fn content(document: &OpenDocument) -> Result<Vec<Item>, String> {
    items(document, None, RU).map_err(|e| e.to_string())
}

pub(super) fn cycle(
    document: &mut OpenDocument,
    proposal: &Proposal,
    original: &[u8],
) -> Result<(), String> {
    let before = content(document)?;
    if document.write().map_err(|e| e.to_string())? != original {
        return Err("предварительный просмотр изменил документ".into());
    }
    // В образце OCR исправление с предупреждением необходимо выбрать
    // явно. Сначала сверяем каждую замену с заданием синтетического теста.
    checks::answer(proposal)?;
    let mut reviewed = proposal.clone();
    for suggestion in &mut reviewed.suggestions {
        suggestion.is_accepted = true;
    }
    let count = reviewed.apply(document, RU).map_err(|e| e.to_string())?;
    let after = content(document)?;
    if document.kind() == DocumentKind::Sheets {
        checks::sums(&after)?;
    }
    if count != proposal.suggestions.len() || before == after {
        return Err("проверяемых изменений нет или применена только часть".into());
    }
    if !document.undo()
        || content(document)? != before
        || document.write().map_err(|e| e.to_string())? != original
    {
        return Err("одна отмена не восстановила исходный документ".into());
    }
    if !document.redo() || content(document)? != after {
        return Err("повтор не вернул предложенную правку".into());
    }
    let bytes = document.write().map_err(|e| e.to_string())?;
    let reopened = OpenDocument::open(bytes, &samples::options()).map_err(|e| e.to_string())?;
    // Адреса и источник расчёта могут измениться при записи нового файла.
    let actual = content(&reopened)?;
    if let OpenDocument::Pdf(pdf) = document {
        let expected = pdf.session.model().pages[0].ocr[0].text();
        if let OpenDocument::Pdf(copy) = &reopened
            && actual == after
            && copy.session.model().pages[0].plain_text() == expected
        {
            return Ok(());
        }
        return Err("в PDF не сохранилась исправленная строка распознавания".into());
    }
    fn fields(item: &Item) -> (&str, &str, Option<&serde_json::Value>) {
        (&*item.kind, item.text.as_str(), item.details.get("formula"))
    }
    if reopened.kind() != document.kind() || !actual.iter().map(fields).eq(after.iter().map(fields))
    {
        return Err("при повторном открытии отличаются объекты, текст или формулы".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_ai_context::Context;
    use serde_json::json;

    #[test]
    fn count_the_actual_title_including_prepositions_and_conjunctions() {
        let (_, document, scope, _) = samples::samples()
            .into_iter()
            .find(|(_, d, _, _)| d.kind() == DocumentKind::Slides)
            .unwrap();
        let body = json!({"answer":"Пять слов","edits":[{"op":"set_text","at":scope[0],
            "text":"Итоги продаж бумаги и ручек за март"}]});
        let context = Context::of(&document, scope).unwrap();
        let proposal = Proposal::read(&document, &context, &body.to_string(), RU).unwrap();
        assert!(checks::answer(&proposal).unwrap_err().contains("7 слов"));
    }

    #[test]
    fn verify_all_synthetic_samples_without_a_service() {
        for (_, mut document, scope, _) in samples::samples() {
            let original = document.write().unwrap();
            let edit = match document.kind() {
                DocumentKind::Latex => unreachable!("выборка охватывает пять редакторов"),
                DocumentKind::Sheets => {
                    json!({"op":"set_cells","at":"D2","values":[["=B2*C2"],["=B3*C3"]]})
                }
                DocumentKind::Pdf => json!({"op":"set_text","at":"1/w3","text":"счёту"}),
                DocumentKind::Writer => {
                    json!({"op":"set_text","at":scope[0],"text":"Продано 4 единицы за 50 рублей."})
                }
                DocumentKind::Markdown => {
                    json!({"op":"set_text","at":scope[0],"text":"# Отчёт за март"})
                }
                DocumentKind::Slides => {
                    json!({"op":"set_text","at":scope[0],"text":"Продажи бумаги и ручек в марте"})
                }
            };
            let context = Context::of(&document, scope).unwrap();
            let body = json!({"answer":"","edits":[edit]});
            let proposal = Proposal::read(&document, &context, &body.to_string(), RU).unwrap();
            checks::answer(&proposal).unwrap();
            cycle(&mut document, &proposal, &original).unwrap();
        }
    }
}
