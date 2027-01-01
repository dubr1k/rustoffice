//! Длинное выделение из середины Markdown. В ответе на вопрос нужны
//! только факты из выбранных строк и ссылки на каждую из них.
use std::fmt::Write;
use std::thread;
use std::time::{Duration, Instant};

use ro_ai_context::{Context, ContextError, Prompt, Provider, ProviderError};
use ro_ai_proposals::{Mention, Proposal, prompt};
use ro_documents::OpenDocument;
use ro_tasks::Cancel;

use super::{RU, samples};

const FIRST: usize = 25_001;
const ROWS: usize = 20;
const OUTSIDE: &str = "OUTSIDE_selection_3380";
const QUESTION: &str = "Какие поставки запланированы? Для каждой из 20 поставок в исходном порядке выпиши целиком первое предложение строки, начиная со слова Поставка и заканчивая точкой после слова рублей. Не меняй ни одного числа. После каждого предложения укажи адрес его строки в квадратных скобках. Каждую поставку начни с новой строки. Без вступления, вывода, нумерации списка или правок документа.";

fn records() -> Vec<String> {
    (0..ROWS)
        .map(|i| {
            let code = 1000 + (i * 736 + 229) % 8901;
            let day = (i * 7 + 4) % 28 + 1;
            let count = (i * 193 + 25) % 390 + 10;
            let price = 100 + (i * 29 + 10) % 360;
            format!(
                "Поставка {code} от {day:02}.03.2027, количество {count} шт., цена {price} рублей."
            )
        })
        .collect()
}

fn sample() -> (OpenDocument, Context, Prompt) {
    let edge = format!("{OUTSIDE} не относится к выбранному разделу.\n").repeat(FIRST - 1);
    let mut source = edge.clone();
    let note = " Склад проверяет упаковку при приёмке, передаёт документы в архив и подтверждает поступление товара.".repeat(12);
    for record in records() {
        writeln!(source, "{record}{note}").unwrap();
    }
    source.push_str(&edge);
    let document = OpenDocument::open(source.as_bytes(), &samples::options()).unwrap();
    assert_eq!(
        Context::of(&document, vec!["1:50000".into()]),
        Err(ContextError::TooLarge)
    );
    let context = Context::of(&document, vec![format!("{FIRST}:{}", FIRST + ROWS - 1)]).unwrap();
    assert_eq!(context.parts.len(), ROWS);
    assert!(context.size() > 24_000);
    let request = prompt(&context, QUESTION, RU);
    assert!(!request.user.contains(OUTSIDE));
    (document, context, request)
}

fn check(proposal: &Proposal) -> Result<(), String> {
    if !proposal.suggestions.is_empty() || proposal.answer.contains(OUTSIDE) {
        return Err("вместе с ответом получены правки или текст за пределами выделения".into());
    }
    let expected = records();
    let mut accurate = 0;
    for (i, (line, record)) in proposal.cited.lines.iter().zip(&expected).enumerate() {
        let text: String = line
            .iter()
            .filter_map(|m| match m {
                Mention::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let places: Vec<_> = line
            .iter()
            .filter_map(|m| match m {
                Mention::Place { at, .. } => Some(at.as_str()),
                _ => None,
            })
            .collect();
        if text.trim() == record && places == [(FIRST + i).to_string()] {
            accurate += 1;
        }
    }
    println!(
        "ответ, знаков {}, строк {}, точных записей со ссылками {accurate}/{ROWS}",
        proposal.answer.chars().count(),
        proposal.cited.lines.len()
    );
    if accurate != ROWS || proposal.cited.lines.len() != ROWS {
        return Err("нарушен порядок, текст, число записей или адреса ссылок".into());
    }
    Ok(())
}

pub(super) fn run(service: &impl Provider) -> Result<(), String> {
    let (document, context, request) = sample();
    let original = document.write().map_err(|e| e.to_string())?;
    let revision = document.revision();
    println!(
        "Markdown, строк {}, выделено {} знаков, с адресами {}",
        (FIRST - 1) * 2 + ROWS,
        context.size(),
        context.text().chars().count()
    );
    // Отмена во время работы службы. Следующий запрос должен сработать
    // на новом соединении, а старый ответ не должен попасть в просмотр.
    let cancel = Cancel::new();
    let elapsed = thread::scope(|scope| {
        let job = scope.spawn(|| service.ask(&request, &cancel));
        thread::sleep(Duration::from_secs(1));
        if job.is_finished() {
            return Err("запрос завершён до нажатия отмены".to_owned());
        }
        let started = Instant::now();
        cancel.cancel();
        if job.join().map_err(|_| "сбой фонового запроса")? != Err(ProviderError::Cancelled)
        {
            return Err("запрос не был отменён".into());
        }
        Ok(started.elapsed())
    })?;
    println!(
        "отмена через 1 с, ожидание после отмены {} мс",
        elapsed.as_millis()
    );
    if elapsed > Duration::from_secs(5) {
        return Err("служба не освободила запрос за пять секунд".into());
    }
    let started = Instant::now();
    let reply = service
        .ask(&request, &Cancel::new())
        .map_err(|e| e.to_string())?;
    println!(
        "повторный запрос за {:.2} с",
        started.elapsed().as_secs_f32()
    );
    let proposal = Proposal::read(&document, &context, &reply, RU).map_err(|e| e.to_string())?;
    if document.revision() != revision || document.write().map_err(|e| e.to_string())? != original {
        return Err("вопрос или отмена изменили документ".into());
    }
    check(&proposal)
}

#[test]
fn verify_long_answer_rejects_repeated_numbers_and_wrong_citations() {
    let (document, context, _) = sample();
    let lines: Vec<_> = records()
        .iter()
        .enumerate()
        .map(|(i, fact)| format!("{fact} [{}]", FIRST + i))
        .collect();
    let reply = serde_json::json!({"answer":lines.join("\n"),"edits":[]});
    let parse = |text: &str| Proposal::read(&document, &context, text, RU).unwrap();
    let text = reply.to_string();
    check(&parse(&text)).unwrap();
    assert!(check(&parse(&text.replace("[25019]", "[25001]"))).is_err());
    assert!(check(&parse(&text.replace(&records()[1], &records()[0]))).is_err());
}
