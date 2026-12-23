//! Изображение новой пометки как объект файла.

use hayro_interpret::kurbo::{Affine, Point};
use image::{DynamicImage, ImageFormat};
use ro_pdf::Picture;

use crate::PdfError;
use crate::picture::{Jpeg, decode};
use crate::syntax::{Entries, Update};

/// Добавляет изображение и возвращает ссылку на него.
pub(crate) fn write(picture: &Picture, update: &mut Update) -> Result<String, PdfError> {
    let (format, _, image) = decode(&picture.data)?;
    let mut entries = Entries::default();
    entries.set("Type", "/XObject");
    entries.set("Subtype", "/Image");
    entries.set("Width", image.width().to_string());
    entries.set("Height", image.height().to_string());
    entries.set("BitsPerComponent", "8");
    if format == ImageFormat::Jpeg
        && let Some(jpeg) = Jpeg::read(&picture.data)
        && let Some(space) = match jpeg.components {
            1 => Some("/DeviceGray"),
            3 => Some("/DeviceRGB"),
            // Четыре краски программы трактуют по-разному, поэтому в файл идут
            // уже пересчитанные точки.
            _ => None,
        }
    {
        entries.set("ColorSpace", space);
        return Ok(update.add_packed(entries, "/DCTDecode", &jpeg.data));
    }
    if let Some(mask) = mask(&image) {
        let mut shade = entries.clone();
        shade.set("ColorSpace", "/DeviceGray");
        entries.set("SMask", update.add_stream(shade, &mask));
    }
    let (space, points) = if image.color().has_color() {
        ("/DeviceRGB", image.into_rgb8().into_raw())
    } else {
        ("/DeviceGray", image.into_luma8().into_raw())
    };
    entries.set("ColorSpace", space);
    Ok(update.add_stream(entries, &points))
}

/// Прозрачность, если она есть хотя бы у одной точки.
fn mask(image: &DynamicImage) -> Option<Vec<u8>> {
    if !image.color().has_alpha() {
        return None;
    }
    let alpha: Vec<u8> = image
        .to_luma_alpha8()
        .pixels()
        .map(|dot| dot.0[1])
        .collect();
    alpha.iter().any(|value| *value < 255).then_some(alpha)
}

/// Матрица, которая кладёт изображение на его место. `points` — углы области
/// в координатах файла: верхние, затем нижние, слева направо.
pub(crate) fn place(picture: &Picture, points: [Point; 4]) -> Affine {
    let [top_left, top_right, bottom_left, bottom_right] = points;
    let around = [top_left, top_right, bottom_right, bottom_left];
    let corners = picture.corners();
    let find = |corner: (u8, u8)| {
        let known = corners.iter().position(|known| *known == corner);
        around[known.unwrap_or_default()]
    };
    // В PDF изображение занимает единичный квадрат, его нижний край — внизу.
    let (origin, right, up) = (find((0, 1)), find((1, 1)), find((0, 0)));
    Affine::new([
        right.x - origin.x,
        right.y - origin.y,
        up.x - origin.x,
        up.y - origin.y,
        origin.x,
        origin.y,
    ])
}
