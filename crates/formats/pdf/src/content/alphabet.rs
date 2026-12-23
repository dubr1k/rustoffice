//! Какие буквы есть в шрифте страницы и какими кодами они записываются.
//!
//! Шрифт спрашивают тем же способом, каким рисуют: показывают по одному разу
//! каждый код и смотрят, какая буква получилась.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hayro_interpret::font::{Glyph, GlyphId, GlyphRun, OutlineGlyph};
use hayro_interpret::hayro_cmap::{BfString, WritingMode};
use hayro_interpret::hayro_syntax::content::TypedIter;
use hayro_interpret::hayro_syntax::object::{Dict, Name};
use hayro_interpret::kurbo::{Affine, BezPath};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterSettings, SoftMask, interpret,
};

use super::trace::Trace;
use crate::syntax::plain_name;

/// Одну букву могут рисовать несколько кодов, дальше этого их не помнят.
const MAX_CODES: usize = 4;

struct Candidate {
    code: u32,
    width: f64,
    outline: Option<OutlineGlyph>,
    is_drawn: OnceCell<bool>,
}

pub(super) struct Alphabet {
    /// Байтов в одном коде.
    pub bytes: usize,
    codes: HashMap<char, Vec<Candidate>>,
}

impl Alphabet {
    /// Код и ширина буквы. Встроенный шрифт часто хранит только те буквы,
    /// которые были на странице: у остальных нет контура.
    pub fn code(&self, symbol: char, used: &HashSet<u32>) -> Option<(u32, f64)> {
        let known = self.codes.get(&symbol)?;
        let is_used = known.iter().find(|one| used.contains(&one.code));
        let found = is_used.or_else(|| {
            known.iter().find(|one| {
                symbol.is_whitespace()
                    || *one.is_drawn.get_or_init(|| match &one.outline {
                        Some(glyph) => glyph.outline().segments().next().is_some(),
                        None => true,
                    })
            })
        })?;
        Some((found.code, found.width))
    }
}

struct Probe {
    codes: HashMap<char, Vec<Candidate>>,
    /// Коды по порядку: по ним видно, что они прочитаны как ожидалось.
    next: u32,
    is_expected: bool,
}

impl Probe {
    fn glyph(&mut self, glyph: &Glyph<'_>) {
        let code = glyph.char_code();
        self.is_expected &= code == self.next;
        self.next += 1;
        let Some(BfString::Char(symbol)) = glyph.as_unicode() else {
            return;
        };
        let (width, outline) = match glyph {
            Glyph::Outline(glyph) if glyph.glyph_id() == GlyphId::NOTDEF => return,
            Glyph::Outline(glyph) => (glyph.advance_width(), Some(glyph.clone())),
            Glyph::Type3(glyph) => (glyph.advance_width(), None),
        };
        let known = self.codes.entry(symbol).or_default();
        if let Some(width) = width.filter(|_| known.len() < MAX_CODES) {
            known.push(Candidate {
                code,
                width: f64::from(width),
                outline,
                is_drawn: OnceCell::new(),
            });
        }
    }
}

impl<'a> Device<'a> for Probe {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {
        self.is_expected &= !matches!(run.writing_mode(), WritingMode::Vertical);
        for glyph in run.glyphs() {
            self.glyph(glyph);
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Шрифты страницы, которые уже спрашивали.
#[derive(Default)]
pub(super) struct Alphabets {
    known: HashMap<(usize, Vec<u8>), Option<Rc<Alphabet>>>,
}

impl Alphabets {
    /// `font` — имя шрифта слоя с косой чертой, как в потоке.
    pub fn get(&mut self, trace: &Trace<'_>, layer: usize, font: &[u8]) -> Option<Rc<Alphabet>> {
        let key = (layer, font.to_vec());
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        let found = probe(trace, layer, font).map(Rc::new);
        self.known.insert(key, found.clone());
        found
    }

    /// Шрифты слоя того же начертания, что и этот: файл мог сохранить их по
    /// частям.
    pub fn relatives(trace: &Trace<'_>, layer: usize, font: &[u8]) -> Vec<Vec<u8>> {
        let fonts = &trace.layers[layer].resources.fonts;
        let face = |name: &[u8]| {
            let dict = fonts.get::<Dict<'_>>(name)?;
            let base = dict.get::<Name<'_>>("BaseFont")?;
            let base = base.as_ref();
            // Перед именем части стоят шесть букв и плюс.
            Some(match base.get(6) {
                Some(b'+') => base[7..].to_vec(),
                _ => base.to_vec(),
            })
        };
        let plain = plain_name(font);
        let Some(own) = face(&plain) else {
            return Vec::new();
        };
        let names = fonts.keys().map(|name| name.as_ref().to_vec());
        let mut names: Vec<Vec<u8>> = names
            .filter(|name| *name != plain && face(name).as_ref() == Some(&own))
            .collect();
        names.sort();
        let written = names.iter().map(|name| crate::syntax::name(name));
        written.map(String::into_bytes).collect()
    }
}

fn probe(trace: &Trace<'_>, layer: usize, font: &[u8]) -> Option<Alphabet> {
    let resources = &trace.layers[layer].resources;
    let dict = resources.fonts.get::<Dict<'_>>(plain_name(font))?;
    let subtype = dict.get::<Name<'_>>("Subtype")?;
    let bytes = if subtype.as_ref() == b"Type0" { 2 } else { 1 };
    let mut content = b"BT ".to_vec();
    content.extend_from_slice(font);
    content.extend_from_slice(b" 1 Tf ");
    let count: u32 = if bytes == 2 { 0x1_0000 } else { 0x100 };
    for from in (0..count).step_by(256) {
        content.push(b'<');
        for code in from..from + 256 {
            let digits = match bytes {
                2 => format!("{code:04X}"),
                _ => format!("{code:02X}"),
            };
            content.extend_from_slice(digits.as_bytes());
        }
        content.extend_from_slice(b"> Tj ");
    }
    content.extend_from_slice(b"ET");
    let settings = InterpreterSettings::default();
    let mut context = Context::new(
        Affine::IDENTITY,
        trace.area,
        &trace.cache,
        trace.xref,
        settings,
    );
    let mut probe = Probe {
        codes: HashMap::new(),
        next: 0,
        is_expected: true,
    };
    interpret(
        TypedIter::new(&content),
        resources,
        &mut context,
        &mut probe,
    );
    let is_whole = probe.is_expected && probe.next == count;
    is_whole.then_some(Alphabet {
        bytes,
        codes: probe.codes,
    })
}
