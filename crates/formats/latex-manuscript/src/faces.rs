//! Начертания и кегли.

use ro_manuscript::{Script, TextLook, Underline};

use crate::engine::Engine;
use crate::token::{Kind, Token};

const SIZES: [&str; 10] = [
    "tiny",
    "scriptsize",
    "footnotesize",
    "small",
    "normalsize",
    "large",
    "Large",
    "LARGE",
    "huge",
    "Huge",
];

/// Шрифты и основной кегль документа.
pub(crate) struct Faces {
    pub serif: String,
    pub sans: String,
    pub mono: String,
    pub base: f32,
}

impl Default for Faces {
    fn default() -> Self {
        Self {
            serif: "Times New Roman".to_owned(),
            sans: "Arial".to_owned(),
            mono: "Courier New".to_owned(),
            base: 10.0,
        }
    }
}

impl Faces {
    /// Кегль команды размера. Ступени зависят от основного кегля.
    pub fn size(&self, name: &str) -> Option<f32> {
        let step = SIZES.iter().position(|own| *own == name)?;
        let steps = match self.base {
            base if (10.5..11.5).contains(&base) => {
                [6.0, 8.0, 9.0, 10.0, 11.0, 12.0, 14.5, 17.5, 20.5, 25.0]
            }
            base if (11.5..12.5).contains(&base) => {
                [6.0, 8.0, 10.0, 11.0, 12.0, 14.5, 17.5, 20.5, 25.0, 25.0]
            }
            _ => [5.0, 7.0, 8.0, 9.0, 10.0, 12.0, 14.5, 17.5, 20.5, 25.0],
        };
        let factor = match self.base {
            base if (9.5..12.5).contains(&base) => 1.0,
            base => base / 10.0,
        };
        Some(steps[step] * factor)
    }
}

pub(crate) fn half_points(size: f32) -> u16 {
    (size * 2.0).round().clamp(2.0, 600.0) as u16
}

impl Engine<'_> {
    /// Кегль в этом месте, в пунктах.
    pub(crate) fn size(&self) -> f64 {
        match self.scope.look.half_points {
            Some(own) => f64::from(own) / 2.0,
            None => f64::from(self.faces.base),
        }
    }

    pub(crate) fn face_command(&mut self, name: &str) -> bool {
        if let Some(size) = self.faces.size(name) {
            let is_usual = name == "normalsize";
            self.scope.look.half_points = (!is_usual).then(|| half_points(size));
            return true;
        }
        let around = match name {
            "textbf" => "bfseries",
            "textmd" => "mdseries",
            "textit" => "itshape",
            "textsl" => "slshape",
            "emph" => "em",
            "textup" => "upshape",
            "textsc" => "scshape",
            "texttt" => "ttfamily",
            "textsf" => "sffamily",
            "textrm" => "rmfamily",
            "textnormal" => "normalfont",
            "textsuperscript" | "up" => "\u{1}above",
            "textsubscript" => "\u{1}below",
            "underline" | "uline" | "underbar" => "\u{1}underline",
            "uuline" => "\u{1}double",
            "uwave" => "\u{1}wave",
            "sout" | "st" => "\u{1}strike",
            "MakeUppercase" | "uppercase" => "\u{1}upper",
            "so" | "textls" => "\u{1}spaced",
            _ => "",
        };
        if !around.is_empty() {
            self.wrap(around);
            return true;
        }
        let faces = &self.faces;
        let look = &mut self.scope.look;
        match name {
            "bfseries" => look.bold = Some(true),
            "mdseries" => look.bold = Some(false),
            "itshape" | "slshape" => look.italic = Some(true),
            "upshape" => (look.italic, look.small_caps) = (Some(false), Some(false)),
            "scshape" => look.small_caps = Some(true),
            "em" => look.italic = Some(look.italic != Some(true)),
            "ttfamily" => look.font = Some(faces.mono.clone()),
            "sffamily" => look.font = Some(faces.sans.clone()),
            "rmfamily" => look.font = Some(faces.serif.clone()),
            "normalfont" => {
                (look.font, look.bold, look.italic, look.small_caps) = (None, None, None, None);
            }
            // Прежние команды отменяли всё остальное.
            "bf" | "it" | "sl" | "tt" | "sf" | "rm" | "sc" => {
                let own = match name {
                    "bf" => TextLook {
                        bold: Some(true),
                        ..TextLook::default()
                    },
                    "it" | "sl" => TextLook {
                        italic: Some(true),
                        ..TextLook::default()
                    },
                    "sc" => TextLook {
                        small_caps: Some(true),
                        ..TextLook::default()
                    },
                    "tt" => TextLook {
                        font: Some(faces.mono.clone()),
                        ..TextLook::default()
                    },
                    "sf" => TextLook {
                        font: Some(faces.sans.clone()),
                        ..TextLook::default()
                    },
                    _ => TextLook::default(),
                };
                (look.font, look.bold) = (own.font, own.bold);
                (look.italic, look.small_caps) = (own.italic, own.small_caps);
            }
            "\u{1}above" => look.script = Some(Script::Above),
            "\u{1}below" => look.script = Some(Script::Below),
            "\u{1}underline" => look.underline = Some(Underline::Single),
            "\u{1}double" => look.underline = Some(Underline::Double),
            "\u{1}wave" => look.underline = Some(Underline::Wave),
            "\u{1}strike" => look.strike = Some(true),
            "\u{1}upper" => look.caps = Some(true),
            "\u{1}spaced" => look.spacing = Some(60),
            "fontsize" => {
                let size = self.required();
                self.required();
                let size = self.amount(&size);
                if size > 0.0 {
                    self.scope.look.half_points = Some(half_points(size as f32));
                }
            }
            "fontfamily" => {
                let own = self.name();
                let faces = &self.faces;
                self.scope.look.font = match own.as_str() {
                    "phv" | "cmss" | "lmss" => Some(faces.sans.clone()),
                    "pcr" | "cmtt" | "lmtt" => Some(faces.mono.clone()),
                    _ => None,
                };
            }
            "setmainfont" | "setromanfont" | "setsansfont" | "setmonofont" => {
                self.optional();
                let own = self.name();
                self.optional();
                if !own.is_empty() {
                    match name {
                        "setsansfont" => self.faces.sans = own,
                        "setmonofont" => self.faces.mono = own,
                        _ => self.faces.serif = own,
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// Команда с аргументом — то же, что команда без него внутри группы.
    fn wrap(&mut self, name: &str) {
        let place = self.place;
        let mut tokens = vec![Token::new(Kind::Open, place), Token::command(name, place)];
        tokens.extend(self.required());
        tokens.push(Token::new(Kind::Close, place));
        self.mouth.push(tokens);
    }
}
