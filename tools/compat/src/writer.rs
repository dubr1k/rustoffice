use std::path::Path;

use serde_json::{Value, json};

use crate::{Outcome, Run, Sample};

const MAIN: &str = "word/document.xml";

pub fn w01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "W01.docx")?;
    let mut sample = Sample::open(folder, "W01.docx")?;
    check.equal(
        "без правок файл тот же",
        &*sample.saved()?.bytes,
        &*source.bytes,
    );
    sample.apply(json!([{"op": "replace_text", "find": "Июнь", "with": "Июль"}]))?;
    let copy = sample.saved()?;
    check.equal(
        "новый заголовок",
        copy.text("p1")?,
        "Отчёт за Июль 2026".to_owned(),
    );
    check.equal(
        "изменена одна часть",
        copy.changes_from(&source)?.changed,
        vec![MAIN.to_owned()],
    );
    check.equal(
        "изменён один фрагмент: стили, рисунок, сноска и комментарий на месте",
        copy.part(MAIN)?,
        source.part(MAIN)?.replace("Июнь", "Июль"),
    );
    sample.document.undo();
    check.equal(
        "отмена возвращает файл",
        &*sample.saved()?.bytes,
        &*source.bytes,
    );
    Ok(Run {
        outcome: check,
        copies: vec![copy],
    })
}

pub fn w02(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "W02.docx")?;
    let mut sample = Sample::open(folder, "W02.docx")?;
    let revisions = |sample: &Sample| -> Result<Vec<Value>, String> {
        let found = sample.detail("p3", "revisions")?;
        Ok(found
            .and_then(|list| list.as_array().cloned())
            .unwrap_or_default())
    };
    let authors = |list: &[Value]| -> Vec<String> {
        let names = list.iter().filter_map(|mark| mark["author"].as_str());
        names.map(str::to_owned).collect()
    };
    let found = revisions(&source)?;
    check.equal(
        "правки двух авторов",
        authors(&found),
        vec!["Анна".to_owned(), "Борис".to_owned()],
    );
    let first = found.first().map(|mark| mark["id"].clone());
    sample.apply(json!([{"op": "resolve_revision", "id": first, "accept": true}]))?;
    let copy = sample.saved()?;
    let (before, after) = (source.part(MAIN)?, copy.part(MAIN)?);
    check.equal(
        "вторая правка осталась",
        authors(&revisions(&copy)?),
        vec!["Борис".to_owned()],
    );
    check.holds("правка Бориса цела", after.contains("w:author=\"Борис\""));
    check.holds(
        "удаление Анны принято",
        !after.contains("w:author=\"Анна\""),
    );
    let math = |text: &str| -> Option<String> {
        let (_, rest) = text.split_once("<m:oMath>")?;
        Some(rest.split_once("</m:oMath>")?.0.to_owned())
    };
    check.equal("формула прежняя", math(&after), math(&before));
    check.holds(
        "незнакомые атрибут и элемент сохранены",
        after.contains("x:note=\"1\"") && after.contains("<x:mark x:value=\"сохранить\"/>"),
    );
    // Формула правится отдельно: остальной текст части остаётся прежним.
    let mut sample = Sample::open(folder, "W02.docx")?;
    check.equal(
        "формула читается записью LaTeX",
        sample.detail("p2", "equations")?,
        Some(json!([{"latex": r"\frac{a_1}{b+c}"}])),
    );
    let edit = json!([{"op": "set_equation", "at": "p2", "latex": r"\frac{a_1^2}{b+c}"}]);
    sample.apply(edit)?;
    let changed = sample.saved()?;
    check.equal(
        "уравнение исправлено и читается снова",
        changed.detail("p2", "equations")?,
        Some(json!([{"latex": r"\frac{a_1^2}{b+c}"}])),
    );
    let script = |name: &str, upper: &str| {
        format!(
            "<m:{name}><m:e><m:r><m:t>a</m:t></m:r></m:e><m:sub><m:r><m:t>1</m:t></m:r></m:sub>{upper}</m:{name}>"
        )
    };
    let upper = "<m:sup><m:r><m:t>2</m:t></m:r></m:sup>";
    check.equal(
        "изменена только формула",
        changed.part(MAIN)?,
        before.replace(&script("sSub", ""), &script("sSubSup", upper)),
    );
    sample.document.undo();
    check.equal(
        "отмена возвращает файл",
        &*sample.saved()?.bytes,
        &*source.bytes,
    );
    Ok(Run {
        outcome: check,
        copies: vec![copy, changed],
    })
}
