use egui::{Color32, CornerRadius, Shadow, Stroke, Visuals};
use ro_shell::Theme;

mod tint;

pub fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Цвет вида документа во вкладке и на начальном экране.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindColor {
    Writer,
    Sheets,
    Slides,
    Markdown,
    Pdf,
    Latex,
    Code,
    Plain,
}

/// Цвета окна по назначению. Страница, слайд и рисунки документа от темы не
/// зависят: на них действуют цвета самого файла.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub is_dark: bool,
    /// Верхняя панель и вкладки.
    pub bar: Color32,
    /// Боковые панели.
    pub panel: Color32,
    /// Поле вокруг страницы.
    pub canvas: Color32,
    /// Редакторы исходника, сетка и поля ввода.
    pub surface: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    /// Фон выделенного текста и ячеек. Текст под ним остаётся виден.
    pub selection: Color32,
    pub focus: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub success: Color32,
    pub kinds: [Color32; 6],
}

impl Colors {
    pub fn light() -> Self {
        Self {
            is_dark: false,
            bar: rgb([0xF3, 0xF3, 0xF1]),
            panel: rgb([0xF8, 0xF8, 0xF7]),
            canvas: rgb([0xE7, 0xE7, 0xE4]),
            surface: Color32::WHITE,
            raised: Color32::WHITE,
            hover: rgb([0xE4, 0xE4, 0xE1]),
            text: rgb([0x1F, 0x21, 0x24]),
            weak: rgb([0x5F, 0x63, 0x68]),
            border: rgb([0xD5, 0xD5, 0xD1]),
            accent: rgb([0x1F, 0x5F, 0xC4]),
            on_accent: Color32::WHITE,
            selection: Color32::from_rgba_unmultiplied(0x2F, 0x7A, 0xE5, 70),
            focus: rgb([0x1F, 0x5F, 0xC4]),
            warning: rgb([0x9A, 0x5B, 0x00]),
            error: rgb([0xB3, 0x26, 0x1E]),
            success: rgb([0x1E, 0x7A, 0x45]),
            kinds: [
                rgb([0x1F, 0x5F, 0xC4]),
                rgb([0x1E, 0x7A, 0x45]),
                rgb([0xB8, 0x4A, 0x14]),
                rgb([0x6A, 0x45, 0xB0]),
                rgb([0xB3, 0x26, 0x3A]),
                rgb([0x0B, 0x74, 0x7D]),
            ],
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bar: rgb([0x23, 0x25, 0x28]),
            panel: rgb([0x1E, 0x20, 0x23]),
            canvas: rgb([0x15, 0x16, 0x18]),
            surface: rgb([0x1A, 0x1C, 0x1E]),
            raised: rgb([0x2C, 0x2F, 0x33]),
            hover: rgb([0x34, 0x38, 0x3D]),
            text: rgb([0xE7, 0xE8, 0xEA]),
            weak: rgb([0xA2, 0xA7, 0xAE]),
            border: rgb([0x3A, 0x3E, 0x44]),
            accent: rgb([0x7F, 0xB0, 0xFF]),
            on_accent: rgb([0x0D, 0x1B, 0x30]),
            selection: Color32::from_rgba_unmultiplied(0x5A, 0x9B, 0xFF, 80),
            focus: rgb([0x7F, 0xB0, 0xFF]),
            warning: rgb([0xF2, 0xB8, 0x5C]),
            error: rgb([0xFF, 0x8A, 0x80]),
            success: rgb([0x7F, 0xD1, 0x9E]),
            kinds: [
                rgb([0x7F, 0xB0, 0xFF]),
                rgb([0x7F, 0xD1, 0x9E]),
                rgb([0xFF, 0xA8, 0x75]),
                rgb([0xC0, 0xA5, 0xFF]),
                rgb([0xFF, 0x93, 0x9E]),
                rgb([0x6F, 0xD0, 0xDA]),
            ],
        }
    }

