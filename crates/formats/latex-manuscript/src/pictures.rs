//! Рисунки из файлов проекта.

use std::sync::Arc;

use ro_manuscript::{Picture, Piece, Place};

use crate::NoticeKind;
use crate::engine::Engine;
use crate::measure::twips;
use crate::token::{Token, source};

/// Расширения, которые пробует `\includegraphics`, когда имя без него.
const EXTENSIONS: [&str; 9] = [
    "pdf", "png", "jpg", "jpeg", "eps", "gif", "bmp", "tiff", "emf",
];
/// Точек на дюйм, если их число неизвестно: так считает TeX.
const DENSITY: f64 = 72.0;
/// Пунктов TeX в дюйме.
const INCH: f64 = 72.27;

/// Что попросили настройки `\includegraphics`.
#[derive(Debug, Clone, Default)]
struct Wish {
    width: Option<f64>,
    height: Option<f64>,
    scale: Option<f64>,
    keeps_ratio: bool,
    /// Обрезка слева, снизу, справа и сверху.
    trim: Option<[f64; 4]>,
    is_clipped: bool,
    is_turned: bool,
    description: String,
}

impl Engine<'_> {
    pub(crate) fn picture_command(&mut self, name: &str) -> bool {
        match name {
            "includegraphics" | "epsfig" | "epsfbox" | "includesvg" => {
                let is_clipped = self.star();
                let mut options = self.optional().unwrap_or_default();
                // Прежняя запись: `\includegraphics[0,0][10,10]{…}`.
                if let Some(more) = self.optional() {
                    options = more;
                }
                let path = self.required();
                if !self.in_body {
                    return true;
                }
                let mut wish = self.wish(&options);
                wish.is_clipped |= is_clipped;
                let path = match name {
                    "epsfig" => {
                        wish = self.wish(&path);
                        let settings = self.settings(&path);
                        let file = settings
                            .into_iter()
                            .find(|(key, _)| key == "file" || key == "figure");
                        source(&file.and_then(|(_, value)| value).unwrap_or_default())
                    }
                    _ => self.flat(&path),
                };
                self.picture(&path, &wish);
            }
            "graphicspath" | "svgpath" => {
                let folders = self.required();
                let mut folder = String::new();
                let mut depth = 0;
                for symbol in source(&folders).chars() {
                    match symbol {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            let own = std::mem::take(&mut folder);
                            self.picture_folders.push(own.trim().to_owned());
                        }
                        symbol if depth > 0 => folder.push(symbol),
                        _ => {}
                    }
                }
            }
            "tikz" => {
                self.optional();
                match self.braced() {
                    Some(_) => {}
                    None => {
                        let is_end = |own: &Token| own.kind == crate::token::Kind::Char(';');
                        self.until(is_end);
                    }
                }
                self.drawing(name);
            }
            _ => return false,
        }
        true
    }

    /// Рисунки, которые чертят команды: выполнить их сборщик не может.
    pub(crate) fn begin_drawing(&mut self, name: &str) -> bool {
        let is_known = matches!(
            name,
            "tikzpicture"
                | "tikzcd"
                | "pgfpicture"
                | "pspicture"
                | "picture"
                | "asy"
                | "forest"
                | "circuitikz"
                | "chemfigure"
                | "tikzfigure"
        );
        if !is_known {
            return false;
        }
        self.mouth.raw(&format!("\\end{{{name}}}"));
        self.drawing(name);
        self.close();
        true
    }

    /// Вместо чертежа остаётся его название: пропажа видна и на странице.
    fn drawing(&mut self, name: &str) {
        self.notice(NoticeKind::Drawing(name.to_owned()));
        self.write(&format!("[{name}]"));
    }

    fn wish(&mut self, options: &[Token]) -> Wish {
        let mut wish = Wish::default();
        for (key, value) in self.settings(options) {
            let value = value.unwrap_or_default();
            match key.as_str() {
                "width" => wish.width = Some(self.amount(&value)),
                "height" | "totalheight" => wish.height = Some(self.amount(&value)),
                "scale" => wish.scale = Some(self.amount(&value)),
                "keepaspectratio" => wish.keeps_ratio = source(&value) != "false",
                "clip" => wish.is_clipped = source(&value) != "false",
                "trim" | "viewport" => {
                    let text = source(&value);
                    let mut parts = text.split_whitespace().map(|own| {
                        let own = crate::token::plain(own, self.place);
                        let is_number = own.last().is_some_and(|own| {
                            matches!(own.kind, crate::token::Kind::Char('0'..='9'))
                        });
                        // Без единицы это большие пункты, их в дюйме 72.
                        self.amount(&own) * if is_number { INCH / 72.0 } else { 1.0 }
                    });
                    let mut part = || parts.next().unwrap_or(0.0).max(0.0);
                    let all = [part(), part(), part(), part()];
                    wish.trim = (key == "trim").then_some(all);
                }
                "angle" => wish.is_turned = self.amount(&value) % 360.0 != 0.0,
                "alt" => wish.description = self.flat(&value),
                _ => {}
            }
        }
        wish
    }

    /// Файл рисунка: имя в проекте и содержимое.
    fn find_picture(&self, path: &str) -> Option<(String, Vec<u8>)> {
        let path = path.trim().trim_matches('"').replace('\\', "/");
        let path = path.trim_start_matches("./");
        if path.is_empty() {
            return None;
        }
        let folders = self.picture_folders.iter().map(String::as_str);
        for folder in std::iter::once("").chain(folders) {
            let folder = folder.trim_start_matches("./").trim_end_matches('/');
            let base = match folder {
                "" => path.to_owned(),
                folder => format!("{folder}/{path}"),
            };
            let more = EXTENSIONS.iter().map(|own| format!("{base}.{own}"));
            let mut names = std::iter::once(base.clone()).chain(more);
            let found = names.find(|name| self.supply.has(name));
            if let Some(name) = found
                && let Some(data) = self.supply.bytes(&name)
            {
                return Some((name, data));
            }
        }
        None
    }

    fn picture(&mut self, path: &str, wish: &Wish) {
        let Some((name, mut data)) = self.find_picture(path) else {
            self.notice(NoticeKind::File(path.to_owned()));
            return self.write(&format!("[{path}]"));
        };
        // Страница PDF приходит изображением со своим размером в пунктах.
        let mut size = None;
        if data.starts_with(b"%PDF") {
            match self.supply.page(&data) {
                Some(page) => {
                    size = Some((page.width, page.height));
                    data = page.data;
                }
                None => {
                    self.notice(NoticeKind::Picture(name));
                    return self.write(&format!("[{path}]"));
                }
            }
        }
        let Some(extension) = Picture::sniff(&data) else {
            self.notice(NoticeKind::Picture(name));
            return self.write(&format!("[{path}]"));
        };
        let natural = size.or_else(|| {
            let (width, height) = ro_codecs::raster::pixels(&data)?;
            Some((
                f64::from(width) / DENSITY * INCH,
                f64::from(height) / DENSITY * INCH,
            ))
        });
        let (width, height) = natural.unwrap_or((200.0, 150.0));
        let trim = wish.trim.filter(|_| wish.is_clipped);
        let [left, bottom, right, top] = trim.unwrap_or_default();
        let whole = (width, height);
        let width = (width - left - right).max(whole.0 * 0.01);
        let height = (height - top - bottom).max(whole.1 * 0.01);
        let (mut width, mut height) = sized((width, height), wish);
        // Шире строки рисунок ушёл бы за край листа.
        let room = crate::measure::points(self.width());
        let tall = self.length("textheight").unwrap_or(550.0) * 0.95;
        let fit = (room / width).min(tall / height).min(1.0);
        (width, height) = (width * fit, height * fit);
        if wish.is_turned {
            self.notice(NoticeKind::Approximate("includegraphics[angle]".to_owned()));
        }
        let part = |own: f64, of: f64| (own / of * 1000.0).clamp(0.0, 990.0).round() as i32;
        let picture = Picture {
            data: Arc::from(data),
            extension,
            width: twips(width).max(20),
            height: twips(height).max(20),
            crop: [
                part(left, whole.0),
                part(top, whole.1),
                part(right, whole.0),
                part(bottom, whole.1),
            ],
            description: wish.description.clone(),
            place: Place::Inline,
        };
        self.piece(Piece::Picture(picture));
    }
}

