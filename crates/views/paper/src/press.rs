//! Окно без экрана, в котором рисуются страницы.

use std::time::{Duration, Instant};

use egui::epaint::ClippedShape;
use egui::{Context, FullOutput, Pos2, RawInput, Rect, Ui, ViewportId, vec2};
use ro_i18n::{Language, Localize, localized_error, tr};
use ro_paper::Leaf;

use crate::convert::Converter;
use crate::fonts::Library;
use crate::textures::Textures;

/// Точек на пункт. Вёрстка egui округляет места букв до точки.
const DENSITY: f32 = 4.0;
/// Сколько ждать шрифты и картинки, которые читаются в стороне.
const PATIENCE: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressError {
    /// Вид так и не дорисовал страницу.
    Timeout,
}

impl Localize for PressError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Timeout => tr!(
                language,
                "страница не подготовлена вовремя: шрифты или изображения не прочитаны",
                "the page was not ready in time: fonts or images were not read"
            ),
        }
    }
}

localized_error!(PressError);

/// Печатный станок. Один на документ: шрифты и картинки остаются готовыми.
pub struct Press {
    ctx: Context,
    library: Library,
    textures: Textures,
    has_losses: bool,
    time: f64,
}

impl Default for Press {
    fn default() -> Self {
        Self::new()
    }
}

impl Press {
    pub fn new() -> Self {
        let ctx = Context::default();
        // Бумага белая при любой теме окна.
        ctx.set_theme(egui::Theme::Light);
        Self {
            ctx,
            library: Library::default(),
            textures: Textures::default(),
            has_losses: false,
            time: 0.0,
        }
    }

    pub fn ctx(&self) -> &Context {
        &self.ctx
    }

    /// Часть нарисованного не удалось передать.
    pub fn has_losses(&self) -> bool {
        self.has_losses
    }

    /// Готовит вид, ничего не сохраняя: например, узнаёт число страниц.
    pub fn prepare(
        &mut self,
        size: (f32, f32),
        draw: impl FnMut(&mut Ui),
    ) -> Result<(), PressError> {
        self.settle(size, draw).map(|_| ())
    }

    /// Страница размером `size` в пунктах. `draw` рисует её с левого верхнего
    /// угла и вызывается, пока вид просит следующий кадр.
    pub fn leaf(
        &mut self,
        size: (f32, f32),
        draw: impl FnMut(&mut Ui),
    ) -> Result<Leaf, PressError> {
        let shapes = self.settle(size, draw)?;
        self.library.update(&self.ctx);
        let ctx = self.ctx.clone();
        let atlas = move || ctx.fonts(|fonts| fonts.image());
        let mut converter = Converter::new(&mut self.library, &mut self.textures, &atlas);
        for shape in &shapes {
            converter.add(shape);
        }
        let (items, has_losses) = (converter.items, converter.has_losses);
        self.has_losses |= has_losses;
        Ok(Leaf {
            width: size.0,
            height: size.1,
            items,
            links: Vec::new(),
        })
    }

    fn settle(
        &mut self,
        size: (f32, f32),
        mut draw: impl FnMut(&mut Ui),
    ) -> Result<Vec<ClippedShape>, PressError> {
        let deadline = Instant::now() + PATIENCE;
        // Первый кадр новой страницы может просить повтор из-за смены размера.
        loop {
            let output = self.frame(size, &mut draw);
            let is_ready = output
                .viewport_output
                .values()
                .all(|own| own.repaint_delay > Duration::from_secs(1));
            if is_ready {
                return Ok(output.shapes);
            }
            if Instant::now() > deadline {
                return Err(PressError::Timeout);
            }
            std::thread::sleep(PAUSE);
        }
    }

    fn frame(&mut self, size: (f32, f32), draw: &mut impl FnMut(&mut Ui)) -> FullOutput {
        self.time += 1.0;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1))),
            time: Some(self.time),
            focused: false,
            ..RawInput::default()
        };
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.native_pixels_per_point = Some(DENSITY);
        let mut output = self.ctx.run_ui(input, |ui| draw(ui));
        self.textures.release(&output.textures_delta);
        self.textures.apply(&output.textures_delta);
        // Изменения учтены: egui считает потерей всё, что осталось в кадре.
        output.textures_delta.clear();
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, FontId, Stroke, pos2};
    use ro_paper::{Drawing, Step};

    #[test]
    fn text_keeps_its_letters_and_place() {
        let mut press = Press::new();
        let leaf = press
            .leaf((200.0, 100.0), |ui| {
                let at = pos2(20.0, 30.0);
                let painter = ui.painter();
                painter.text(
                    at,
                    egui::Align2::LEFT_TOP,
                    "Итог 42",
                    FontId::proportional(12.0),
                    Color32::RED,
                );
                painter.line_segment(
                    [pos2(0.0, 1.0), pos2(9.0, 1.0)],
                    Stroke::new(1.0, Color32::BLACK),
                );
            })
            .unwrap();
        assert_eq!(leaf.text().trim(), "Итог 42");
        let line = leaf.items.iter().find_map(|item| match &item.drawing {
            Drawing::Line(line) => Some(line),
            _ => None,
        });
        let line = line.unwrap();
        assert_eq!(line.color, [255, 0, 0, 255]);
        assert_eq!(line.glyphs.len(), 7);
        assert!(line.glyphs.iter().all(|glyph| glyph.id != 0));
        assert!((line.place.0[4] - 20.0).abs() < 1.0);
        let has_line = leaf.items.iter().any(|item| {
            matches!(&item.drawing, Drawing::Contour(own) if own.steps[0] == Step::Move([0.0, 1.0]))
        });
        assert!(has_line && !press.has_losses());
    }
}