    /// Чёрный фон, белый текст и толстые границы.
    pub fn contrast() -> Self {
        let (black, white) = (Color32::BLACK, Color32::WHITE);
        let yellow = rgb([0xFF, 0xE6, 0x00]);
        Self {
            is_dark: true,
            bar: black,
            panel: black,
            canvas: black,
            surface: black,
            raised: black,
            hover: rgb([0x33, 0x33, 0x00]),
            text: white,
            weak: white,
            border: white,
            accent: yellow,
            on_accent: black,
            selection: Color32::from_rgba_unmultiplied(0xFF, 0xE6, 0x00, 110),
            focus: yellow,
            warning: yellow,
            error: rgb([0xFF, 0x9D, 0x9D]),
            success: rgb([0x8A, 0xFF, 0xB0]),
            kinds: [white; 6],
        }
    }

    pub fn of(theme: Theme, system_is_dark: bool) -> Self {
        match theme {
            Theme::Light => Self::light(),
            Theme::Dark => Self::dark(),
            Theme::Contrast => Self::contrast(),
            Theme::System if system_is_dark => Self::dark(),
            Theme::System => Self::light(),
        }
    }

    /// Сохраняем системный оттенок выделения. Для надписей и рамок
    /// корректируем яркость, если на фоне текущей темы их трудно различить.
    pub fn with_accent(mut self, [r, g, b]: [u8; 3]) -> Self {
        if self.border == self.text {
            return self;
        }
        self.selection =
            Color32::from_rgba_unmultiplied(r, g, b, if self.is_dark { 58 } else { 42 });
        let (target, ink) = if self.is_dark {
            (Color32::WHITE, Color32::BLACK)
        } else {
            (Color32::BLACK, Color32::WHITE)
        };
        let backgrounds = [self.bar, self.panel, self.surface, self.raised, self.hover];
        let raw = Color32::from_rgb(r, g, b);
        let shade = |ratio| raw.lerp_to_gamma(target, ratio);
        let suitable = |color, limit| backgrounds.iter().all(|bg| contrast(color, *bg) >= limit);
        let adjust = |limit| {
            if suitable(raw, limit) {
                return raw;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..8 {
                let mid = (lo + hi) * 0.5;
                if suitable(shade(mid), limit) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            shade(hi)
        };
        self.focus = adjust(3.0);
        self.accent = adjust(4.5);
        self.on_accent = ink;
        self
    }

    pub fn kind(&self, kind: KindColor) -> Color32 {
        // Ссылки на диапазоны Sheets используют прежнюю последовательность
        // из шести цветов. Для исходников и простого текста она не меняется.
        match kind {
            _ if self.border == self.text => self.text,
            KindColor::Code if self.is_dark => rgb([0xFF, 0xD4, 0x6B]),
            KindColor::Code => rgb([0x75, 0x4C, 0x00]),
            KindColor::Plain if self.is_dark => rgb([0xBF, 0xD5, 0xEC]),
            KindColor::Plain => rgb([0x37, 0x50, 0x6A]),
            _ => self.kinds[kind as usize],
        }
    }

    fn line(&self) -> f32 {
        if self.border == self.text { 2.0 } else { 1.0 }
    }
}

fn luminance(color: Color32) -> f32 {
    let part = |value: u8| {
        let value = f32::from(value) / 255.0;
        match value <= 0.040_45 {
            true => value / 12.92,
            false => ((value + 0.055) / 1.055).powf(2.4),
        }
    };
    0.2126 * part(color.r()) + 0.7152 * part(color.g()) + 0.0722 * part(color.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn visuals(colors: &Colors) -> Visuals {
    let mut visuals = match colors.is_dark {
        true => Visuals::dark(),
        false => Visuals::light(),
    };
    // У панели и белой страницы один атлас. Усиление тёмной темы
    // превращало 25 % покрытия в 44 % и закрывало просветы мелких букв.
    // Слабая коррекция оставляет тонкие штрихи видимыми на обоих фонах.
    visuals.text_options.color_transfer_function =
        egui::epaint::FontColorTransferFunction::Gamma(0.9);
    let line = colors.line();
    visuals.panel_fill = colors.panel;
    visuals.window_fill = colors.raised;
    visuals.window_stroke = Stroke::new(line, colors.border);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(60),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 3],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(45),
    };
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = colors.surface;
    visuals.faint_bg_color = colors.hover;
    visuals.hyperlink_color = colors.accent;
    visuals.warn_fg_color = colors.warning;
    visuals.error_fg_color = colors.error;
    visuals.weak_text_color = Some(colors.weak);
    visuals.selection.bg_fill = colors.selection;
    visuals.selection.stroke = Stroke::new(line, colors.focus);
    let radius = CornerRadius::same(6);
    let widgets = &mut visuals.widgets;
    for (state, fill, border, text) in [
        (
            &mut widgets.noninteractive,
            colors.panel,
            colors.border,
            colors.text,
        ),
        (
            &mut widgets.inactive,
            colors.raised,
            colors.border,
            colors.text,
        ),
        (&mut widgets.hovered, colors.hover, colors.weak, colors.text),
        (&mut widgets.active, colors.hover, colors.focus, colors.text),
        (&mut widgets.open, colors.hover, colors.focus, colors.text),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(line, border);
        state.fg_stroke = Stroke::new(line, text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    visuals
}

/// Настраивает элементы egui под выбранную тему.
pub fn apply(ctx: &egui::Context, colors: &Colors) {
    let visuals = visuals(colors);
    crate::control_font::install(ctx);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.interact_size.y = 28.0;
        style.interaction.selectable_labels = false;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_round_trip_restores_lines_caret_and_selection() {
        use crate::caret;
        let ctx = egui::Context::default();
        apply(&ctx, &Colors::dark());
        for density in [1., 2., 1.] {
            ctx.set_pixels_per_point(density);
            let mut original = None;
            for zoom in [1., 0.75, 1.375, 2., 0.67, 1.] {
                let mut frame = ctx.run_ui(Default::default(), |ui| {
                    let text = "Сколько мест в группе? Всего двадцать пять.";
                    let galley = ui.painter().layout(
                        text.into(),
                        egui::FontId::proportional(16. * zoom),
                        Color32::BLACK,
                        184. * zoom,
                    );
                    let caret = caret::caret(&galley, 5);
                    assert_eq!(caret::hit(&galley, caret.center().to_vec2()), 5);
                    if zoom == 1. {
                        let lines: Vec<_> = galley.rows.iter().map(|r| r.rect()).collect();
                        let geometry = (lines, caret, caret::selection(&galley, 4..30, false));
                        assert_eq!(&geometry, original.get_or_insert_with(|| geometry.clone()));
                    }
                });
                frame.textures_delta.clear();
            }
        }
    }

    #[test]
    fn document_strokes_do_not_thicken_with_dark_chrome() {
        let ctx = egui::Context::default();
        let mut reference = None;
        for colors in [Colors::light(), Colors::dark(), Colors::contrast()] {
            apply(&ctx, &colors);
            let options = ctx.global_style().visuals.text_options;
            assert!(options.subpixel_binning);
            let transfer = options.color_transfer_function;
            for coverage in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let alpha = transfer.alpha_from_coverage(coverage);
                assert!((alpha - coverage).abs() <= 0.05, "{coverage} → {alpha}");
            }
            assert_eq!(transfer, *reference.get_or_insert(transfer));
        }
    }

    #[test]
    fn accent_keeps_text_readable_and_preserves_contrast_theme() {
        for base in [Colors::light(), Colors::dark(), Colors::contrast()] {
            for color in [
                [247, 79, 158],
                [255, 205, 0],
                [0, 0, 0],
                [255, 255, 255],
                [0, 100, 255],
            ] {
                let changed = base.with_accent(color);
                if base == Colors::contrast() {
                    assert_eq!(changed, base);
                    continue;
                }
                for background in [base.bar, base.panel, base.surface, base.raised, base.hover] {
                    assert!(contrast(changed.accent, background) >= 4.5);
                }
                assert!(contrast(changed.on_accent, changed.accent) >= 4.5);
            }
        }
    }

    /// Порог WCAG AA для обычного текста — 4,5.
    #[test]
    fn text_is_readable_in_every_theme() {
        for colors in [Colors::light(), Colors::dark(), Colors::contrast()] {
            for back in [
                colors.bar,
                colors.panel,
                colors.surface,
                colors.raised,
                colors.hover,
            ] {
                for front in [colors.text, colors.weak] {
                    assert!(contrast(front, back) >= 4.5, "{front:?} on {back:?}");
                }
            }
            for back in [colors.bar, colors.panel, colors.surface] {
                let special = [colors.accent, colors.warning, colors.error, colors.success];
                for front in special.into_iter().chain(colors.kinds) {
                    assert!(contrast(front, back) >= 4.5, "{front:?} on {back:?}");
                }
            }
            assert!(contrast(colors.on_accent, colors.accent) >= 4.5);
        }
    }
}
