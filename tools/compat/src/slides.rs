use std::path::Path;

use ro_documents::OpenDocument;
use ro_motion::{Moved, Player};
use ro_slides::{ShapeId, Show};
use serde_json::json;

use crate::{Outcome, Run, Sample};

pub fn p01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "P01.pptx")?;
    let mut sample = Sample::open(folder, "P01.pptx")?;
    sample.apply(json!([{"op": "set_text", "at": "#2/title", "text": "Выручка выросла"}]))?;
    let copy = sample.check_history(&mut check)?;
    check.equal(
        "новый заголовок",
        copy.text("#2/title")?,
        "Выручка выросла".to_owned(),
    );
    let slide = "ppt/slides/slide2.xml";
    check.equal(
        "изменён один слайд: образец, макеты, заметки и диаграмма прежние",
        copy.changes_from(&source)?.changed,
        vec![slide.to_owned()],
    );
    let timing = |text: String| {
        text.split_once("<p:timing>")
            .map(|(_, rest)| rest.to_owned())
    };
    check.equal(
        "анимация прежняя",
        timing(copy.part(slide)?),
        timing(source.part(slide)?),
    );
    let order = |sample: &Sample| -> Result<Vec<String>, String> {
        let slides = sample.items(None)?.into_iter();
        let slides = slides.filter(|item| item.kind == "slide");
        Ok(slides.map(|item| item.at).collect())
    };
    check.equal("порядок показа", order(&copy)?, order(&source)?);
    check.equal(
        "данные диаграммы доступны",
        copy.detail("s257/o4", "series")?,
        Some(json!([{"formula": "Лист1!$B$2:$B$3", "values": [30.0, 37.5]}])),
    );
    check.equal(
        "показ в исходнике и после записи",
        [playback(&source)?, playback(&copy)?],
        [([1, 2, 2, 3], [false, true]); 2],
    );
    Ok(Run {
        outcome: check,
        copies: vec![copy],
    })
}

/// В PowerPoint второй щелчок открывает диаграмму, третий меняет слайд.
fn playback(sample: &Sample) -> Result<([usize; 4], [bool; 2]), String> {
    let OpenDocument::Slides(opened) = &sample.document else {
        return Err("P01 не распознан как презентация".to_owned());
    };
    let deck = opened.session.model();
    let show = Show::start(deck, 0).ok_or("Показ P01 недоступен")?;
    let mut player = Player::new(deck, show, 0.);
    let mut order = [0; 4];
    let mut chart = [false; 2];
    for (step, index) in order.iter_mut().enumerate() {
        let now = step as f64 * 1000.;
        if step > 0 && player.advance(deck, now) == Moved::End {
            return Err(format!("Показ P01 завершился на шаге {step}"));
        }
        *index = player.show().index() + 1;
        if matches!(step, 1 | 2) {
            let looks = player.looks(deck, now + 900.);
            let look = looks.get(&ShapeId(4)).ok_or("Нет эффекта диаграммы P01")?;
            chart[step - 1] = look.whole.is_visible;
        }
    }
    Ok((order, chart))
}
