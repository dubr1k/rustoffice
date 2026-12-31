use std::path::Path;

use ro_i18n::Language;
use serde_json::json;

use crate::{Outcome, Run, Sample};

fn number(sample: &Sample, at: &str) -> Result<Option<f64>, String> {
    Ok(sample.detail(at, "value")?.and_then(|value| value.as_f64()))
}

/// Состояние расчёта ячейки: значение из файла или результат вычисления.
fn state(sample: &Sample, at: &str) -> Result<String, String> {
    let state = sample.detail(at, "calculation_state")?;
    Ok(state
        .and_then(|state| state.as_str().map(str::to_owned))
        .unwrap_or_default())
}

fn one(outcome: Outcome, copy: Sample) -> Run {
    Run {
        outcome,
        copies: vec![copy],
    }
}

pub fn x01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "X01.xlsx")?;
    let mut sample = Sample::open(folder, "X01.xlsx")?;
    check.equal("до правки", source.text("Итоги!B1")?, "37,5".to_owned());
    sample.apply(json!([{"op": "set_cells", "at": "Данные!A2", "values": [[4]]}]))?;
    let copy = sample.check_history(&mut check)?;
    check.equal("после правки", number(&copy, "Итоги!B1")?, Some(50.0));
    check.equal("зависимая формула", number(&copy, "Итоги!B2")?, Some(60.0));
    check.equal(
        "формула прежняя",
        copy.detail("Итоги!B1", "formula")?,
        source.detail("Итоги!B1", "formula")?,
    );
    let chart = copy.part("xl/charts/chart1.xml")?;
    check.holds(
        "диапазон серии прежний",
        chart.contains("<c:f>Итоги!$B$1</c:f>"),
    );
    Ok(one(check, copy))
}

pub fn x02(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let mut sample = Sample::open(folder, "X02.xlsx")?;
    sample.apply(json!([
        {"op": "fill", "from": "'Исходный лист'!B2", "to": "'Исходный лист'!D4"},
    ]))?;
    let copy = sample.saved()?;
    let formula = |sample: &Sample, at: &str| sample.detail(at, "formula");
    check.equal(
        "ссылки сдвинуты",
        formula(&copy, "'Исходный лист'!D4")?,
        Some(json!("=$A4*D$1")),
    );
    check.equal("другой лист", number(&copy, "Сводка!A1")?, Some(21.0));
    let english = Sample::from_bytes("X02.xlsx", copy.bytes.to_vec(), Language::English)?;
    check.equal(
        "значение в другой локали",
        number(&english, "'Исходный лист'!C3")?,
        number(&copy, "'Исходный лист'!C3")?,
    );
    let mut sample = copy;
    sample.apply(json!([
        {"op": "insert_rows", "at": "'Исходный лист'!3:3"},
        {"op": "rename_sheet", "at": "Исходный лист", "name": "Данные 2027"},
    ]))?;
    let copy = sample.saved()?;
    check.equal(
        "формула после вставки строки",
        formula(&copy, "'Данные 2027'!D5")?,
        Some(json!("=$A5*D$1")),
    );
    check.equal(
        "формула другого листа",
        formula(&copy, "Сводка!A1")?,
        Some(json!("='Данные 2027'!B2+1")),
    );
    check.equal("итог прежний", number(&copy, "Сводка!A1")?, Some(21.0));
    let book = copy.part("xl/workbook.xml")?;
    check.holds(
        "имя следует за данными",
        book.contains(">'Данные 2027'!$A$2:$A$4<"),
    );
    Ok(one(check, copy))
}

pub fn x03(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "X03.xlsx")?;
    let mut sample = Sample::open(folder, "X03.xlsx")?;
    sample.apply(json!([{"op": "set_cells", "at": "A1", "values": [["=ПОСЛЕД(2;2)"]]}]))?;
    check.equal("место занято", sample.text("A1")?, "#ПЕРЕНОС!".to_owned());
    // Освобождение ячейки должно действовать и после повторного открытия.
    let mut sample = sample.saved()?;
    sample.apply(json!([{"op": "delete", "at": "B2"}]))?;
    let copy = sample.saved()?;
    check.equal(
        "массив разлился",
        copy.text("A1:B2")?,
        "1, 2, 3, 4".to_owned(),
    );
    let legacy = "<f t=\"array\" ref=\"C4:C5\">A4:A5*10</f>";
    let sheet = "xl/worksheets/sheet1.xml";
    check.holds(
        "старый массив в исходнике",
        source.part(sheet)?.contains(legacy),
    );
    check.holds("старый массив сохранён", copy.part(sheet)?.contains(legacy));
    Ok(one(check, copy))
}

pub fn x04(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let mut sample = Sample::open(folder, "X04.xlsx")?;
    sample.apply(json!([{"op": "set_cells", "at": "A1", "values": [[5]]}]))?;
    let waiting = sample.saved()?;
    check.equal("ручной режим ждёт", number(&waiting, "C1")?, Some(12.0));
    check.equal(
        "значение помечено устаревшим",
        state(&sample, "C1")?,
        "stale".to_owned(),
    );
    sample.apply(json!([{"op": "recalculate"}]))?;
    let copy = sample.saved()?;
    check.equal("имя с LAMBDA", number(&copy, "C1")?, Some(20.0));
    check.equal("вместе с LET", number(&copy, "D1")?, Some(21.0));
    let book = copy.part("xl/workbook.xml")?;
    check.holds(
        "режим пересчёта прежний",
        book.contains("calcMode=\"manual\""),
    );
    Ok(Run {
        outcome: check,
        copies: Vec::new(),
    })
}

pub fn x05(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "X05.xlsx")?;
    let mut sample = Sample::open(folder, "X05.xlsx")?;
    sample.apply(json!([{"op": "set_cells", "at": "A1", "values": [[3]]}]))?;
    let copy = sample.saved()?;
    check.equal(
        "обычная формула пересчитана",
        number(&copy, "D1")?,
        Some(30.0),
    );
    for (at, name) in [("B1", "внешняя книга"), ("C1", "пользовательская функция")]
    {
        check.equal(
            &format!("{name}: формула сохранена"),
            copy.detail(at, "formula")?,
            source.detail(at, "formula")?,
        );
    }
    // Ячейки другой книги берутся из самого файла, она не открывается.
    check.equal(
        "внешняя книга: расчёт по сохранённым значениям",
        (number(&copy, "B1")?, state(&sample, "B1")?),
        (Some(270.0), "current".to_owned()),
    );
    check.equal(
        "пользовательская функция: прежнее значение помечено",
        (number(&copy, "C1")?, state(&sample, "C1")?),
        (number(&source, "C1")?, "unsupported".to_owned()),
    );
    let link = "xl/externalLinks/externalLink1.xml";
    check.equal(
        "внешняя связь прежняя",
        copy.part(link)?,
        source.part(link)?,
    );
    Ok(Run {
        outcome: check,
        copies: Vec::new(),
    })
}
