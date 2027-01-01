//! Страницы документа для экспорта и печати. Их рисует тот же код, что и в
//! окне, но без каретки, выделения и пометок обсуждений.

use std::collections::{BTreeMap, HashMap};

use egui::{Pos2, Rect, Ui, Vec2, pos2, vec2};
use ro_view_kit::{Kit, caret};
use ro_writer::{Document, PageNumbers, Selection, WriterSession};

use crate::layout::{Piece, Placed};
use crate::paint::Scene;
use crate::view::WriterView;

/// Заголовок и его место для оглавления файла.
#[derive(Debug, Clone, PartialEq)]
pub struct PageHeading {
    /// Уровень с единицы.
    pub level: u8,
    pub text: String,
    pub page: usize,
    pub top: f32,
}

/// Свёрстанный документ. Длины в пунктах.
pub struct WriterPages {
    session: WriterSession,
    view: WriterView,
}

impl WriterPages {
    pub fn new(document: &Document) -> Self {
        // Открытый колонтитул возвращается на своё место.
        let mut document = document.whole().into_owned();
        document.comments.clear();
        Self {
            session: WriterSession::new(document),
            view: WriterView::default(),
        }
    }

    /// Верстает документ. Повторяется, пока не загружены шрифты.
    pub fn arrange(&mut self, ui: &Ui, kit: &mut Kit) {
        kit.fonts.update(ui.ctx());
        self.view.update(ui.ctx(), kit, &self.session, 1.0);
    }

    pub fn count(&self) -> usize {
        self.view.pages()
    }

    pub fn size(&self, page: usize) -> (f32, f32) {
        let sheet = self.view.layout.pages[page].sheet;
        (sheet.width, sheet.height)
    }

    /// Рисует страницу с левого верхнего угла окна.
    pub fn draw<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        page: usize,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) {
        self.arrange(ui, kit);
        if page >= self.count() {
            return;
        }
        let (width, height) = self.size(page);
        let paper = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        self.view
            .draw_plain_page(ui, kit, self.session.model(), (page, paper), 1., resource);
    }

    /// Адреса в тексте страницы и места, где они записаны.
    pub fn links(&self, page: usize) -> Vec<(Rect, String)> {
        let mut output = Vec::new();
        for placed in &self.view.layout.placed {
            let pieces = placed.pieces.iter().filter(|piece| piece.page == page);
            let Some(index) = placed.paragraph else {
                continue;
            };
            let paragraph = &self.session.model().paragraphs()[index];
            for piece in pieces {
                let mut start = 0;
                for run in paragraph.content.runs() {
                    let from = start;
                    start += run.len;
                    let Some(link) = &run.format.link else {
                        continue;
                    };
                    let place = |offset| ro_text::char_at(paragraph.text(), offset);
                    let rects = caret::selection(&placed.galley, place(from)..place(start), false);
                    let rects = rects.into_iter().filter(|rect| is_in(piece, rect));
                    let shift = corner(placed, piece);
                    output.extend(rects.map(|rect| (rect.translate(shift), link.target.clone())));
                }
            }
        }
        output
    }

    /// Номера страниц, которые видит читатель.
    pub fn numbers(&self) -> PageNumbers {
        let paragraphs = self.session.model().paragraphs();
        let layout = &self.view.layout;
        let mut output = PageNumbers {
            total: u32::try_from(self.count()).unwrap_or(u32::MAX),
            ..PageNumbers::default()
        };
        for placed in &layout.placed {
            let piece = placed.pieces.iter().find(|piece| !piece.is_copy);
            let folio = piece.and_then(|piece| layout.folios.get(piece.page));
            let paragraph = placed.paragraph.and_then(|index| paragraphs.get(index));
            if let (Some(folio), Some(paragraph)) = (folio, paragraph) {
                output.pages.entry(paragraph.id).or_insert(folio.number);
            }
        }
        output
    }

    /// Закладки по имени строчными буквами: страница и место на ней.
    pub fn marks(&self) -> HashMap<String, (usize, f32)> {
        let document = self.session.model();
        let all = document.bookmarks().into_iter();
        all.filter_map(|own| {
            let spot = self.view.spot(document, own.from)?;
            Some((own.name.to_lowercase(), (spot.page, spot.rect.top())))
        })
        .collect()
    }

    pub fn headings(&self) -> Vec<PageHeading> {
        let document = self.session.model();
        let headings = document.outline().into_iter();
        headings
            .filter_map(|(level, id, text)| {
                let start = ro_writer::Position::new(id, 0);
                let spot = self.view.spot(document, start)?;
                Some(PageHeading {
                    level,
                    text,
                    page: spot.page,
                    top: spot.rect.top(),
                })
            })
            .collect()
    }
}

/// Стоит ли строка в этой части абзаца.
fn is_in(piece: &Piece, rect: &Rect) -> bool {
    let middle = rect.center().y;
    (piece.from..=piece.from + piece.height).contains(&middle)
}

fn corner(placed: &Placed, piece: &Piece) -> Vec2 {
    pos2(placed.anchor() + piece.shift, piece.y - piece.from).to_vec2()
}

impl WriterView {
    /// Печать и навигация используют одну сцену без интерактивных рамок.
    pub(crate) fn draw_plain_page<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        document: &Document,
        (page, paper): (usize, Rect),
        scale: f32,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) {
        let mut scene = Scene {
            view: self,
            document,
            selection: Selection::default(),
            origin: Pos2::ZERO,
            canvas: Vec2::ZERO,
            scale,
            resource,
            has_focus: false,
            editable: false,
            is_proofed: false,
            edge: None,
            discussions: BTreeMap::new(),
        };
        // Колонтитулы лежат под текстом: фон страницы хранится в них.
        scene.heads(ui, kit, page, paper);
        scene.page(ui, kit, page, paper);
    }
}

#[test]
fn print_sends_only_the_rows_of_that_page_to_the_pdf_text_layer() {
    use ro_writer::{LineSpacing, PageSetup, Paragraph, ParagraphId, Place, Table};
    let mut value = Paragraph::new(ParagraphId(0), "A1\nA2\nA3\nБ4\nБ5\nБ6\nЯ7");
    value.place = Place::Cell {
        table: 0,
        row: 0,
        column: 0,
    };
    value.format.line = Some(LineSpacing::Exact(360));
    let mut document = Document::from_paragraphs(vec![value]);
    document.tables.push(Table {
        rows: 1,
        columns: 1,
        ..Table::default()
    });
    document.last_section.page = PageSetup {
        width: 9000,
        height: 1880,
        margin_top: 400,
        margin_bottom: 400,
        margin_left: 400,
        margin_right: 400,
        ..PageSetup::default()
    };
    let context = egui::Context::default();
    let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
    let mut pages = crate::WriterPages::new(&document);
    for (page, expected) in ["A1\nA2\nA3\n", "Б4\nБ5\nБ6\n", "Я7"]
        .into_iter()
        .enumerate()
    {
        let mut frame = context.run_ui(egui::RawInput::default(), |ui| {
            pages.draw(ui, &mut kit, page, &|_| None)
        });
        frame.textures_delta.clear();
        let texts = frame.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                Some((text.galley.job.text.as_str(), text.galley.rows.len()))
            }
            _ => None,
        });
        assert_eq!(
            texts.collect::<Vec<_>>(),
            [(expected, expected.lines().count())],
            "страница {}",
            page + 1
        );
    }
}
