//! Геометрия листов разной высоты на общем полотне Writer.
use crate::{layout::Layout, shape::twips};
use ro_pages::Sheet;
use ro_writer::{Column, Columns, PageSetup, Section};

pub(crate) const GAP: f32 = 18.0;
pub(crate) const RULER_HEIGHT: f32 = 38.0;

#[derive(Clone, Copy)]
pub(crate) struct Paper {
    pub sheet: Sheet,
    pub columns: usize,
    /// Сдвиг колонки от первой и её ширина.
    places: [(f32, f32); Columns::MAX as usize],
    pub top: f32,
}

impl Paper {
    pub fn new(section: &Section, scale: f32) -> Self {
        let sheet = sheet(section.page, scale);
        let own = &section.columns.own;
        if own.len() > 1 {
            return Self::uneven(sheet, own, scale);
        }
        let mut columns = usize::from(section.columns.count.clamp(1, Columns::MAX));
        let gap = twips(section.columns.gap.min(31680) as i32, scale);
        if sheet.body_width() < gap * (columns - 1) as f32 + 8.0 * columns as f32 {
            columns = 1;
        }
        let width = ((sheet.body_width() - gap * (columns - 1) as f32) / columns as f32).max(8.0);
        Self::even(sheet, columns, width, gap)
    }

    pub fn even(sheet: Sheet, columns: usize, width: f32, gap: f32) -> Self {
        Self {
            sheet,
            columns,
            places: std::array::from_fn(|index| (index as f32 * (width + gap), width)),
            top: RULER_HEIGHT,
        }
    }

    fn uneven(sheet: Sheet, own: &[Column], scale: f32) -> Self {
        let own = &own[..own.len().min(usize::from(Columns::MAX))];
        let mut places = [(0.0, 8.0); Columns::MAX as usize];
        let mut left = 0.0;
        for (place, column) in places.iter_mut().zip(own) {
            let width = twips(column.width.min(31680) as i32, scale).max(8.0);
            *place = (left, width);
            left += width + twips(column.gap.min(31680) as i32, scale);
        }
        Self {
            sheet,
            columns: own.len(),
            places,
            top: RULER_HEIGHT,
        }
    }

    /// Геометрия линейки поверх временно увеличенной страницы.
    pub fn scaled(mut self, factor: f32) -> Self {
        if factor != 1. {
            self.sheet.width *= factor;
            self.sheet.height *= factor;
            self.sheet.top *= factor;
            self.sheet.bottom *= factor;
            self.sheet.left *= factor;
            self.sheet.right *= factor;
            self.sheet.note_gap *= factor;
            for (shift, width) in &mut self.places[..self.columns] {
                *shift *= factor;
                *width *= factor;
            }
        }
        self
    }

    pub fn shift(&self, column: usize) -> f32 {
        self.places[column % self.columns].0
    }

    pub fn width(&self, column: usize) -> f32 {
        self.places[column % self.columns].1
    }

    pub fn is_uneven(&self) -> bool {
        let first = self.places[0].1;
        let mut places = self.places[..self.columns].iter();
        places.any(|(_, width)| (width - first).abs() > 0.01)
    }

    /// Колонка под точкой, отсчитанной от первой колонки. Промежуток
    /// делится пополам между соседями.
    pub fn column_at(&self, x: f32) -> usize {
        let is_left = |&next: &usize| {
            let (left, width) = self.places[next - 1];
            x >= (left + width + self.places[next].0) * 0.5
        };
        (1..self.columns).take_while(is_left).count()
    }
    /// Лист такой же бумаги с такими же полями.
    pub fn is_of(&self, page: PageSetup, scale: f32) -> bool {
        self.sheet == sheet(page, scale)
    }

    pub fn bottom(self) -> f32 {
        self.top + self.sheet.height
    }
}

impl Layout {
    pub fn add_pages(&mut self, mut paper: Paper, count: usize) {
        for _ in 0..count {
            paper.top = self.pages.last().map_or(RULER_HEIGHT, |p| p.bottom() + GAP);
            self.pages.push(paper);
        }
    }

    /// Промежуток между листами делим поровну между соседями.
    pub fn page_at(&self, y: f32) -> usize {
        self.pages
            .partition_point(|p| p.bottom() + GAP * 0.5 <= y)
            .min(self.pages.len().saturating_sub(1))
    }
}

fn sheet(page: PageSetup, scale: f32) -> Sheet {
    let size = |value: u32| twips(value.min(1 << 20) as i32, scale);
    Sheet {
        width: size(page.width.max(200)),
        height: size(page.height.max(200)),
        top: size(page.margin_top),
        bottom: size(page.margin_bottom),
        left: size(page.margin_left),
        right: size(page.margin_right),
        note_gap: crate::footnotes::gap(scale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WriterView, shape::Shaper};
    use egui::vec2;
    use ro_writer::{Document, LineSpacing, Paragraph, ParagraphId};

    #[test]
    fn mixed_sheets_keep_offsets_and_column_hit_targets() {
        let mut first = Paragraph::new(ParagraphId(0), "А\nБ\nВ\nГ\nД\nЕ");
        first.format.line = Some(LineSpacing::Exact(360));
        first.format.widow_control = Some(false);
        let page = PageSetup {
            width: 8000,
            height: 2000,
            margin_left: 400,
            margin_right: 600,
            margin_top: 300,
            margin_bottom: 400,
            ..PageSetup::default()
        };
        first.section = Some(Box::new(Section {
            page,
            columns: Columns {
                count: 2,
                gap: 200,
                own: Vec::new(),
            },
            ..Section::default()
        }));
        let mut doc =
            Document::from_paragraphs(vec![first, Paragraph::new(ParagraphId(1), "Конец")]);
        doc.last_section.page = PageSetup {
            width: 5000,
            height: 7200,
            margin_left: 700,
            ..page
        };
        let mut stage = ro_stage::Stage::new(900.0, 800.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut view = WriterView::default();
        for scale in [1.0, 2.0] {
            stage.frame(vec![], |ui| {
                view.layout.update(&mut Shaper {
                    ctx: ui.ctx(),
                    fonts: &mut kit.fonts,
                    document: &doc,
                    scale,
                });
            });
            assert_eq!(view.pages(), 2);
            let canvas = vec2(900.0, 1200.0);
            let a = view.page_corner(0, canvas);
            let b = view.page_corner(1, canvas);
            assert_eq!(a.x, 450.0 - 200.0 * scale);
            assert_eq!(b.x, 450.0 - 125.0 * scale);
            assert_eq!(b.y, RULER_HEIGHT + GAP + 100.0 * scale);
            let first = &view.layout.placed[0];
            assert_eq!(first.width, 170.0 * scale);
            assert_eq!(first.pieces.len(), 2);
            assert_eq!(first.pieces[1].shift, 180.0 * scale);
            let last = &view.layout.placed[1];
            assert_eq!(last.x, 35.0 * scale);
            assert_eq!(last.width, 185.0 * scale);
            assert_eq!(last.pieces[0].page, 1);
            let right = view
                .position_at(&doc, a + vec2(200.0, 18.0) * scale, canvas)
                .unwrap();
            assert_eq!(right.paragraph, ParagraphId(0));
            assert_eq!(right.offset, "А\nБ\nВ\n".len());
            let next = view
                .position_at(&doc, b + vec2(35.0, 18.0) * scale, canvas)
                .unwrap();
            assert_eq!(next.paragraph, ParagraphId(1));
        }
    }
}
