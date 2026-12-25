//! Внешний вид страницы PDF на одном пустом слайде.

use ro_i18n::Phrase;
use ro_slides::{Frame, LayoutId, Media, SlidesSession};

use super::{Pages, Pictures};
use crate::ExportError;

pub(super) fn build(
    input: &Pages<'_>,
    session: &mut SlidesSession,
) -> Result<Vec<Phrase>, ExportError> {
    let renderer = input.renderer()?;
    let mut pictures = Pictures::new();
    let model = session.model();
    let area = Frame::new(0, 0, model.width, model.height);
    let blank = model
        .layouts
        .iter()
        .position(|layout| layout.kind == "blank")
        .ok_or(ExportError::PdfText(Phrase::new(
            "В презентации нет пустого макета",
            "The presentation has no blank layout",
        )))?;
    // Новая презентация обычно содержит два образца. Удаляем их только
    // после добавления слайдов PDF, чтобы у презентации всегда был слайд.
    let samples: Vec<_> = model.slides.iter().map(|slide| slide.id).collect();
    for index in 0..input.numbers.len() {
        input.page(index)?;
        let image = renderer.page(index, input.order.dpi as f32 / 72.0)?;
        input.cancel.check()?;
        let size = (image.width as u32, image.height as u32);
        let media = Media {
            extension: "png",
            bytes: pictures.png(&image)?,
        };
        let model = session.model();
        let last = model.slides.last().map(|slide| slide.id);
        let add = model
            .add_slide(last, LayoutId(blank as u32))
            .map_err(ExportError::Slides)?;
        session.commit(add).map_err(ExportError::Slides)?;
        let model = session.model();
        let slide = model.slides.last().ok_or(ExportError::Empty)?.id;
        let label = input.label(index);
        let frame = model.picture_frame(size, 1, Some(area));
        let edit = model
            .add_picture(slide, &label, frame, media, &label)
            .map_err(ExportError::Slides)?;
        session.commit(edit).map_err(ExportError::Slides)?;
    }
    for slide in samples {
        let remove = session
            .model()
            .remove_slide(slide)
            .map_err(ExportError::Slides)?;
        session.commit(remove).map_err(ExportError::Slides)?;
    }
    Ok(vec![Phrase::new(
        "Каждая страница стала изображением на слайде. Текст и фигуры отдельно не редактируются, ссылки и поля не действуют",
        "Each slide contains a page image. Text and shapes cannot be edited separately, links and form fields are inactive",
    )])
}
