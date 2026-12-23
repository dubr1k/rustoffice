//! Рисунки: байты записаны цифрами или подряд.

use ro_codecs::raster;
use ro_i18n::Phrase;
use ro_manuscript::{Picture, Piece, Place, Wrap};

use super::Reader;
use super::state::Dest;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Unknown,
    /// PNG, JPEG или EMF: вид виден по содержимому.
    Whole,
    Metafile,
    Bitmap,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Shot {
    pub data: Vec<u8>,
    half: Option<u8>,
    kind: Kind,
    /// Размер исходника и желаемый размер.
    source: [i32; 2],
    goal: [i32; 2],
    scale: [Option<i32>; 2],
    /// Обрезка слева, сверху, справа и снизу.
    crop: [i32; 4],
}

/// Рамка фигуры, внутри которой стоит рисунок.
#[derive(Debug, Clone, Default)]
pub(super) struct Frame {
    /// Лево, верх, право и низ.
    sides: [i32; 4],
    wrap: i32,
    is_behind: bool,
    pub has_picture: bool,
    /// Имя свойства, значение которого читается.
    pub property: String,
}

impl Shot {
    pub fn digits(&mut self, text: &[u8]) {
        for symbol in text {
            let Some(digit) = char::from(*symbol).to_digit(16) else {
                continue;
            };
            let digit = digit as u8;
            match self.half.take() {
                Some(high) => self.data.push(high << 4 | digit),
                None => self.half = Some(digit),
            }
        }
    }

    fn finish(self) -> Option<Picture> {
        // Без желаемого размера остаётся исходный: пикселы или сотые доли мм.
        let unit = match self.kind {
            Kind::Metafile => |side: i32| (f64::from(side) * 0.567).round() as i32,
            _ => |side: i32| side.saturating_mul(15),
        };
        let mut goal = self.goal;
        for (side, source) in goal.iter_mut().zip(self.source) {
            if *side <= 0 {
                *side = unit(source);
            }
            if *side <= 0 {
                *side = 1440;
            }
        }
        let data = match self.kind {
            Kind::Metafile => raster::placeable(&self.data, goal[0], goal[1]),
            Kind::Bitmap => raster::bitmap(&self.data)?,
            Kind::Whole | Kind::Unknown => self.data,
        };
        let crop = std::array::from_fn(|side| {
            let whole = i64::from(goal[side % 2]);
            let part = i64::from(self.crop[side]) * 1000 / whole;
            part.clamp(-1000, 990) as i32
        });
        let size = |axis: usize| {
            let kept = 1000 - crop[axis] - crop[axis + 2];
            let scale = i64::from(self.scale[axis].filter(|scale| *scale > 0).unwrap_or(100));
            let side = i64::from(goal[axis]) * scale / 100 * i64::from(kept.max(10)) / 1000;
            side.clamp(1, 31_680) as i32
        };
        Some(Picture {
            extension: Picture::sniff(&data)?,
            width: size(0),
            height: size(1),
            data: data.into(),
            crop,
            description: String::new(),
            place: Place::Inline,
        })
    }
}

impl Reader {
    pub(super) fn picture_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        if let Some(shape) = &mut self.shape {
            match word {
                "shpleft" => shape.sides[0] = number,
                "shptop" => shape.sides[1] = number,
                "shpright" => shape.sides[2] = number,
                "shpbottom" => shape.sides[3] = number,
                "shpwr" => shape.wrap = number,
                "shpfblwtxt" => shape.is_behind = number == 1,
                _ => {}
            }
        }
        if self.state.dest != Dest::Picture {
            return false;
        }
        let shot = &mut self.picture;
        match word {
            "pngblip" | "jpegblip" | "emfblip" => shot.kind = Kind::Whole,
            "wmetafile" => shot.kind = Kind::Metafile,
            "dibitmap" => shot.kind = Kind::Bitmap,
            "picw" => shot.source[0] = number,
            "pich" => shot.source[1] = number,
            "picwgoal" => shot.goal[0] = number,
            "pichgoal" => shot.goal[1] = number,
            "picscalex" => shot.scale[0] = value,
            "picscaley" => shot.scale[1] = value,
            "piccropl" => shot.crop[0] = number,
            "piccropt" => shot.crop[1] = number,
            "piccropr" => shot.crop[2] = number,
            "piccropb" => shot.crop[3] = number,
            _ => {}
        }
        true
    }

    pub(super) fn finish_picture(&mut self) {
        let shot = std::mem::take(&mut self.picture);
        // У фигуры рисунками бывают и заливки, нужен только сам рисунок.
        if self
            .shape
            .as_ref()
            .is_some_and(|shape| shape.property != "pib")
        {
            return;
        }
        let Some(mut picture) = shot.finish() else {
            self.notice(Phrase::new(
                "Часть рисунков повреждена или записана в неизвестном виде",
                "Some pictures are damaged or stored in an unknown form",
            ));
            return;
        };
        if let Some(shape) = &mut self.shape {
            shape.has_picture = true;
            let [left, top, right, bottom] = shape.sides;
            let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
            if width > 0 && height > 0 {
                (picture.width, picture.height) = (width, height);
            }
            picture.place = Place::Floating {
                left,
                top,
                wrap: match shape.wrap {
                    1 => Wrap::Above,
                    3 if shape.is_behind => Wrap::Behind,
                    3 => Wrap::Front,
                    _ => Wrap::Around,
                },
            };
        }
        self.flow().line.piece(Piece::Picture(picture));
    }
}
