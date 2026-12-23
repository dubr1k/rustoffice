use std::path::Path;

use serde_json::json;

use crate::{Outcome, Run, Sample};

pub fn m01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "M01.md")?;
    let mut sample = Sample::open(folder, "M01.md")?;
    sample.apply(json!([{"op": "replace_text", "find": "Июнь", "with": "Июль"}]))?;
    let copy = sample.saved()?;
    let text = |sample: &Sample| String::from_utf8_lossy(&sample.bytes).into_owned();
    check.equal(
        "остальные байты прежние",
        text(&copy),
        text(&source).replace("Июнь", "Июль"),
    );
    let outline = |sample: &Sample| -> Result<Vec<String>, String> {
        Ok(sample
            .items(None)?
            .into_iter()
            .map(|item| item.kind.into_owned())
            .collect())
    };
    check.equal(
        "строение документа прежнее",
        outline(&copy)?,
        outline(&source)?,
    );
    sample.document.undo();
    check.equal(
        "отмена возвращает файл",
        &*sample.saved()?.bytes,
        &*source.bytes,
    );
    Ok(Run {
        outcome: check,
        copies: Vec::new(),
    })
}
