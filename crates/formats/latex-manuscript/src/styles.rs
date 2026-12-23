//! Начало и конец сборки: стили документа и готовый результат.

use ro_manuscript::{
    Align, Block, Leading, Manuscript, Paragraph, ParagraphLook, Style, StyleKind, TextLook,
};

use crate::engine::Engine;
use crate::faces::half_points;
use crate::measure::twips;
use crate::{Composed, NoticeKind};

impl Engine<'_> {
    /// Читает документ целиком.
    pub(crate) fn document(&mut self, main: &str, text: &str) {
        let file = self.file(main);
        // Класс задаёт счётчики. Без него собирается отдельная глава.
        let has_document = text.contains("\\begin{document}");
        let has_class = text.contains("\\documentclass") || text.contains("\\documentstyle");
        if !has_class {
            let has_chapters = text.contains("\\chapter");
            self.class(if has_chapters { "book" } else { "" }, &[]);
        }
        if !has_document {
            self.start_document();
        }
        self.mouth.open(file, text.into(), false);
        self.run();
        self.is_over = false;
        self.close_all();
        self.settle_item();
        self.end_paragraph();
    }

    pub(crate) fn is_endless(&self) -> bool {
        self.notices
            .iter()
            .any(|own| own.kind == NoticeKind::Endless)
    }

    pub(crate) fn finish(mut self) -> Composed {
        self.in_body = true;
        let marks = std::mem::take(&mut self.flow.marks);
        if self.flow.blocks.is_empty() || !marks.is_empty() {
            let mut paragraph = self.paragraph();
            paragraph.pieces = marks;
            self.flow.blocks.push(Block::Paragraph(paragraph));
        }
        let mut blocks = std::mem::take(&mut self.flow.blocks);
        // Оглавление ставится перед абзацем, поэтому он должен там быть.
        let mut contents = std::mem::take(&mut self.contents);
        let mut shift = 0;
        for (at, _) in &mut contents {
            *at += shift;
            if !matches!(blocks.get(*at), Some(Block::Paragraph(_))) {
                let at = (*at).min(blocks.len());
                blocks.insert(at, Block::Paragraph(Paragraph::default()));
                for section in self.sections.iter_mut().filter(|own| own.end > at) {
                    section.end += 1;
                }
                shift += 1;
            }
        }
        let section = self.finished_section();
        let mut sections = std::mem::take(&mut self.sections);
        sections.push(section);
        let mut manuscript = Manuscript {
            text: TextLook {
                font: Some(self.faces.serif.clone()),
                half_points: Some(half_points(self.faces.base)),
                language: Some(self.page.tongue.tag().to_owned()),
                ..TextLook::default()
            },
            styles: self.styles(),
            lists: std::mem::take(&mut self.lists),
            blocks,
            sections,
            notes: std::mem::take(&mut self.notes),
            has_even: self.has_even_bands(),
            properties: std::mem::take(&mut self.properties),
            ..Manuscript::default()
        };
        // Сноска без текста: `\footnotemark`, к которому нет `\footnotetext`.
        for note in &mut manuscript.notes {
            if note.blocks.is_empty() {
                note.blocks.push(Block::Paragraph(Paragraph::default()));
            }
        }
        Composed {
            manuscript,
            notices: self.notices,
            files: self.files,
            places: self.places,
            contents,
        }
    }

    fn styles(&self) -> Vec<Style> {
        let line = |size: f64| Leading::AtLeast(twips(size * 1.2 * self.page.usual_stretch));
        let base = f64::from(self.faces.base);
        let own = |id: &str, name: &str, size: Option<&str>, look: ParagraphLook| {
            let size = size.and_then(|size| self.faces.size(size));
            Style {
                id: id.to_owned(),
                name: name.to_owned(),
                kind: StyleKind::Paragraph,
                parent: (id != "Normal").then(|| "Normal".to_owned()),
                next: None,
                text: TextLook {
                    half_points: size.map(half_points),
                    ..TextLook::default()
                },
                paragraph: ParagraphLook {
                    leading: size.map(|size| line(f64::from(size))),
                    ..look
                },
                is_default: id == "Normal",
            }
        };
        let mut normal = own("Normal", "Normal", None, ParagraphLook::default());
        normal.paragraph = ParagraphLook {
            align: Some(Align::Justify),
            before: Some(0),
            after: Some(0),
            first: Some(self.page.usual_first),
            leading: Some(line(base)),
            widow_control: Some(true),
            ..ParagraphLook::default()
        };
        let flat = ParagraphLook {
            first: Some(0),
            ..ParagraphLook::default()
        };
        let centered = ParagraphLook {
            align: Some(Align::Center),
            ..flat.clone()
        };
        let mut styles = vec![normal];
        styles.push(own("Title", "Title", Some("LARGE"), centered.clone()));
        // Кегль и промежутки до заголовка и после него.
        let sizes: &[(&str, f64, f64)] = match self.page.has_chapters {
            true => &[
                ("huge", 40.0, 30.0),
                ("Large", 15.0, 10.0),
                ("large", 14.0, 7.0),
                ("normalsize", 14.0, 7.0),
                ("normalsize", 12.0, 6.0),
                ("normalsize", 12.0, 6.0),
            ],
            false => &[
                ("Large", 15.0, 10.0),
                ("large", 14.0, 7.0),
                ("normalsize", 14.0, 7.0),
                ("normalsize", 12.0, 6.0),
                ("normalsize", 12.0, 6.0),
                ("normalsize", 12.0, 6.0),
            ],
        };
        for (index, (size, before, after)) in sizes.iter().enumerate() {
            let number = index + 1;
            let look = ParagraphLook {
                align: Some(Align::Start),
                before: Some(twips(*before)),
                after: Some(twips(*after)),
                keep_next: Some(true),
                ..flat.clone()
            };
            let mut heading = own(
                &format!("Heading{number}"),
                &format!("heading {number}"),
                Some(size),
                look.clone(),
            );
            heading.text.bold = Some(true);
            heading.next = Some("Normal".to_owned());
            let mut plain = Style {
                id: format!("Unnumbered{number}"),
                name: format!("Unnumbered {number}"),
                ..heading.clone()
            };
            plain.paragraph.outline = Some(9);
            heading.paragraph.outline = u8::try_from(index).ok();
            styles.extend([heading, plain]);
        }
        let mut part = own("Part", "Part", Some("huge"), centered.clone());
        part.text.bold = Some(true);
        part.paragraph.before = Some(twips(40.0));
        part.paragraph.after = Some(twips(30.0));
        part.paragraph.keep_next = Some(true);
        part.paragraph.outline = Some(0);
        styles.push(part);
        let mut title = own(
            "AbstractTitle",
            "Abstract Title",
            Some("small"),
            centered.clone(),
        );
        title.text.bold = Some(true);
        title.paragraph.before = Some(twips(12.0));
        title.paragraph.after = Some(twips(4.0));
        title.paragraph.keep_next = Some(true);
        styles.push(title);
        styles.push(own(
            "FootnoteText",
            "footnote text",
            Some("footnotesize"),
            flat.clone(),
        ));
        let mut caption = own("Caption", "caption", None, centered.clone());
        caption.paragraph.before = Some(twips(6.0));
        caption.paragraph.after = Some(twips(6.0));
        styles.push(caption);
        let mut code = own("HTMLPreformatted", "HTML Preformatted", None, flat);
        code.text.font = Some(self.faces.mono.clone());
        code.paragraph.align = Some(Align::Start);
        styles.push(code);
        styles
    }
}
