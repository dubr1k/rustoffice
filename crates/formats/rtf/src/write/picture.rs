//! Рисунки шестнадцатеричной записью.

use std::fmt::Write as _;

use ro_i18n::Phrase;
use ro_manuscript::{Picture, Place, Wrap};

use super::Writer;

/// Рамка метафайла, которой в RTF нет: размеры стоят в словах.
const FRAME: usize = 22;

impl Writer<'_> {
    pub(super) fn picture(&mut self, picture: &Picture) {
        let (word, data) = match picture.extension {
            "png" => ("pngblip", &picture.data[..]),
            "jpeg" => ("jpegblip", &picture.data[..]),
            "emf" => ("emfblip", &picture.data[..]),
            "wmf" => {
                let has_frame = picture.data.starts_with(&[0xD7, 0xCD]);
                let start = if has_frame { FRAME } else { 0 };
                ("wmetafile8", picture.data.get(start..).unwrap_or_default())
            }
            "bmp" => ("dibitmap0", picture.data.get(14..).unwrap_or_default()),
            _ => {
                self.notice(Phrase::new(
                    "Рисунки GIF и TIFF в RTF не хранятся и пропущены",
                    "RTF cannot hold GIF and TIFF pictures, they were left out",
                ));
                return;
            }
        };
        match picture.place {
            Place::Inline => self.shot(picture, word, data),
            Place::Floating { left, top, wrap } => {
                self.raw("{\\shp{\\*\\shpinst");
                self.word("shpleft", left);
                self.word("shptop", top);
                self.word("shpright", left.saturating_add(picture.width));
                self.word("shpbottom", top.saturating_add(picture.height));
                self.raw("\\shpfhdr0\\shpbxcolumn\\shpbypara");
                self.raw(match wrap {
                    Wrap::Around => "\\shpwr2\\shpwrk0\\shpfblwtxt0",
                    Wrap::Above => "\\shpwr1\\shpwrk0\\shpfblwtxt0",
                    Wrap::Front => "\\shpwr3\\shpwrk0\\shpfblwtxt0",
                    Wrap::Behind => "\\shpwr3\\shpwrk0\\shpfblwtxt1",
                });
                self.raw("{\\sp{\\sn shapeType}{\\sv 75}}{\\sp{\\sn pib}{\\sv ");
                self.shot(picture, word, data);
                self.raw("}}}}");
            }
        }
    }

    fn shot(&mut self, picture: &Picture, word: &str, data: &[u8]) {
        self.raw("{\\pict\\");
        self.raw(word);
        // Размер в словах относится к рисунку до обрезки.
        let whole = |side: i32, axis: usize| {
            let kept = 1000 - picture.crop[axis] - picture.crop[axis + 2];
            i64::from(side) * 1000 / i64::from(kept.max(10))
        };
        let goal = [whole(picture.width, 0), whole(picture.height, 1)];
        for (name, side) in ["picwgoal", "pichgoal"].iter().zip(goal) {
            self.word(name, side.clamp(1, 1 << 20) as i32);
        }
        for (side, name) in ["piccropl", "piccropt", "piccropr", "piccropb"]
            .iter()
            .enumerate()
        {
            let part = i64::from(picture.crop[side]) * goal[side % 2] / 1000;
            if part != 0 {
                self.word(name, part as i32);
            }
        }
        self.raw(" ");
        self.output.reserve(data.len() * 2);
        for byte in data {
            // Запись в строку не бывает неудачной.
            let _ = write!(self.output, "{byte:02x}");
        }
        self.raw("}");
    }
}
