//! Размеры листа и поля.

use ro_manuscript::PageSetup;

use crate::engine::Engine;
use crate::measure::twips;
use crate::token::{Token, source};

/// Ширина и высота листа в миллиметрах.
pub(super) type Paper = (f64, f64);

pub(super) const A4: Paper = (210.0, 297.0);
const INCH: f64 = 72.27;
const MM: f64 = INCH / 25.4;

pub(super) fn paper(name: &str) -> Option<Paper> {
    let name = name.strip_suffix("paper").unwrap_or(name);
    Some(match name.to_ascii_lowercase().as_str() {
        "a3" => (297.0, 420.0),
        "a4" => A4,
        "a5" => (148.0, 210.0),
        "a6" => (105.0, 148.0),
        "b5" => (176.0, 250.0),
        "letter" => (215.9, 279.4),
        "legal" => (215.9, 355.6),
        "executive" => (184.2, 266.7),
        _ => return None,
    })
}

impl Engine<'_> {
    /// Лист и поля, которые выбрал бы сам класс.
    pub(super) fn set_paper(&mut self, (width, height): Paper) {
        let (mut width, mut height) = (width * MM, height * MM);
        if self.page.is_landscape {
            std::mem::swap(&mut width, &mut height);
        }
        self.put("paperwidth", width);
        self.put("paperheight", height);
        let base = f64::from(self.faces.base);
        let text = match self.page.columns {
            2 => 410.0 + (base - 10.0) * 25.0,
            _ => 345.0 + (base - 10.0) * 22.5,
        };
        let text = text.min(width - 2.0 * INCH);
        let lines = ((height - 3.5 * INCH) / (base * 1.2)).floor().max(5.0);
        let tall = lines * base * 1.2 + base;
        self.place_text((width - text) / 2.0, text, (height - tall) / 2.0, tall);
        self.put(
            "parindent",
            if self.page.columns == 2 {
                base
            } else {
                base * 1.5
            },
        );
    }

    fn put(&mut self, name: &str, value: f64) {
        self.lengths.insert(name.into(), value);
    }

    /// Поля хранятся длинами LaTeX: документ меняет их и напрямую.
    fn place_text(&mut self, left: f64, width: f64, top: f64, height: f64) {
        let above =
            self.length("headheight").unwrap_or(0.0) + self.length("headsep").unwrap_or(0.0);
        self.put("hoffset", 0.0);
        self.put("voffset", 0.0);
        self.put("oddsidemargin", left - INCH);
        self.put("evensidemargin", left - INCH);
        self.put("textwidth", width);
        self.put("topmargin", top - INCH - above);
        self.put("textheight", height);
    }

    /// Пакет `geometry`.
    pub(crate) fn geometry(&mut self, options: &[(String, Option<Vec<Token>>)]) {
        for (key, value) in options {
            let name = value.as_deref().map(source);
            let name = name.as_deref().unwrap_or(key);
            let is_paper = value.is_none() || matches!(key.as_str(), "paper" | "papername");
            if let Some(size) = paper(name).filter(|_| is_paper) {
                self.set_paper(size);
            }
            if key == "landscape" && !self.page.is_landscape {
                self.page.is_landscape = true;
                let width = self.length("paperwidth").unwrap_or(0.0);
                let height = self.length("paperheight").unwrap_or(0.0);
                self.put("paperwidth", height);
                self.put("paperheight", width);
            }
        }
        let sizes = ["paperwidth", "paperheight"];
        let [wide, tall] = sizes.map(|name| self.length(name).unwrap_or(500.0));
        let [mut left, mut right, mut top, mut bottom] = [None; 4];
        let [mut width, mut height] = [None; 2];
        let mut binding = 0.0;
        for (key, value) in options {
            let Some(value) = value else { continue };
            // Значение бывает парой: `hmargin={2cm,3cm}`.
            let parts =
                crate::token::split(value, |token| token.kind == crate::token::Kind::Char(','));
            let first = parts.first().map(|own| self.amount(own));
            let second = parts.get(1).map(|own| self.amount(own)).or(first);
            match key.as_str() {
                "margin" => {
                    (left, right) = (first, first);
                    (top, bottom) = (second, second);
                }
                "hmargin" => (left, right) = (first, second),
                "vmargin" => (top, bottom) = (first, second),
                "left" | "lmargin" | "inner" | "innermargin" => left = first,
                "right" | "rmargin" | "outer" | "outermargin" => right = first,
                "top" | "tmargin" => top = first,
                "bottom" | "bmargin" => bottom = first,
                "textwidth" | "width" => width = first,
                "textheight" | "height" => height = first,
                "text" | "body" | "total" => (width, height) = (first, second),
                "paperwidth" => self.put("paperwidth", first.unwrap_or(wide)),
                "paperheight" => self.put("paperheight", first.unwrap_or(tall)),
                "bindingoffset" => binding = first.unwrap_or(0.0),
                "headheight" | "headsep" | "footskip" | "columnsep" => {
                    self.put(key, first.unwrap_or(0.0));
                }
                _ => {}
            }
        }
        let [wide, tall] = sizes.map(|name| self.length(name).unwrap_or(500.0));
        let (left, width) = sides(wide - binding, left, right, width, 1.0);
        let (top, height) = sides(tall, top, bottom, height, 2.0 / 3.0);
        self.place_text(left + binding, width, top, height);
    }

    /// Страница в единицах Word.
    pub(super) fn setup(&self) -> PageSetup {
        let own = |name: &str| self.length(name).unwrap_or(0.0);
        let (mut width, mut height) = (own("paperwidth"), own("paperheight"));
        let left = INCH + own("hoffset") + own("oddsidemargin");
        let above = own("headheight") + own("headsep");
        let top = INCH + own("voffset") + own("topmargin") + above;
        let (mut right, mut bottom) = (
            width - left - own("textwidth"),
            height - top - own("textheight"),
        );
        let (mut left, mut top) = (left, top);
        // Повёрнутый раздел внутри обычного документа.
        if self.page.is_landscape && width < height {
            std::mem::swap(&mut width, &mut height);
            (left, top, right, bottom) = (top, right, bottom, left);
        }
        let side = |value: f64| twips(value.max(10.0));
        PageSetup {
            width: twips(width),
            height: twips(height),
            top: side(top),
            bottom: side(bottom),
            left: side(left),
            right: side(right),
            header: side(top - above),
            footer: side((bottom - own("footskip")).max(bottom * 0.4)),
            gutter: 0,
            is_landscape: width > height,
        }
    }
}

/// Поле и размер текста по одной оси. Недостающее делится в отношении `ratio`.
fn sides(
    total: f64,
    before: Option<f64>,
    after: Option<f64>,
    size: Option<f64>,
    ratio: f64,
) -> (f64, f64) {
    let share = ratio / (1.0 + ratio);
    let (before, size) = match (before, after, size) {
        (Some(before), _, Some(size)) => (before, size),
        (None, Some(after), Some(size)) => (total - after - size, size),
        (None, None, Some(size)) => ((total - size) * share, size),
        (Some(before), Some(after), None) => (before, total - before - after),
        (Some(before), None, None) => (before, total - before - before / ratio),
        (None, Some(after), None) => (after * ratio, total - after - after * ratio),
        (None, None, None) => (total * 0.3 * share, total * 0.7),
    };
    // Лист не бывает занят полями целиком.
    (
        before.clamp(0.0, total * 0.8),
        size.clamp(total * 0.1, total),
    )
}
