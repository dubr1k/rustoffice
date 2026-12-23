use std::fs;
use std::path::Path;

use ro_i18n::Language;
use serde_json::json;

use crate::{Outcome, Run, Sample};

pub fn a01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "A01.docm")?;
    let mut sample = Sample::open(folder, "A01.docm")?;
    let traits = source.document.traits();
    check.holds("макропроект замечен", traits.has_macros);
    check.equal(
        "внешняя ссылка названа",
        traits.external_targets,
        vec!["http://example.invalid/report".to_owned()],
    );
    sample.apply(json!([{"op": "set_text", "at": "p1", "text": "Просмотрено"}]))?;
    let copy = sample.saved()?;
    let changes = copy.changes_from(&source)?;
    check.equal(
        "макропроект и связи перенесены без изменений",
        changes.changed,
        vec!["word/document.xml".to_owned()],
    );
    let main = copy.part("word/document.xml")?;
    check.holds(
        "поле с внешним файлом не выполнено",
        main.contains("Прежний текст"),
    );
    check
        .skipped
        .push("системные вызовы: отдельный прогон под strace");
    Ok(Run {
        outcome: check,
        copies: Vec::new(),
    })
}

pub fn r01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let bytes = fs::read(folder.join("R01.docx")).map_err(|error| error.to_string())?;
    for language in Language::ALL {
        let error = Sample::from_bytes("R01.docx", bytes.clone(), language).err();
        let error = error.unwrap_or_default();
        let expected = language.pick("повреждён", "damaged");
        check.holds(
            &format!("причина отказа видна ({})", language.tag()),
            error.contains(expected),
        );
    }
    check
        .skipped
        .push("обрыв записи и нехватка места: тесты хранилища");
    Ok(Run {
        outcome: check,
        copies: Vec::new(),
    })
}
