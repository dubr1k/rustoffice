//! Какой шрифт нарисовал букву и под каким номером она в нём стоит. egui
//! передаёт только символ и его место, поэтому выбор шрифта и подстановки
//! букв повторяются здесь по тем же правилам.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::text::{FontDefinitions, FontTweak, VariationCoords};
use egui::{Context, FontFamily};
use harfrust::{Buffer, Direction, Font, ShapeOptions, ShaperFont};
use ro_paper::Face;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};

/// Запрет встраивания в поле `fsType`.
const RESTRICTED: u16 = 0x0002;
/// Любое из разрешений, которое сильнее запрета.
const ALLOWED: u16 = 0x000C;

/// Буква после подстановок. Длины в долях размера шрифта.
pub(crate) struct Shaped {
    pub id: u32,
    /// Начало символов этой буквы в тексте, в байтах.
    pub cluster: usize,
    pub advance: f32,
    pub shift: [f32; 2],
}

/// Шрифт с настройками показа.
pub(crate) struct Source {
    pub face: Arc<Face>,
    pub scale: f32,
    /// Сдвиг вниз в долях размера и в пунктах.
    pub drop: (f32, f32),
    font: Font,
}

type Key = (Arc<str>, Vec<([u8; 4], u32)>);

#[derive(Default)]
pub(crate) struct Library {
    definitions: FontDefinitions,
    /// Чем нарисован символ семейства.
    chosen: HashMap<(FontFamily, char), Option<Arc<str>>>,
    sources: HashMap<Key, Option<Arc<Source>>>,
}

impl Library {
    /// Сверяет список шрифтов с окном. Новые добавляются по ходу показа.
    pub fn update(&mut self, ctx: &Context) {
        let definitions = ctx.fonts(|fonts| fonts.definitions().clone());
        if definitions != self.definitions {
            self.definitions = definitions;
            self.chosen.clear();
            self.sources.clear();
        }
    }

    /// Шрифт символа: первый в семействе, где он есть.
    pub fn source(
        &mut self,
        family: &FontFamily,
        symbol: char,
        coords: &VariationCoords,
    ) -> Option<Arc<Source>> {
        let key = (family.clone(), symbol);
        let name = match self.chosen.get(&key) {
            Some(known) => known.clone(),
            None => {
                let found = self.find(family, symbol);
                self.chosen.insert(key, found.clone());
                found
            }
        }?;
        let data = Arc::clone(self.definitions.font_data.get(&*name)?);
        // Собственные настройки шрифта слабее заданных в тексте.
        let mut axes: Vec<([u8; 4], f32)> = Vec::new();
        for (tag, value) in data.tweak.coords.as_ref().iter().chain(coords.as_ref()) {
            let tag = tag.to_be_bytes();
            axes.retain(|(known, _)| *known != tag);
            axes.push((tag, *value));
        }
        let bits = axes.iter().map(|(tag, value)| (*tag, value.to_bits()));
        let entry = self.sources.entry((name, bits.collect()));
        let source = entry.or_insert_with(|| {
            open(
                Face {
                    data: Arc::clone(&data.font),
                    index: data.index,
                    axes,
                    may_embed: true,
                },
                &data.tweak,
            )
            .map(Arc::new)
        });
        source.clone()
    }

    fn find(&self, family: &FontFamily, symbol: char) -> Option<Arc<str>> {
        let names = self.definitions.families.get(family)?;
        let has_symbol = |name: &&String| {
            let data = self.definitions.font_data.get(*name);
            let font =
                data.and_then(|data| FontRef::from_index((*data.font).as_ref(), data.index).ok());
            font.is_some_and(|font| font.charmap().map(symbol).is_some())
        };
        names
            .iter()
            .find(has_symbol)
            .map(|name| name.as_str().into())
    }
}

fn open(mut face: Face, tweak: &FontTweak) -> Option<Source> {
    let bytes = Arc::clone(&face.data);
    let mut font = Font::new(harfrust::font::Blob::from(Arc::clone(&bytes)), face.index)?;
    let own = FontRef::from_index((*bytes).as_ref(), face.index).ok()?;
    face.may_embed = own.os2().map_or(true, |table| {
        let kind = table.fs_type();
        kind & RESTRICTED == 0 || kind & ALLOWED != 0
    });
    if !face.axes.is_empty() {
        let axes = face.axes.iter();
        let axes = axes.map(|(tag, value)| (harfrust::Tag::new(tag), *value));
        font = font.instance_builder().variations(axes).build();
    }
    Some(Source {
        face: Arc::new(face),
        scale: tweak.scale,
        drop: (tweak.y_offset_factor, tweak.y_offset),
        font,
    })
}

impl Source {
    /// Буквы текста одного шрифта. `None` — письмо справа налево: egui
    /// раскладывает его по-своему, и соответствие символам не определено.
    pub fn shape(&self, text: &str) -> Option<Vec<Shaped>> {
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        if buffer.direction() != Direction::LeftToRight {
            return None;
        }
        let font = ShaperFont::new(&self.font);
        harfrust::shape(&font, &mut buffer, ShapeOptions::new()).ok()?;
        let unit = 1.0 / self.units();
        let infos = buffer.glyph_infos().iter();
        let glyphs = infos
            .zip(buffer.glyph_positions())
            .map(|(info, place)| Shaped {
                id: info.glyph_id,
                cluster: info.cluster as usize,
                advance: place.x_advance as f32 * unit,
                shift: [place.x_offset as f32 * unit, place.y_offset as f32 * unit],
            });
        Some(glyphs.collect())
    }

    fn units(&self) -> f32 {
        let font = FontRef::from_index((*self.face.data).as_ref(), self.face.index);
        let units = font.ok().and_then(|font| font.head().ok());
        units.map_or(1000.0, |head| f32::from(head.units_per_em()).max(1.0))
    }

    /// Номер буквы без подстановок.
    pub fn plain(&self, symbol: char) -> Option<u32> {
        let font = FontRef::from_index((*self.face.data).as_ref(), self.face.index).ok()?;
        font.charmap().map(symbol).map(|glyph| glyph.to_u32())
    }
}
