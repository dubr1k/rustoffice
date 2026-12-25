//! Внешний вид страницы PDF на одном пустом слайде.

mod editable;

use ro_i18n::Phrase;
use ro_render_pdf::Renderer;
use ro_slides::{Frame, LayoutId, Media, SlidesSession};

use super::{Pages, Pictures};
use crate::{ExportError, Format};

pub(super) fn build(
    input: &Pages<'_>,
    session: &mut SlidesSession,
) -> Result<Vec<Phrase>, ExportError> {
    let bytes = input.bytes()?;
    let renderer = Renderer::open(bytes.clone())?;
    let editable = input.order.format == Format::PptxText;
    let layers = if editable {
        editable::Layers::prepare(bytes, input.cancel)?
    } else {
        None
    };
    let mut snapshots = 0;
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
        let scale = input.order.dpi as f32 / 72.0;
        let image = renderer.page(index, scale)?;
        input.cancel.check()?;
        let size = (image.width as u32, image.height as u32);
        let frame = session.model().picture_frame(size, 1, Some(area));
        let label = input.label(index);
        let (image, labels) = match layers
            .as_ref()
            .and_then(|layers| layers.separate(index, scale, frame, &image, &label))
        {
            Some(parts) => parts,
            None => {
                snapshots += 1;
                (image, Vec::new())
            }
        };
        input.cancel.check()?;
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
        let edit = model
            .add_picture(slide, &label, frame, media, &label)
            .map_err(ExportError::Slides)?;
        session.commit(edit).map_err(ExportError::Slides)?;
        for shape in labels {
            input.cancel.check()?;
            let edit = session
                .model()
                .add_shape(slide, shape)
                .map_err(ExportError::Slides)?;
            session.commit(edit).map_err(ExportError::Slides)?;
        }
    }
    for slide in samples {
        let remove = session
            .model()
            .remove_slide(slide)
            .map_err(ExportError::Slides)?;
        session.commit(remove).map_err(ExportError::Slides)?;
    }
    if editable {
        if snapshots == input.numbers.len() {
            return Ok(vec![Phrase::new(
                "Не удалось отделить строки от фона. Все страницы сохранены как изображения, текст не редактируется, ссылки и поля не действуют",
                "No text lines could be separated from their backgrounds. All pages are full-page images, text cannot be edited, links and form fields are inactive",
            )]);
        }
        let mut notes = vec![Phrase::new(
            "Простые строки перенесены в надписи. Проверьте шрифты и расположение. Остальной рисунок страницы остаётся изображением, ссылки и поля не действуют",
            "Simple text lines become text boxes. Check fonts and positions. Other graphics remain images, links and form fields are inactive",
        )];
        if snapshots > 0 {
            notes.push(Phrase::new(
                "Страницы без текста или с содержимым, которое не удалось надёжно разделить, сохранены целиком как изображения",
                "Pages without text or with content that could not be separated reliably are preserved as full-page images",
            ));
        }
        return Ok(notes);
    }
    Ok(vec![Phrase::new(
        "Каждая страница стала изображением на слайде. Текст и фигуры отдельно не редактируются, ссылки и поля не действуют",
        "Each slide contains a page image. Text and shapes cannot be edited separately, links and form fields are inactive",
    )])
}
