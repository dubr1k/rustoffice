//! Набор и удаление текста.

use ro_writer::{OBJECT, TextFormat};

use super::super::script::{literal, pieces};
use super::format::font;
use super::{Scribe, Step};
use crate::word::locate;

impl Scribe {
    /// Заменяет `gone` знаков с места `start` текстом.
    pub(super) fn replace(
        &mut self,
        step: &Step<'_>,
        start: usize,
        gone: usize,
        text: &[char],
    ) -> Option<()> {
        // Рисунок, сноску и формулу набрать нельзя.
        if text.contains(&OBJECT) {
            return None;
        }
        if gone == 1 && text.is_empty() && self.at == Some((start + 1, start + 1)) {
            self.script.code("Selection.TypeBackspace");
            self.at = Some((start, start));
            return Some(());
        }
        self.select(start, start + gone);
        if text.is_empty() {
            self.script
                .code("Selection.Delete Unit:=wdCharacter, Count:=1");
            self.at = Some((start, start));
            return Some(());
        }
        // Текст продолжает оформление знака перед курсором.
        let before = locate(&step.was, start);
        let own = step.was.paragraph(before.paragraph).ok()?;
        let mut known = own.content.format_before(before.offset);
        let mut run = String::new();
        for (gap, letter) in text.iter().enumerate() {
            if *letter == '\r' {
                self.print(&mut run);
                self.script.code("Selection.TypeParagraph");
                continue;
            }
            let mut format = self.format_at(step, start + gap)?;
            if format.link.is_some() && format.link != known.link {
                return None;
            }
            // Остальное, чего не видно, программа сама ставит при наборе.
            format.link.clone_from(&known.link);
            format.revision.clone_from(&known.revision);
            format.comments.clone_from(&known.comments);
            format.bookmarks.clone_from(&known.bookmarks);
            format.control.clone_from(&known.control);
            if format != known {
                self.print(&mut run);
                let was = step.now.text_format(own, &known);
                let lines = font(
                    (&known, &was),
                    (&format, &step.now.text_format(own, &format)),
                )?;
                self.script.with("Selection.Font", &lines);
                known = format;
            }
            run.push(*letter);
        }
        self.print(&mut run);
        let end = start + text.len();
        self.at = Some((end, end));
        Some(())
    }

    fn print(&mut self, run: &mut String) {
        for part in pieces(run) {
            self.script
                .code(format!("Selection.TypeText Text:={}", literal(part)));
        }
        run.clear();
    }

    fn format_at(&self, step: &Step<'_>, at: usize) -> Option<TextFormat> {
        let place = locate(step.now, at);
        let own = step.now.paragraph(place.paragraph).ok()?;
        Some(own.content.format_after(place.offset))
    }
}
