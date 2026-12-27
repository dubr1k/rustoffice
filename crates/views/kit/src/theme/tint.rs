//! Оттенок панелей конкретного окна. Цвета самого документа задаёт его вид.

use super::{Colors, KindColor, rgb, visuals};
use egui::{Color32, Ui};

impl Colors {
    /// Используем одинаковый тон в обеих темах, меняем только его долю.
    /// Фон полей и активной вкладки остаётся нейтральным.
    pub fn tinted(mut self, editor: KindColor) -> Self {
        if self.border == self.text {
            return self;
        }
        let hue = match editor {
            KindColor::Code => rgb([0xC6, 0x86, 0x00]),
            KindColor::Plain => rgb([0x54, 0x70, 0x90]),
            _ => Self::light().kind(editor),
        };
        let ink = self.kind(editor);
        let (strength, target) = if self.is_dark {
            (0.32, Color32::WHITE)
        } else {
            (0.20, Color32::BLACK)
        };
        let mix = |base: Color32, amount: f32| base.lerp_to_gamma(hue, strength * amount);
        self.bar = mix(self.bar, 1.);
        self.panel = mix(self.panel, 0.34);
        self.hover = mix(self.hover, 0.60);
        self.border = mix(self.border, 0.90);
        // На цветной полосе сохраняем контраст вторичных подписей и значков.
        let deepen = |color: Color32| color.lerp_to_gamma(target, 0.19);
        self.weak = deepen(self.weak);
        self.warning = deepen(self.warning);
        self.error = deepen(self.error);
        self.success = deepen(self.success);
        self.kinds = self.kinds.map(deepen);
        self.with_accent([ink.r(), ink.g(), ink.b()])
    }

    /// Область действия ограничена текущим Ui, контекст общий для всех окон.
    pub fn apply_local(&self, ui: &mut Ui) {
        *ui.visuals_mut() = visuals(self);
    }
}

#[cfg(test)]
mod tests {
    use super::super::contrast;
    use super::*;
    use ro_shell::Theme;

    const EDITORS: [KindColor; 8] = [
        KindColor::Writer,
        KindColor::Sheets,
        KindColor::Slides,
        KindColor::Markdown,
        KindColor::Pdf,
        KindColor::Latex,
        KindColor::Code,
        KindColor::Plain,
    ];

    #[test]
    fn editor_tints_keep_labels_readable_and_fields_neutral() {
        for base in [Colors::light(), Colors::dark()] {
            let mut bars = Vec::new();
            for kind in EDITORS {
                let c = base.tinted(kind);
                assert_eq!(c.surface, base.surface);
                assert_eq!(c.canvas, base.canvas);
                assert_ne!(c.bar, base.bar);
                assert!(!bars.contains(&c.bar));
                bars.push(c.bar);
                let labels = [c.text, c.weak, c.warning, c.error, c.success, c.accent];
                for bg in [c.bar, c.panel, c.raised, c.hover, c.surface] {
                    for fg in labels.into_iter().chain(EDITORS.map(|item| c.kind(item))) {
                        assert!(contrast(fg, bg) >= 4.5, "{kind:?}: {fg:?} on {bg:?}");
                    }
                    assert!(contrast(c.focus, bg) >= 3.);
                }
                assert!(contrast(c.on_accent, c.accent) >= 4.5);
                assert_eq!(Colors::contrast().tinted(kind), Colors::contrast());
                assert_eq!(Colors::of(Theme::System, base.is_dark).tinted(kind), c);
            }
        }
    }
}
