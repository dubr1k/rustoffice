//! Страницы PDF в виде изображения. Координаты те же, что у редактора:
//! пункты от левого верхнего угла страницы с учётом поворота.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use hayro::hayro_interpret::{InterpreterSettings, TransformExt};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};
use ro_i18n::{Language, Localize, Phrase, localized_error};
use ro_pdf::Rect;

/// Сторона изображения. Больше не нужно ни экрану, ни распознаванию.
const MAX_SIDE: f32 = 16_384.0;
const MAX_PIXELS: f32 = 64.0 * 1024.0 * 1024.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderError {
    Unreadable,
    UnknownPage,
    /// Пустая область или слишком большое изображение.
    InvalidSize,
    /// Отрисовщик не справился с содержимым страницы.
    Failed,
}

impl Localize for RenderError {
    fn localize(&self, language: Language) -> String {
        let phrase = match self {
            Self::Unreadable => Phrase::new("файл PDF не читается", "the PDF cannot be read"),
            Self::UnknownPage => Phrase::new("такой страницы нет", "there is no such page"),
            Self::InvalidSize => Phrase::new(
                "область пуста или слишком велика для такого масштаба",
                "the area is empty or too large for this scale",
            ),
            Self::Failed => Phrase::new(
                "страницу не удалось нарисовать",
                "the page could not be drawn",
            ),
        };
        phrase.get(language).to_owned()
    }
}

localized_error!(RenderError);

/// Непрозрачное изображение, по четыре байта RGBA на точку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Image {
    /// Яркость каждой точки.
    pub fn to_gray(&self) -> Vec<u8> {
        let pixels = self.pixels.as_chunks::<4>().0.iter();
        pixels
            .map(|[r, g, b, _]| {
                let light = 299 * u32::from(*r) + 587 * u32::from(*g) + 114 * u32::from(*b);
                (light / 1000) as u8
            })
            .collect()
    }
}

/// Страница файла с нуля и поворот, который добавил к ней документ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sheet {
    pub index: usize,
    /// Четверти по часовой стрелке.
    pub turns: u8,
}

impl From<usize> for Sheet {
    fn from(index: usize) -> Self {
        Self { index, turns: 0 }
    }
}

/// Открытый для отрисовки файл.
pub struct Renderer {
    pdf: Pdf,
}

impl Renderer {
    pub fn open(bytes: Arc<[u8]>) -> Result<Self, RenderError> {
        let pdf = guarded(|| Pdf::new(Arc::new(bytes)).map_err(|_| RenderError::Unreadable))?;
        Ok(Self { pdf })
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// Ширина и высота страницы в пунктах с учётом поворота.
    pub fn size(&self, sheet: impl Into<Sheet>) -> Result<(f32, f32), RenderError> {
        let sheet = sheet.into();
        let page = self.pdf.pages().get(sheet.index);
        let size = page.ok_or(RenderError::UnknownPage)?.render_dimensions();
        Ok(match sheet.turns % 2 {
            0 => size,
            _ => (size.1, size.0),
        })
    }

    /// Рисует страницу целиком. `scale` — число точек изображения в пункте.
    pub fn page(&self, sheet: impl Into<Sheet>, scale: f32) -> Result<Image, RenderError> {
        let sheet = sheet.into();
        let (width, height) = self.size(sheet)?;
        self.region(sheet, Rect::new(0.0, 0.0, width, height), scale)
    }

    /// Рисует часть страницы. Остальное не попадает в изображение.
    pub fn region(
        &self,
        sheet: impl Into<Sheet>,
        region: Rect,
        scale: f32,
    ) -> Result<Image, RenderError> {
        let sheet = sheet.into();
        let page = self.pdf.pages().get(sheet.index);
        let page = page.ok_or(RenderError::UnknownPage)?;
        let width = (region.width * scale).round();
        let height = (region.height * scale).round();
        let sides = 1.0..=MAX_SIDE;
        let fits = sides.contains(&width) && sides.contains(&height);
        if !region.is_finite() || !fits || width * height > MAX_PIXELS {
            return Err(RenderError::InvalidSize);
        }
        let transform =
            Affine::translate((-f64::from(region.x * scale), -f64::from(region.y * scale)))
                * Affine::scale(f64::from(scale))
                * turn(page.render_dimensions(), sheet.turns)
                * page.initial_transform(true).to_kurbo();
        guarded(|| {
            let cache = RenderCache::new();
            let mut context = RenderContext::new(width as u16, height as u16);
            let (settings, quality) = (InterpreterSettings::default(), RenderSettings::default());
            render_into(page, &cache, &settings, &quality, &mut context, transform);
            context.flush();
            let mut pixmap = Pixmap::new(width as u16, height as u16);
            let rasterizer = RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            };
            context.render_with(&mut pixmap, &mut Resources::default(), rasterizer);
            // Фон непрозрачен, поэтому предумноженные цвета равны обычным.
            Ok(Image {
                width: width as usize,
                height: height as usize,
                pixels: pixmap.data_as_u8_slice().to_vec(),
            })
        })
    }
}

/// Поворот страницы со сторонами `size` по часовой стрелке.
fn turn((mut width, mut height): (f32, f32), turns: u8) -> Affine {
    let mut output = Affine::IDENTITY;
    for _ in 0..turns % 4 {
        output = Affine::new([0.0, 1.0, -1.0, 0.0, f64::from(height), 0.0]) * output;
        (width, height) = (height, width);
    }
    output
}

/// Сбой отрисовщика на повреждённом файле становится ошибкой, а не падением.
fn guarded<T>(action: impl FnOnce() -> Result<T, RenderError>) -> Result<T, RenderError> {
    catch_unwind(AssertUnwindSafe(action)).unwrap_or(Err(RenderError::Failed))
}
