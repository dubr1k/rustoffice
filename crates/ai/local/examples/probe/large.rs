//! Запрос к выделению в крупном документе. Контрольная метка вне выделения
//! должна пережить запись, но не должна оказаться в запросе к модели.

use ro_ai_context::{Context, ContextError, Pages};
use ro_ai_proposals::prompt;
use ro_commands::items;
use ro_documents::{DocumentKind, OpenDocument};
use serde_json::json;

use super::{RU, samples};

const OUTSIDE: &str = "OUTSIDE_selection_9481";

pub(super) fn extend(document: &mut OpenDocument, scope: &[String], instruction: &str) {
    let context = Context::of(document, scope.to_vec()).unwrap();
    let line = format!("{OUTSIDE} контрольная строка за границей выделения. ");
    match document.kind() {
        DocumentKind::Writer => {
            let text = vec![line.repeat(5); 2000].join("\n");
            samples::change(
                document,
                json!([{"op":"insert_after","at":scope[0],"text":text}]),
            );
        }
        DocumentKind::Sheets => {
            let rows: Vec<_> = (0..10000).map(|i| json!([line, i])).collect();
            let sheet = scope[0].split_once('!').unwrap().0;
            samples::change(
                document,
                json!([{"op":"set_cells","at":format!("{sheet}!A5"),"values":rows}]),
            );
        }
        DocumentKind::Slides => {
            let slides: Vec<_> = (1..=100)
                .map(|i| {
                    json!({
                        "op":"add_slide","title":format!("Раздел {i}"),"text":line.repeat(5)
                    })
                })
                .collect();
            samples::change(document, json!(slides));
        }
        DocumentKind::Markdown => {
            let mut source = document.write().unwrap();
            let tail = format!("{line}\n").repeat(50000);
            source.extend_from_slice(tail.as_bytes());
            *document = OpenDocument::open(source, &samples::options()).unwrap();
            assert_eq!(
                Context::of(document, vec!["1:50000".into()]),
                Err(ContextError::TooLarge)
            );
        }
        DocumentKind::Pdf => {
            *document = samples::scanned(pages());
            let selected = Pages::of(document).unwrap().choose("Оплата");
            assert_eq!(selected.total, 301);
            assert_eq!(selected.scope(), scope);
        }
        DocumentKind::Latex => unreachable!("выборка охватывает пять редакторов"),
    }
    let all = items(document, None, RU).unwrap();
    assert!(all.iter().any(|item| item.text.contains(OUTSIDE)));
    let large = Context::of(document, scope.to_vec()).unwrap();
    assert_eq!(
        prompt(&large, instruction, RU),
        prompt(&context, instruction, RU)
    );
    println!(
        "объектов {}, знаков в выделении {}",
        all.len(),
        large.size()
    );
}

fn pages() -> Vec<u8> {
    let kids: String = (6..306).map(|id| format!(" {id} 0 R")).collect();
    let tree = format!("<</Type/Pages/Count 301/Kids[3 0 R{kids}]>>");
    let text = format!("BT /F 6 Tf 10 390 Td ({}) Tj ET", OUTSIDE.repeat(6));
    let stream = format!("<</Length {}>>\nstream\n{text}\nendstream", text.len());
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>",
        &tree,
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<<>>>>",
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        &stream,
    ];
    objects.resize(305, "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 400]/Resources<</Font<</F 4 0 R>>>>/Contents 5 0 R>>");
    samples::assemble(&objects)
}

#[test]
fn large_selections_stay_local_until_the_user_chooses_a_fragment() {
    for (name, mut document, scope, instruction) in samples::samples() {
        println!("{name}");
        extend(&mut document, &scope, instruction);
    }
}
