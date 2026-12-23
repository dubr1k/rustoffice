//! Рисунки, надписи и фигуры.

use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_codecs::{base64, raster};
use ro_i18n::Phrase;
use ro_manuscript::{Picture, Piece, Place as Position, Wrap};
use ro_odf::Look;
use ro_odf::units::{points, twips};

use super::inline::Strand;
use super::{Place, Reader};

const SHAPES: Phrase = Phrase::new(
    "Фигуры не перенесены, от них остался текст",
    "Shapes were not carried over, only their text remains",
);

impl Reader<'_> {
    pub(super) fn shape(&mut self, place: Place<'_>, node: NodeId, strand: &mut Strand) {
        let part = place.part;
        match part.name(node) {
            ("draw", "frame") => self.frame(place, node, strand),
            // Ссылка вокруг рисунка и группа.
            ("draw", "a") => {
                for child in part.elements(node) {
                    self.shape(place.inside(), child, strand);
                }
            }
            ("draw", "g") => {
                self.notice(SHAPES);
                if place.depth < ro_manuscript::MAX_DEPTH {
                    for child in part.elements(node) {
                        self.shape(place.inside(), child, strand);
                    }
                }
            }
            _ => {
                self.notice(SHAPES);
                self.flow(place.inside(), node, &mut strand.after);
            }
        }
    }

    fn frame(&mut self, place: Place<'_>, node: NodeId, strand: &mut Strand) {
        let part = place.part;
        if let Some(text) = part.child(node, "draw:text-box") {
            self.notice(Phrase::new(
                "Текст надписей стоит после своего абзаца",
                "Text box content is placed after its paragraph",
            ));
            return self.flow(place.inside(), text, &mut strand.after);
        }
        let is_object = part.child(node, "draw:object").is_some()
            || part.child(node, "draw:object-ole").is_some();
        if is_object {
            self.notice(Phrase::new(
                "Формулы, диаграммы и объекты перенесены рисунками",
                "Formulas, charts and objects were carried over as pictures",
            ));
        }
        // Картинок может быть несколько, например SVG и его копия в PNG.
        let mut images = part.children(node, "draw:image");
        let found = images.find_map(|image| {
            let data = self.data(place, image)?;
            Some((Picture::sniff(&data)?, data))
        });
        let Some((extension, data)) = found else {
            return self.notice(Phrase::new(
                "Часть рисунков не перенесена: они лежат в другом файле или в неизвестном формате",
                "Some pictures were not carried over: they are in another file or in an unknown format",
            ));
        };
        let name = part.attribute(node, "draw:style-name");
        let look = self
            .file
            .styles
            .look(place.scope, "graphic", name.as_deref());
        let natural = raster::pixels(&data).map(|(width, height)| {
            // Точек на дюйм по умолчанию 96.
            let side = |pixels: u32| f64::from(pixels.min(100_000)) * 15.0;
            (side(width), side(height))
        });
        let length = |name: &str| part.attribute(node, name).as_deref().and_then(twips);
        let (width, height) = natural.unwrap_or((2880.0, 2880.0));
        let caption = ["svg:desc", "svg:title"];
        let mut caption = caption.iter().filter_map(|name| part.child(node, name));
        let picture = Picture {
            width: length("svg:width").unwrap_or(width as i32).max(1),
            height: length("svg:height").unwrap_or(height as i32).max(1),
            crop: natural.map_or([0; 4], |natural| crop(&look, natural)),
            description: caption
                .next()
                .map_or_else(String::new, |node| part.text(node).trim().to_owned()),
            place: position(
                part.attribute(node, "text:anchor-type").as_deref(),
                &look,
                [length("svg:x"), length("svg:y")],
            ),
            extension,
            data,
        };
        strand.paragraph.pieces.push(Piece::Picture(picture));
        strand.is_after_space = false;
    }

    fn data(&self, place: Place<'_>, image: NodeId) -> Option<Arc<[u8]>> {
        let part = place.part;
        if let Some(inner) = part.child(image, "office:binary-data") {
            let text = part.text(inner);
            return base64::decode(&text).map(Arc::from);
        }
        let address = part.attribute(image, "xlink:href")?;
        self.file.resource(&address).map(Arc::from)
    }
}

fn position(anchor: Option<&str>, look: &Look, [left, top]: [Option<i32>; 2]) -> Position {
    if anchor == Some("as-char") {
        return Position::Inline;
    }
    let wrap = match look.get("graphic", "style:wrap") {
        Some("none") => Wrap::Above,
        Some("run-through") => match look.get("graphic", "style:run-through") {
            Some("background") => Wrap::Behind,
            _ => Wrap::Front,
        },
        _ => Wrap::Around,
    };
    Position::Floating {
        left: left.unwrap_or_default(),
        top: top.unwrap_or_default(),
        wrap,
    }
}

/// Обрезка вида `rect(сверху, справа, снизу, слева)` в тысячных долях.
fn crop(look: &Look, (width, height): (f64, f64)) -> [i32; 4] {
    let clip = look.get("graphic", "fo:clip").unwrap_or_default();
    let inner = clip
        .strip_prefix("rect(")
        .and_then(|rest| rest.strip_suffix(')'));
    let Some(inner) = inner else {
        return [0; 4];
    };
    let words = inner.split([',', ' ']).filter(|word| !word.is_empty());
    let sides: Vec<f64> = words
        .map(|word| points(word).unwrap_or_default() * 20.0)
        .collect();
    let [top, right, bottom, left] = sides[..] else {
        return [0; 4];
    };
    let share =
        |size: f64, whole: f64| (size / whole.max(1.0) * 1000.0).clamp(-900.0, 900.0) as i32;
    [
        share(left, width),
        share(top, height),
        share(right, width),
        share(bottom, height),
    ]
}
