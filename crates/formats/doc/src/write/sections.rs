//! Разделы: страница, колонки, колонтитулы и сам основной текст.

use ro_manuscript::{Block, Section, Start, TextLook};

use super::Writer;
use super::prls::{Prls, size};
use super::story::Mark;
use crate::fib::place;

/// Линия над сносками: короткая и во всю ширину.
const SHORT_LINE: u16 = 0x03;
const LONG_LINE: u16 = 0x04;
const MAX_COLUMNS: u32 = 44;

impl Writer<'_> {
    pub fn body(&mut self) {
        let manuscript = self.manuscript;
        let usual = [Section::default()];
        let sections = match manuscript.sections.as_slice() {
            [] => &usual[..],
            own => own,
        };
        let blocks = &manuscript.blocks;
        let mut start = 0;
        for (index, section) in sections.iter().enumerate() {
            let is_last = index + 1 == sections.len();
            let (end, mark) = match is_last {
                true => (blocks.len(), Mark::Paragraph),
                false => (section.end.clamp(start, blocks.len()), Mark::Section),
            };
            self.blocks(&blocks[start..end], 0, mark);
            self.sections.push((self.text.at(), describe(section)));
            start = end;
        }
    }

    /// Колонтитулы. Пустой участок значит «как в предыдущем разделе».
    pub fn bands(&mut self) {
        let manuscript = self.manuscript;
        let of = |section: &'_ Section| {
            let (top, low) = (&section.headers, &section.footers);
            [
                top.even.clone(),
                top.every.clone(),
                low.even.clone(),
                low.every.clone(),
                top.first.clone(),
                low.first.clone(),
            ]
        };
        let all: Vec<[Option<Vec<Block>>; 6]> = manuscript.sections.iter().map(of).collect();
        if all.iter().flatten().all(Option::is_none) {
            return;
        }
        let mut starts = Vec::new();
        for line in [Some(SHORT_LINE), Some(LONG_LINE), None].repeat(2) {
            starts.push(self.text.at() - self.start);
            if let Some(line) = line {
                self.special(line, &TextLook::default(), None);
                self.guard();
                self.guard();
            }
        }
        for (index, own) in all.iter().enumerate() {
            let has_first = manuscript.sections[index].has_first;
            for (kind, blocks) in own.iter().enumerate() {
                starts.push(self.text.at() - self.start);
                // У первого раздела наследовать не от чего.
                let is_due = index == 0
                    && match kind {
                        0 | 2 => manuscript.has_even,
                        4 | 5 => has_first,
                        _ => false,
                    };
                let empty = is_due.then_some(&[][..]);
                if let Some(blocks) = blocks.as_deref().or(empty) {
                    self.blocks(blocks, 0, Mark::Paragraph);
                    self.guard();
                }
            }
        }
        self.stories(starts, place::HEADERS);
    }
}

fn describe(section: &Section) -> Vec<u8> {
    let mut output = Prls::default();
    output.byte(
        0x3009,
        match section.start {
            Start::Continuous => 0,
            Start::NextPage => 2,
            Start::EvenPage => 3,
            Start::OddPage => 4,
        },
    );
    if section.has_first {
        output.byte(0x300A, 1);
    }
    let page = &section.page;
    if page.is_landscape {
        output.byte(0x301D, 2);
    }
    for (id, value) in [
        (0xB01F, page.width),
        (0xB020, page.height),
        (0xB021, page.left),
        (0xB022, page.right),
        (0xB025, page.gutter),
        (0xB017, page.header),
        (0xB018, page.footer),
    ] {
        output.word(id, size(value));
    }
    // Отрицательное поле не раздвигается колонтитулом.
    output.length(0x9023, page.top);
    output.length(0x9024, page.bottom);
    if section.columns > 1 {
        output.word(0x500B, section.columns.min(MAX_COLUMNS) as u16 - 1);
        output.length(0x900C, section.gap.max(0));
    }
    if let Some(number) = section.number_from {
        output.byte(0x3011, 1);
        output.word(0x501C, number.min(0x7FFF) as u16);
        output.long(0x7044, number.min(0x7FFF_FFFF));
    }
    output.0
}
