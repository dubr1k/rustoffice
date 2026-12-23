//! Цвета текста: названные, заданные в документе и смешанные.

use std::collections::HashMap;

use crate::engine::Engine;
use crate::token::source;

type Color = [u8; 3];

/// Цвета пакета `xcolor`, известные без настройки.
const KNOWN: [(&str, Color); 23] = [
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("red", [255, 0, 0]),
    ("green", [0, 255, 0]),
    ("blue", [0, 0, 255]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("gray", [128, 128, 128]),
    ("darkgray", [64, 64, 64]),
    ("lightgray", [191, 191, 191]),
    ("brown", [191, 128, 64]),
    ("lime", [191, 255, 0]),
    ("olive", [128, 128, 0]),
    ("orange", [255, 128, 0]),
    ("pink", [255, 191, 191]),
    ("purple", [191, 0, 64]),
    ("teal", [0, 128, 128]),
    ("violet", [128, 0, 128]),
    ("ForestGreen", [0, 155, 85]),
    ("NavyBlue", [0, 110, 184]),
    ("Maroon", [175, 50, 53]),
    ("RoyalBlue", [0, 113, 188]),
];

#[derive(Default)]
pub(crate) struct Colors {
    own: HashMap<String, Color>,
}

impl Colors {
    /// Цвет по выражению: `red`, `blue!20`, `blue!20!black`.
    fn find(&self, text: &str) -> Option<Color> {
        let mut parts = text.trim().split('!');
        let mut color = self.named(parts.next()?.trim())?;
        while let Some(share) = parts.next() {
            let share = share.trim().parse::<f64>().ok()?.clamp(0.0, 100.0) / 100.0;
            let other = match parts.next() {
                Some(name) => self.named(name.trim())?,
                None => [255; 3],
            };
            color = std::array::from_fn(|index| {
                let mixed =
                    f64::from(color[index]) * share + f64::from(other[index]) * (1.0 - share);
                mixed.round() as u8
            });
        }
        Some(color)
    }

    fn named(&self, name: &str) -> Option<Color> {
        let known = || KNOWN.iter().find(|(own, _)| *own == name);
        let own = self.own.get(name).copied();
        own.or_else(|| known().map(|(_, color)| *color))
    }
}

/// Цвет по модели и числам.
fn model(model: &str, value: &str) -> Option<Color> {
    let numbers: Vec<f64> = value
        .split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect();
    let part = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(match (model.trim(), numbers.as_slice()) {
        ("rgb", [red, green, blue]) => [part(*red), part(*green), part(*blue)],
        ("RGB", [red, green, blue]) => [red, green, blue].map(|own| part(own / 255.0)),
        ("gray", [gray]) => [part(*gray); 3],
        ("cmyk", [cyan, magenta, yellow, black]) => {
            [cyan, magenta, yellow].map(|own| part((1.0 - own) * (1.0 - black)))
        }
        ("HTML", _) => {
            let number = u32::from_str_radix(value.trim().trim_start_matches('#'), 16).ok()?;
            let [_, red, green, blue] = number.to_be_bytes();
            [red, green, blue]
        }
        _ => return None,
    })
}

impl Engine<'_> {
    /// Цвет из аргументов команды: имя или модель с числами.
    pub(crate) fn color(&mut self) -> Option<Color> {
        let kind = self.optional().map(|own| source(&own));
        let value = self.required();
        let value = source(&value);
        match kind {
            Some(kind) => model(&kind, &value),
            None => self.colors.find(&value),
        }
    }

    pub(crate) fn color_command(&mut self, name: &str) -> bool {
        match name {
            "definecolor" | "providecolor" => {
                self.optional();
                let own = self.name();
                let kind = self.name();
                let value = self.required();
                if let Some(color) = model(&kind, &source(&value)) {
                    self.colors.own.insert(own, color);
                }
            }
            "colorlet" => {
                let own = self.name();
                let value = self.required();
                if let Some(color) = self.colors.find(&source(&value)) {
                    self.colors.own.insert(own, color);
                }
            }
            "color" => {
                let color = self.color();
                self.scope.look.color = color.or(self.scope.look.color);
            }
            "normalcolor" => self.scope.look.color = None,
            "textcolor" | "colorbox" | "hl" | "highlight" => {
                let color = match name {
                    "hl" | "highlight" => Some([255, 255, 0]),
                    _ => self.color(),
                };
                let text = self.required();
                // Группа закрывается сама, когда закончится текст.
                self.open("");
                match name {
                    "textcolor" => self.scope.look.color = color.or(self.scope.look.color),
                    _ => self.scope.look.background = color,
                }
                let mut tokens = text;
                tokens.push(crate::token::Token::new(
                    crate::token::Kind::Leave,
                    self.place,
                ));
                self.mouth.push(tokens);
            }
            "fcolorbox" => {
                self.color();
                let place = self.place;
                self.mouth
                    .back(crate::token::Token::command("colorbox", place));
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_mixed_like_in_xcolor() {
        let colors = Colors::default();
        assert_eq!(colors.find("blue!20"), Some([204, 204, 255]));
        assert_eq!(colors.find("red!50!black"), Some([128, 0, 0]));
        assert_eq!(model("HTML", "FF8000"), Some([255, 128, 0]));
        assert_eq!(colors.find("нет"), None);
    }
}
