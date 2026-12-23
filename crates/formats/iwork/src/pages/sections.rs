//! Разделы: страница, колонки и колонтитулы.

use ro_manuscript::{
    Align, Bands, Block, PageSetup, Paragraph, Piece, Section, Start, Tab, TabAlign, TextLook,
};

use super::Writer;
use super::looks::twips;
use crate::file::Message;
use crate::ids;
use crate::style::Style;

/// Поля документа, с которыми создаёт страницу Pages.
pub fn page(own: Message) -> PageSetup {
    let usual = PageSetup::default();
    let side = |field: u64, usual: i32, least: f64| {
        let own = own.float(field).filter(|own| *own >= least);
        own.map_or(usual, twips)
    };
    // Меньше и больше листа Word не бывает.
    let width = side(30, usual.width, 1.0).clamp(144, 31_680);
    let height = side(31, usual.height, 1.0).clamp(144, 31_680);
    let limit = |own: i32, whole: i32| own.min(whole / 2 - 36).max(0);
    PageSetup {
        width,
        height,
        left: limit(side(32, 1440, 0.0), width),
        right: limit(side(33, 1440, 0.0), width),
        top: limit(side(34, 1440, 0.0), height),
        bottom: limit(side(35, 1440, 0.0), height),
        header: limit(side(36, 720, 0.0), height),
        footer: limit(side(37, 720, 0.0), height),
        gutter: 0,
        is_landscape: width > height,
    }
}

impl Writer<'_> {
    /// Начало раздела. Страница у всех разделов Pages одна.
    pub fn section(&mut self, id: u64) -> Section {
        let own = self.file.get(Some(id), &[ids::SECTION]).unwrap_or_default();
        let is_on = |field: u64| own.flag(field).unwrap_or(false);
        let has_first = is_on(18);
        let mut section = Section {
            page: self.page,
            start: match own.number(20) {
                Some(1) => Start::OddPage,
                Some(2) => Start::EvenPage,
                _ => Start::NextPage,
            },
            has_first,
            number_from: match own.number(21) {
                Some(1) => own.number(22).map(|own| own.min(32_767) as u32),
                _ => None,
            },
            columns: 1,
            ..Section::default()
        };
        // Без отметки колонтитулы раздела свои, даже если они пустые.
        if is_on(17) {
            return section;
        }
        let has_even = is_on(19);
        self.book.has_even |= has_even;
        let (every, even, first) = (own.reference(25), own.reference(24), own.reference(23));
        for (field, bands) in [(1, &mut section.headers), (2, &mut section.footers)] {
            *bands = Bands {
                every: Some(self.band(every.or(first), field)),
                first: has_first.then(|| match is_on(28) {
                    true => Vec::new(),
                    false => self.band(first, field),
                }),
                even: has_even.then(|| self.band(even, field)),
            };
        }
        section
    }

    /// Колонтитул: три текста слева, посередине и справа.
    fn band(&mut self, master: Option<u64>, field: u64) -> Vec<Block> {
        let Some(own) = self.file.get(master, &[ids::PAGE_MASTER]) else {
            return Vec::new();
        };
        let parts: Vec<u64> = own.references(field).take(3).collect();
        let stories: Vec<Vec<Block>> = parts.iter().map(|id| self.story(Some(*id))).collect();
        let is_blank = |own: &Vec<Block>| {
            own.iter().all(|own| match own {
                Block::Paragraph(own) => own.is_empty(),
                Block::Table(_) => false,
            })
        };
        let filled: Vec<usize> = (0..stories.len())
            .filter(|index| !is_blank(&stories[*index]))
            .collect();
        let has_middle = stories.len() == 3;
        if let [single] = filled[..] {
            let mut blocks = stories.into_iter().nth(single).unwrap_or_default();
            // Положение части задаёт место, а не выравнивание её текста.
            let align = match (single, has_middle) {
                (0, _) => None,
                (1, true) => Some(Align::Center),
                _ => Some(Align::End),
            };
            for block in &mut blocks {
                if let Block::Paragraph(own) = block
                    && align.is_some()
                {
                    own.look.align = align;
                }
            }
            return blocks;
        }
        if filled.is_empty() {
            return Vec::new();
        }
        self.row(stories)
    }

    /// Собирает части в общие строки с табуляцией между ними.
    fn row(&self, stories: Vec<Vec<Block>>) -> Vec<Block> {
        let width = self.page.width - self.page.left - self.page.right;
        let count = stories.len();
        let height = stories.iter().map(Vec::len).max().unwrap_or(0);
        let mut stories: Vec<_> = stories.into_iter().map(Vec::into_iter).collect();
        let mut output = Vec::new();
        for _ in 0..height {
            let mut whole = Paragraph::default();
            for (index, story) in stories.iter_mut().enumerate() {
                if index > 0 {
                    let tab = Piece::Text("\t".to_owned(), TextLook::default());
                    whole.pieces.push(tab);
                }
                if let Some(Block::Paragraph(own)) = story.next() {
                    if whole.style.is_none() {
                        (whole.style, whole.mark) = (own.style, own.mark);
                    }
                    whole.pieces.extend(own.pieces);
                }
            }
            let tab = |place: i32, align: TabAlign| Tab {
                place,
                align,
                ..Tab {
                    place,
                    align,
                    leader: Default::default(),
                }
            };
            whole.look.align = Some(Align::Start);
            whole.look.tabs = match count {
                3 => vec![tab(width / 2, TabAlign::Center), tab(width, TabAlign::End)],
                _ => vec![tab(width, TabAlign::End)],
            };
            output.push(Block::Paragraph(whole));
        }
        output
    }

    /// Число колонок и промежуток между ними.
    pub fn columns(&self, id: u64) -> (u32, i32) {
        const PROPERTIES: u64 = 11;
        let style = Style::read(self.file, Some(id), ids::COLUMN_STYLE, &[1]);
        let Some(own) = style.find(PROPERTIES, |own| own.message(7)) else {
            return (1, 0);
        };
        let (count, gap) = match (own.message(1), own.message(2)) {
            (Some(own), _) => (own.number(1).unwrap_or(1), own.float(2)),
            (_, Some(own)) => {
                let mut rest = own.messages(2);
                let gap = rest.next().and_then(|own| own.float(1));
                let count = 1 + rest.count() as u64 + u64::from(gap.is_some());
                (count, gap)
            }
            _ => (1, None),
        };
        let width = f64::from(self.page.width - self.page.left - self.page.right);
        // Промежуток записан долей ширины текста, а в старых файлах пунктами.
        let gap = gap.unwrap_or(0.05).max(0.0);
        let gap = match gap < 1.0 {
            true => (gap * width).round() as i32,
            false => twips(gap),
        };
        (count.clamp(1, 45) as u32, gap)
    }
}