/// Размер по настройкам: одна сторона тянет за собой другую.
fn sized((width, height): (f64, f64), wish: &Wish) -> (f64, f64) {
    let ratio = height / width;
    let scale = wish.scale.filter(|own| *own > 0.0).unwrap_or(1.0);
    let positive = |own: Option<f64>| own.filter(|own| *own > 0.0);
    match (positive(wish.width), positive(wish.height)) {
        (Some(width), Some(height)) if wish.keeps_ratio => {
            let width = width.min(height / ratio);
            (width, width * ratio)
        }
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, width * ratio),
        (None, Some(height)) => (height / ratio, height),
        (None, None) => (width * scale, height * scale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_side_keeps_the_ratio() {
        let wish = |width, height, keeps_ratio| Wish {
            width,
            height,
            keeps_ratio,
            ..Wish::default()
        };
        let own = (200.0, 100.0);
        assert_eq!(sized(own, &wish(Some(50.0), None, false)), (50.0, 25.0));
        assert_eq!(sized(own, &wish(None, Some(50.0), false)), (100.0, 50.0));
        let both = wish(Some(50.0), Some(50.0), true);
        assert_eq!(sized(own, &both), (50.0, 25.0));
        assert_eq!(sized(own, &wish(None, None, false)), own);
    }
}
