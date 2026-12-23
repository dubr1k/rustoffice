//! Оформление символов.

use ro_manuscript::{Revision, RevisionKind, Script, TextLook, Underline, date, language};

use super::Reader;

impl Reader {
    /// Оформление после `\plain`.
    pub(super) fn plain(&self) -> TextLook {
        let font = self.sheet.default_font;
        let font = font.and_then(|font| self.sheet.fonts.get(&font));
        TextLook {
            font: font.map(|font| font.name.clone()),
            half_points: Some(24),
            ..TextLook::default()
        }
    }

    pub(super) fn character(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        let is_on = value != Some(0);
        let line = |kind: Underline| Some(if is_on { kind } else { Underline::None });
        let look = &mut self.state.text;
        match word {
            "plain" => {
                let revision = look.revision.take();
                self.state.text = self.plain();
                self.state.text.revision = revision;
                self.state.font = self.sheet.default_font;
            }
            "f" => {
                self.state.font = value;
                let font = value.and_then(|font| self.sheet.fonts.get(&font));
                look.font = font.map(|font| font.name.clone());
            }
            "fs" => look.half_points = Some(number.clamp(2, 3276) as u16),
            "cs" => {
                let style = self.sheet.styles.get(&(true, number));
                look.style = style.map(|raw| raw.style.id.clone());
            }
            "b" => look.bold = Some(is_on),
            "i" => look.italic = Some(is_on),
            "strike" => look.strike = Some(is_on),
            "striked" => look.double_strike = Some(is_on),
            "caps" => look.caps = Some(is_on),
            "scaps" => look.small_caps = Some(is_on),
            "v" => look.hidden = Some(is_on),
            "ul" => look.underline = line(Underline::Single),
            "ulw" => look.underline = line(Underline::Words),
            "uldb" => look.underline = line(Underline::Double),
            "ulth" => look.underline = line(Underline::Thick),
            "uld" | "ulthd" => look.underline = line(Underline::Dotted),
            "uldash" | "uldashd" | "uldashdd" | "ulldash" | "ulthdash" | "ulthdashd"
            | "ulthdashdd" | "ulthldash" => look.underline = line(Underline::Dashed),
            "ulwave" | "ulhwave" | "ululdbwave" => look.underline = line(Underline::Wave),
            "ulnone" => look.underline = Some(Underline::None),
            "super" => look.script = Some(if is_on { Script::Above } else { Script::Normal }),
            "sub" => look.script = Some(if is_on { Script::Below } else { Script::Normal }),
            "nosupersub" => look.script = Some(Script::Normal),
            "up" => look.raise = Some(value.unwrap_or(6)),
            "dn" => look.raise = Some(-value.unwrap_or(6)),
            "cf" => look.color = self.sheet.color(value),
            "highlight" | "chcbpat" | "cb" => look.background = self.sheet.color(value),
            "expndtw" => look.spacing = Some(number),
            // Старая запись считает в четвертях пункта.
            "expnd" => look.spacing = Some(number.saturating_mul(5)),
            "lang" => {
                let tag = u16::try_from(number).ok().and_then(language::tag);
                look.language = tag.map(str::to_owned);
            }
            "revised" | "deleted" => {
                let kind = match word {
                    "revised" => RevisionKind::Inserted,
                    _ => RevisionKind::Deleted,
                };
                look.revision = is_on.then(|| Revision {
                    kind,
                    author: String::new(),
                    date: String::new(),
                });
            }
            "revauth" | "revauthdel" => {
                let author = usize::try_from(number).ok();
                let author = author.and_then(|index| self.sheet.authors.get(index));
                if let Some(revision) = &mut look.revision {
                    revision.author = author.cloned().unwrap_or_default();
                }
            }
            "revdttm" | "revdttmdel" => {
                if let Some(revision) = &mut look.revision {
                    revision.date = date::from_packed(number as u32);
                }
            }
            _ => return false,
        }
        true
    }
}
