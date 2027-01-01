//! Отрисовка видимых страниц. Бумага и текст не зависят от темы окна.

use std::collections::BTreeMap;

use egui::{Align, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use ro_i18n::tr;
use ro_view_kit::{
    FigureBrush, Icon, Kit, Picture, caret, chart_number, paint_chart, paint_icon, paint_picture,
};
use ro_writer::figures::Art;
use ro_writer::shapes::Fill;
use ro_writer::{
    CommentId, CommentRange, Document, ImageWrap, InlineObject, ObjectKind, Paragraph, Selection,
    TextFormat,
};

use crate::layout::{Piece, Placed};
use crate::objects::{Address, Floating, Frame, Mark, floating, is_selected};
use crate::shape::Shaper;
use crate::view::WriterView;

const PAPER: Color32 = Color32::WHITE;
/// Рамка вместо рисунка, который не показывается.
const FRAME: Color32 = Color32::from_rgb(0x8A, 0x8D, 0x91);
/// Линия таблицы без своего цвета. Word печатает её чёрной.
const TABLE_LINE: Color32 = Color32::BLACK;
const SHADE: Color32 = Color32::from_rgb(0xEE, 0xEE, 0xEB);
/// Обсуждаемый текст.
const DISCUSSED: Color32 = Color32::from_rgb(0xFF, 0xF0, 0xC2);
const SELECTION: Color32 = Color32::from_rgba_premultiplied(0x0D, 0x22, 0x40, 0x46);

/// Место объекта на странице.
struct Spot<'a> {
    rect: Rect,
    /// Ширина строки, под которую верстали абзац.
    width: f32,
    object: &'a InlineObject,
    /// Оформление символа, вместо которого стоит объект.
    format: TextFormat,
}

pub(crate) struct Scene<'v, 'r> {
    pub view: &'v mut WriterView,
    pub document: &'v Document,
    pub selection: Selection,
    pub origin: Pos2,
    pub canvas: Vec2,
    pub scale: f32,
    pub resource: &'v dyn Fn(&str) -> Option<&'r [u8]>,
    pub has_focus: bool,
    pub editable: bool,
    /// Подчёркивать ли ошибки правописания. На бумаге их не бывает.
    pub is_proofed: bool,
    /// Лист, которому принадлежит колонтитул. Без него места отсчитываются от
    /// самой страницы.
    pub edge: Option<Frame>,
    /// Обсуждаемые фрагменты текста.
    pub discussions: BTreeMap<CommentId, CommentRange>,
}

impl Scene<'_, '_> {
    pub fn paint(mut self, ui: &Ui, kit: &mut Kit) {
        self.view.objects.marks.clear();
        let visible = ui.clip_rect();
        for page in 0..self.view.layout.pages.len() {
            let sheet = self.view.layout.pages[page].sheet;
            let corner = self.origin + self.view.page_corner(page, self.canvas);
            let paper = Rect::from_min_size(corner, vec2(sheet.width, sheet.height));
            if !paper.intersects(visible) {
                continue;
            }
            let painter = ui.painter();
            painter.rect_filled(paper, 0.0, PAPER);
            let border = Stroke::new(1.0, kit.colors.border);
            painter.rect_stroke(paper, 0.0, border, StrokeKind::Outside);
            // Колонтитулы лежат под текстом: фон страницы хранится в них.
            if self.document.open_band().is_none() {
                self.heads(ui, kit, page, paper);
            }
            self.page(ui, kit, page, paper);
            if let Some(place) = self.document.open_band().filter(|_| page == 0) {
                self.open_edge(ui, kit, place, paper);
            }
        }
        self.others(ui);
        self.caret(ui);
    }

    /// Курсоры участников.
    fn others(&self, ui: &Ui) {
        for (selection, person) in &self.view.others {
            let Some(spot) = self.view.spot(self.document, selection.head) else {
                continue;
            };
            let corner = self.origin + self.view.page_corner(spot.page, self.canvas);
            person.caret(ui, ui.painter(), spot.rect.translate(corner.to_vec2()));
        }
    }

    pub fn page(&mut self, ui: &Ui, kit: &mut Kit, page: usize, paper: Rect) {
        let painter = ui.painter().with_clip_rect(paper.intersect(ui.clip_rect()));
        for cell in self
            .view
            .layout
            .cells
            .iter()
            .filter(|cell| cell.page == page)
        {
            if let Some([r, g, b]) = cell.fill {
                let rect = cell.rect.translate(paper.min.to_vec2());
                painter.rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));
            }
        }
        for cell in &self.view.layout.cells {
            if cell.page == page && cell.edges != [None; 4] {
                let rect = cell.rect.translate(paper.min.to_vec2());
                let stroke = |style: ro_writer::BorderStyle| {
                    let color = style
                        .color
                        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                        .unwrap_or(TABLE_LINE);
                    Stroke::new(
                        (f32::from(style.eighths) * self.scale / 8.0).max(0.5),
                        color,
                    )
                };
                if let Some(line) = cell.edges[0]
                    && cell.edges == [Some(line); 4]
                {
                    let line = stroke(line);
                    painter.rect_stroke(rect, 0.0, line, StrokeKind::Middle);
                } else {
                    let segments = [
                        [rect.left_top(), rect.right_top()],
                        [rect.left_top(), rect.left_bottom()],
                        [rect.left_bottom(), rect.right_bottom()],
                        [rect.right_top(), rect.right_bottom()],
                    ];
                    for (edge, segment) in cell.edges.into_iter().zip(segments) {
                        if let Some(style) = edge {
                            painter.line_segment(segment, stroke(style));
                        }
                    }
                }
            }
        }
        for (_, rule) in self
            .view
            .layout
            .shelves
            .rules
            .iter()
            .filter(|own| own.0 == page)
        {
            let rule = rule.translate(paper.min.to_vec2());
            let line = Stroke::new((0.75 * self.scale).max(0.5), Color32::BLACK);
            painter.line_segment([rule.left_top(), rule.right_top()], line);
        }
        // Вёрстка абзацев и картинки нужны одновременно, поэтому список
        // видимых строк сначала копируется.
        let mut shown = Vec::new();
        for (index, placed) in self.view.layout.placed.iter().enumerate() {
            for (part, piece) in placed.pieces.iter().enumerate() {
                if piece.page != page {
                    continue;
                }
                let rect = Rect::from_min_size(
                    paper.min + vec2(placed.x + piece.shift, piece.y),
                    vec2(
                        placed.width,
                        if part == 0 {
                            placed
                                .picture
                                .map_or(piece.height, |r| piece.height.max(r.bottom()))
                        } else {
                            piece.height
                        },
                    ),
                );
                if rect.expand(40.0).intersects(painter.clip_rect()) {
                    shown.push((index, part));
                }
            }
        }
        let sheet = self.view.layout.pages[page].sheet;
        let frame = self.edge.unwrap_or(Frame {
            paper,
            margins: [sheet.left, sheet.top, sheet.right, sheet.bottom],
        });
        let layout = (&self.view.layout, page);
        let floating = floating(self.document, layout, paper.min, &frame, self.scale);
        let above = ui
            .painter()
            .with_clip_rect(frame.paper.intersect(ui.clip_rect()));
        for own in floating.iter().filter(|own| own.is_behind) {
            self.floating(ui, kit, &above, own);
        }
        for (index, part) in shown {
            self.piece(ui, kit, &painter, paper.min, index, part);
        }
        for own in floating.iter().filter(|own| !own.is_behind) {
            self.floating(ui, kit, &above, own);
        }
    }

    /// Рисует свободный объект и запоминает его место для указателя.
    fn floating(&mut self, ui: &Ui, kit: &mut Kit, painter: &Painter, own: &Floating) {
        let document = self.document;
        let placed = &self.view.layout.placed[own.placed];
        let paragraph = placed.paragraph.map(|at| &document.paragraphs()[at]);
        let Some((paragraph, object)) = paragraph.and_then(|paragraph| {
            let object = paragraph.content.objects().get(own.object)?;
            Some((paragraph, object))
        }) else {
            return;
        };
        let shift = self.view.objects.shift_of(own.mark.address);
        let rect = own.mark.rect.translate(shift);
        if !rect.expand(40.0).intersects(painter.clip_rect()) {
            return;
        }
        let spot = Spot {
            rect,
            width: rect.width(),
            object,
            format: TextFormat::default(),
        };
        self.object(ui, kit, painter, spot, paragraph);
        let mark = Mark { rect, ..own.mark };
        self.mark(painter, kit, mark, own.is_behind);
    }

    /// Обводит выделенный объект. Объект за текстом выбирают курсором, иначе
    /// он мешал бы щёлкать по строкам.
    fn mark(&mut self, painter: &Painter, kit: &Kit, mark: Mark, is_behind: bool) {
        let is_selected = is_selected(self.document, &self.selection, mark.address);
        if self.editable && is_selected {
            let line = Stroke::new(1.5, kit.colors.focus);
            painter.rect_stroke(mark.rect.expand(2.0), 0.0, line, StrokeKind::Outside);
            self.view
                .objects
                .resize_outline(painter, self.document, mark, line);
            self.view
                .objects
                .crop_outline(painter, self.document, mark, line);
        }
        if !is_behind || is_selected {
            self.view.objects.marks.push(mark);
        }
    }

    fn piece(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        painter: &Painter,
        corner: Pos2,
        index: usize,
        part: usize,
    ) {
        let placed = &self.view.layout.placed[index];
        let piece = &placed.pieces[part];
        let top = corner.y + piece.y;
        let at = pos2(corner.x + placed.anchor() + piece.shift, top - piece.from);
        // Часть абзаца на этой странице. По бокам место для выступающих знаков.
        let strip = Rect::from_min_max(
            pos2(painter.clip_rect().left(), top - 0.5),
            pos2(painter.clip_rect().right(), top + piece.height + 0.5),
        );
        if let Some(number) = placed.paragraph {
            self.surround(painter, corner, index, part, number);
        }
        let is_whole = piece.rows.len() == placed.galley.rows.len();
        let painter = match is_whole {
            true => painter.clone(),
            false => painter.with_clip_rect(strip.intersect(painter.clip_rect())),
        };
        let paragraph = placed
            .paragraph
            .map(|number| &self.document.paragraphs()[number]);
        if let Some(paragraph) = paragraph {
            self.marker(&painter, placed, paragraph, at);
            self.discussed(&painter, placed, paragraph, at);
            self.highlight(&painter, placed, paragraph, at);
        }
        // Готовая вёрстка берётся из запаса egui: сама она хранит ссылки на
        // растр шрифта, который библиотека может собрать заново.
        let galley = match placed.cuts.is_empty() {
            true => crate::wrapping::shape(ui.ctx(), (*placed.galley.job).clone()),
            false => crate::cuts::compose(ui.ctx(), &placed.galley.job, &placed.cuts),
        };
        // Область обрезки скрывает соседние строки на экране, но при
        // копировании из PDF они доступны. Для печати отделяем и сам текст.
        let galley = if !self.editable && !is_whole {
            crate::cuts::printed_rows(galley, piece.rows.clone())
        } else {
            galley
        };
        painter.galley(at, galley, Color32::BLACK);
        if self.view.formatting_marks && paragraph.is_some() {
            crate::marks::paint(&painter, &placed.galley, piece.rows.clone(), at);
        }
        let Some(paragraph) = paragraph else { return };
        if self.is_proofed {
            let text = paragraph.text();
            let symbol = |offset| ro_text::char_at(text, offset);
            let proof = &kit.proof;
            proof.mark(&painter, &placed.galley, at, text, symbol);
        }
        self.tabs(&painter, placed, piece, paragraph, at);
        self.revised(&painter, placed, piece, paragraph, (at, corner.x));
        if piece.rows.start == 0 {
            self.label(ui, kit, &painter, placed, paragraph, at);
            self.comment(ui, kit, paragraph, pos2(corner.x, top), piece.page);
        }
        let whole = placed.galley.job.wrap.max_width;
        let format = |symbol| {
            let offset = ro_text::byte_at(paragraph.text(), symbol);
            paragraph.content.format_after(offset)
        };
        let places: Vec<(usize, Spot<'_>)> = placed
            .objects
            .iter()
            .zip(paragraph.content.objects())
            .filter(|(_, object)| !matches!(object.image_wrap, Some(ImageWrap::Free(_))))
            .filter_map(|(symbol, object)| {
                if let Some(rect) = placed.picture {
                    let origin = pos2(corner.x + placed.x + piece.shift, top);
                    return (piece.rows.start == 0).then_some((
                        *symbol,
                        Spot {
                            rect: rect.translate(origin.to_vec2()),
                            width: whole,
                            object,
                            format: format(*symbol),
                        },
                    ));
                }
                let (row, rect) = caret::symbol(&placed.galley, *symbol)?;
                let is_here = piece.rows.contains(&row);
                let rect = rect.translate(at.to_vec2());
                // Формула уменьшена до ширины своей части абзаца.
                let mut cuts = placed.cuts.iter();
                let cut = cuts.find(|cut| cut.symbols.contains(symbol));
                let width = cut.map_or(whole, |cut| cut.job.wrap.max_width);
                is_here.then_some((
                    *symbol,
                    Spot {
                        rect,
                        width,
                        object,
                        format: format(*symbol),
                    },
                ))
            })
            .collect();
        for (symbol, spot) in places {
            let (rect, is_framed) = (spot.rect, spot.object.kind.is_framed());
            self.object(ui, kit, &painter, spot, paragraph);
            if is_framed {
                let offset = ro_text::byte_at(paragraph.text(), symbol);
                let mark = Mark {
                    address: Address::from(ro_writer::Position::new(paragraph.id, offset)),
                    rect,
                    anchor: None,
                };
                self.mark(&painter, kit, mark, false);
            }
        }
    }

    /// Маркер и заливка под буквами.
    fn marker(&self, painter: &Painter, placed: &Placed, paragraph: &Paragraph, at: Pos2) {
        let text = paragraph.text();
        let mut start = 0;
        for run in paragraph.content.runs() {
            let from = start;
            start += run.len;
            let format = self.document.text_format(paragraph, &run.format);
            let Some([r, g, b]) = format.fill.and_then(ro_writer::Fill::color) else {
                continue;
            };
            let range = ro_text::char_at(text, from)..ro_text::char_at(text, start);
            for rect in caret::selection(&placed.galley, range, false) {
                let color = Color32::from_rgb(r, g, b);
                painter.rect_filled(rect.translate(at.to_vec2()), 0.0, color);
            }
        }
    }

    /// Заливка абзаца и линии вокруг него. Соседние абзацы с одинаковым
    /// оформлением стоят в общей рамке.
    fn surround(&self, painter: &Painter, corner: Pos2, index: usize, part: usize, number: usize) {
        let layout = &self.view.layout;
        let placed = &layout.placed[index];
        let look = |number| crate::layout::surround(self.document, number);
        let Some(own) = look(number) else { return };
        let (fill, edges) = (own.fill, own.edges);
        let piece = &placed.pieces[part];
        let joins = |number: Option<usize>| number.and_then(look) == Some(own);
        let is_first = piece.rows.start == 0 && !joins(number.checked_sub(1));
        let is_last = piece.rows.end == placed.galley.rows.len();
        let follows = is_last && joins(Some(number + 1));
        let is_last = is_last && !follows;
        let pad = |side: usize| {
            let space = edges.0[side].map_or(0, |(_, space)| i32::from(space) * 20);
            crate::shape::twips(space, self.scale)
        };
        let left = corner.x + placed.x + piece.shift;
        let top = corner.y + piece.y;
        let mut rect = Rect::from_min_size(pos2(left, top), vec2(placed.width, piece.height));
        rect.min.x -= pad(1);
        rect.max.x += pad(3);
        if is_first {
            rect.min.y -= pad(0);
        }
        if is_last {
            rect.max.y += pad(2);
        }
        let next = layout.placed.get(index + 1).filter(|_| follows);
        let next = next.filter(|next| next.paragraph == Some(number + 1));
        if let Some(next) = next.and_then(|next| next.pieces.first())
            && next.page == piece.page
            && next.shift == piece.shift
        {
            rect.max.y = rect.max.y.max(corner.y + next.y);
        }
        if let Some([r, g, b]) = fill {
            painter.rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));
        }
        let sides = [
            (is_first, [rect.left_top(), rect.right_top()]),
            (true, [rect.left_top(), rect.left_bottom()]),
            (is_last, [rect.left_bottom(), rect.right_bottom()]),
            (true, [rect.right_top(), rect.right_bottom()]),
        ];
        for (side, (is_shown, segment)) in edges.0.iter().zip(sides) {
            let Some((style, _)) = side.filter(|_| is_shown) else {
                continue;
            };
            let color = style.color.map(|[r, g, b]| Color32::from_rgb(r, g, b));
            let width = (f32::from(style.eighths) * self.scale / 8.0).max(0.5);
            let line = Stroke::new(width, color.unwrap_or(TABLE_LINE));
            painter.line_segment(segment, line);
        }
    }

    /// Подложка под текстом с нерешёнными примечаниями и под элементами
    /// управления.
    fn discussed(&self, painter: &Painter, placed: &Placed, paragraph: &Paragraph, at: Pos2) {
        let is_open = |id: &ro_writer::CommentId| {
            let comment = self.document.comment(*id);
            comment.is_some_and(|comment| !comment.thread.is_resolved)
        };
        let mut start = 0;
        for run in paragraph.content.runs() {
            let from = start;
            start += run.len;
            let shade = match &run.format.control {
                _ if run.format.comments.iter().any(is_open) => DISCUSSED,
                Some(_) if self.editable => SHADE,
                _ => continue,
            };
            let place = |offset| ro_text::char_at(paragraph.text(), offset);
            for rect in caret::selection(&placed.galley, place(from)..place(start), false) {
                painter.rect_filled(rect.translate(at.to_vec2()), 0.0, shade);
            }
        }
    }

    fn highlight(&self, painter: &Painter, placed: &Placed, paragraph: &Paragraph, at: Pos2) {
        self.shade(painter, placed, paragraph, at, &self.selection, SELECTION);
        for (selection, person) in &self.view.others {
            self.shade(painter, placed, paragraph, at, selection, person.shade());
        }
    }

    fn shade(
        &self,
        painter: &Painter,
        placed: &Placed,
        paragraph: &Paragraph,
        at: Pos2,
        selection: &Selection,
        color: Color32,
    ) {
        let (start, end) = self.document.ordered(selection);
        if start == end {
            return;
        }
        let place = |id| self.document.index_of(id).unwrap_or(usize::MAX);
        let (first, last) = (place(start.paragraph), place(end.paragraph));
        let Some(index) = placed
            .paragraph
            .filter(|index| (first..=last).contains(index))
        else {
            return;
        };
        let text = paragraph.text();
        let from = match index == first {
            true => ro_text::char_at(text, start.offset),
            false => 0,
        };
        let to = match index == last {
            true => ro_text::char_at(text, end.offset),
            false => text.chars().count(),
        };
        for rect in caret::selection(&placed.galley, from..to, index != last) {
            painter.rect_filled(rect.translate(at.to_vec2()), 0.0, color);
        }
    }

    /// Заполнители табуляции и вертикальные черты.
    fn tabs(
        &self,
        painter: &Painter,
        placed: &Placed,
        piece: &Piece,
        paragraph: &Paragraph,
        at: Pos2,
    ) {
        let format = self.document.paragraph_format(paragraph);
        let column = at.x - placed.anchor() + placed.x - placed.start;
        let sections = &placed.galley.job.sections;
        let valign = sections.first().map(|section| section.format.valign);
        for fill in &placed.fills {
            if let Some((row, rect)) = caret::symbol(&placed.galley, fill.symbol)
                && piece.rows.contains(&row)
            {
                let rect = rect.translate(at.to_vec2());
                crate::tabs::paint(painter, fill, rect, valign.unwrap_or(Align::BOTTOM), column);
            }
        }
        let top = at.y + piece.from;
        let strip = Rect::from_min_size(pos2(column, top), vec2(placed.width, piece.height));
        crate::tabs::paint_bars(painter, &format, strip, self.scale);
    }

    /// Номер или маркер пункта в выступе слева от текста.
    fn label(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        painter: &Painter,
        placed: &Placed,
        paragraph: &Paragraph,
        at: Pos2,
    ) {
        let Some(mark) = &paragraph.list else { return };
        let format = self.document.paragraph_format(paragraph);
        let first = paragraph.content.format_after(0);
        let mut text = self.document.text_format(paragraph, &first);
        (text.underline, text.strike, text.link) = (None, None, None);
        let mut shaper = self.shaper(ui, kit);
        let glyphs = shaper.glyphs(&text, format.line);
        let job = egui::text::LayoutJob::single_section(mark.label.clone(), glyphs);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let hanging = crate::shape::twips(format.indent_first.unwrap_or(-360).min(0), self.scale);
        let gap = 4.0 * self.scale;
        // Рядом с рисунком слева номер отступает вместе со строками.
        let lead = placed.cuts.first().map_or(0.0, |cut| cut.start);
        let left = placed.x + at.x - placed.anchor() + lead;
        let x = (left + hanging).min(left - galley.size().x - gap);
        painter.galley(pos2(x, at.y), galley, Color32::BLACK);
    }

    fn shaper<'s>(&'s self, ui: &'s Ui, kit: &'s mut Kit) -> Shaper<'s> {
        Shaper {
            ctx: ui.ctx(),
            fonts: &mut kit.fonts,
            document: self.document,
            scale: self.scale,
        }
    }

    fn object(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        painter: &Painter,
        spot: Spot<'_>,
        paragraph: &Paragraph,
    ) {
        let Spot {
            rect,
            width,
            object,
            format,
        } = spot;
        if object.kind == ObjectKind::PageBreak {
            return;
        }
        if let Some(chart) = &object.chart {
            let number = |value: f64| chart_number(value, kit.language);
            paint_chart(painter, rect, self.scale, &chart.look, &number);
            return;
        }
        if let Some(shape) = &object.shape {
            self.shape(ui, kit, painter, (rect, object), &shape.art);
            return;
        }
        if object.kind == ObjectKind::Image {
            let name = object.resource.as_deref().unwrap_or_default();
            let resource = self.resource;
            let picture =
                self.view
                    .pictures
                    .corrected(ui.ctx(), name, object.look.correction, || {
                        object.image_data.as_deref().or_else(|| resource(name))
                    });
            match picture {
                Picture::Ready(texture) => {
                    turned(painter, &texture, rect, object);
                }
                Picture::Loading => {
                    painter.rect_filled(rect, 0.0, SHADE);
                }
                Picture::Unsupported => {
                    frame(painter, rect, &missing(object, kit.language), self.scale);
                }
            }
            return;
        }
        let text = self.document.text_format(paragraph, &format);
        let shaper = &mut self.shaper(ui, kit);
        let glyphs = shaper.glyphs(&text, None);
        if let Some(drawing) = shaper.equation((paragraph, object), &glyphs, width) {
            let origin = ro_equations_view::origin(ui.ctx(), rect, &glyphs);
            drawing.paint(painter, origin);
            return;
        }
        let galley = shaper.label(object, &glyphs, rect.width().max(1.0) + 1.0);
        if object.label.is_empty() && object.kind == ObjectKind::Field {
            return;
        }
        let is_note = matches!(object.kind, ObjectKind::Footnote | ObjectKind::Endnote);
        let y = match is_note {
            true => rect.top(),
            false => rect.center().y - galley.size().y / 2.0,
        };
        // На бумаге и в колонтитуле поле выглядит обычным текстом.
        if !is_note && self.editable {
            // Рядом с высокой формулой подложка остаётся по размеру надписи.
            let size = vec2(rect.width(), galley.size().y - 2.0);
            let shade = Rect::from_min_size(pos2(rect.left(), y + 1.0), size);
            painter.rect_filled(shade, 2.0, SHADE);
        }
        painter.galley(pos2(rect.left(), y), galley, Color32::BLACK);
    }

    fn shape(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        painter: &Painter,
        (rect, object): (Rect, &InlineObject),
        art: &Art,
    ) {
        let size = object.size.unwrap_or((96.0, 64.0));
        let (shown, high) = object.bounds(size);
        // В узкой колонке фигура уменьшена вместе с буквами.
        let ratio = match shown >= high {
            true => rect.width() / shown.max(0.01),
            false => rect.height() / high.max(0.01),
        };
        let mut own = vec2(size.0, size.1) * ratio;
        if art.is_sideways() {
            own = vec2(own.y, own.x);
        }
        let mut images = std::collections::HashMap::new();
        for figure in art.figures() {
            if let Fill::Picture { resource: name, .. } = &figure.look.fill {
                let bytes = || (self.resource)(name);
                let image = self.view.pictures.pixels(ui.ctx(), name, bytes);
                images.extend(image.map(|image| (name.clone(), image)));
            }
        }
        let image = |name: &str| images.get(name).cloned();
        let mut brush = FigureBrush {
            painter,
            fonts: &mut kit.fonts,
            vectors: &mut self.view.objects.vectors,
            theme: &self.document.theme,
            image: &image,
            scale: ratio,
        };
        brush.paint(art, Rect::from_center_size(rect.center(), own));
    }

    /// Значок обсуждения на поле страницы.
    fn comment(&self, ui: &Ui, kit: &Kit, paragraph: &Paragraph, corner: Pos2, page: usize) {
        if self.document.comments.is_empty() {
            return;
        }
        let comments = self.document.comments.iter();
        let mine = |comment: &&ro_writer::Comment| {
            let place = self.document.comment_place(comment, &self.discussions);
            !comment.thread.is_resolved && place == Some(paragraph.id)
        };
        let mut comments = comments.filter(mine).peekable();
        if comments.peek().is_none() {
            return;
        }
        let sheet = self.view.layout.pages[page].sheet;
        let x = corner.x + sheet.width - sheet.right * 0.5;
        let rect = Rect::from_center_size(pos2(x, corner.y + 9.0), vec2(16.0, 16.0));
        paint_icon(
            ui.painter(),
            rect,
            Icon::Note,
            Color32::from_rgb(0x9A, 0x5B, 0x00),
        );
        let id = ui.scope_id().with(("comment", paragraph.id.0));
        let text: Vec<String> = comments
            .flat_map(|comment| comment.thread.remarks())
            .map(|remark| {
                let (author, text) = (&remark.signature.author, &remark.text);
                tr!(kit.language, "{author}: {text}", "{author}: {text}")
            })
            .collect();
        ui.interact(rect, id, egui::Sense::hover())
            .on_hover_text(text.join("\n"));
    }

    fn caret(&self, ui: &Ui) {
        let Some(spot) = self.view.spot(self.document, self.selection.head) else {
            return;
        };
        let corner = self.origin + self.view.page_corner(spot.page, self.canvas);
        let rect = spot.rect.translate(corner.to_vec2());
        let painter = ui.painter();
        if !self.view.preedit.is_empty() {
            let (ink, at) = (Color32::BLACK, rect.left_top());
            caret::composition(ui, at, rect.height(), &self.view.preedit, ink, PAPER);
            return;
        }
        if !self.has_focus || !self.editable {
            return;
        }
        if caret::is_lit(ui) {
            let line = Stroke::new((self.scale * 0.9).clamp(1.5, 3.0), Color32::BLACK);
            painter.vline(rect.left(), rect.y_range(), line);
        }
    }
}

fn frame(painter: &Painter, rect: Rect, text: &str, scale: f32) {
    painter.rect_filled(rect, 0.0, SHADE);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, FRAME), StrokeKind::Inside);
    let font = FontId::proportional(8.0 * scale);
    let color = Color32::from_rgb(0x3C, 0x3F, 0x43);
    let galley = painter.layout(text.to_owned(), font, color, rect.width() - 6.0);
    if galley.size().y <= rect.height() {
        let corner = rect.center() - galley.size() / 2.0;
        painter.galley(corner, galley, color);
    }
}

/// Рисунок с поворотом, отражением и обрезкой. `rect` — место на странице.
fn turned(painter: &Painter, texture: &egui::TextureHandle, rect: Rect, object: &InlineObject) {
    let look = object.look;
    // Рамка записана до поворота, середина у неё та же.
    let place = object.size.map_or(rect, |size| {
        let (shown, _) = look.bounds(size);
        let scale = rect.width() / shown.max(0.01);
        Rect::from_center_size(rect.center(), vec2(size.0, size.1) * scale)
    });
    let [left, top, right, bottom] = look.crop.map(|side| side as f32 / 100_000.0);
    let part = Rect::from_min_max(pos2(left, top), pos2(1.0 - right, 1.0 - bottom));
    let angle = (look.rotation as f32 / 60_000.0).to_radians();
    paint_picture(painter, texture, (place, part), angle, look.flips, 1.0);
}

fn missing(object: &InlineObject, language: ro_i18n::Language) -> String {
    let name = &object.label;
    tr!(
        language,
        "{name}\nФормат рисунка не показывается. В файле он сохранится.",
        "{name}\nThis picture format is not displayed. The file keeps it."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_i18n::Language;
    use ro_writer::WriterSession;

    #[test]
    fn paragraphs_with_the_same_box_share_it() {
        use ro_writer::{BorderStyle, Fill, ParagraphEdges, ParagraphFormat};
        let line = Some((BorderStyle::default(), 1));
        let format = ParagraphFormat {
            fill: Some(Fill::Color([1, 2, 3])),
            edges: Some(ParagraphEdges([line; 4])),
            ..ParagraphFormat::default()
        };
        let paragraphs = (0..3).map(|id| {
            let mut own = Paragraph::new(ro_writer::ParagraphId(id), "Строка");
            if id < 2 {
                own.format = format.clone();
            }
            own
        });
        let document = Document::from_paragraphs(paragraphs.collect());
        let context = egui::Context::default();
        let mut kit = Kit::new(Language::Russian);
        let mut view = WriterView::default();
        let mut session = WriterSession::new(document);
        let mut frame = context.run_ui(egui::RawInput::default(), |ui| {
            view.show(ui, &mut kit, &mut session, 1.0, false, &|_| None);
        });
        frame.textures_delta.clear();
        let shapes = frame.shapes.iter().map(|shape| &shape.shape);
        let fills: Vec<_> = shapes
            .clone()
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if rect.fill == Color32::from_rgb(1, 2, 3) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(fills.len(), 2);
        // Между абзацами общей рамки нет просвета.
        assert!(fills[0].bottom() >= fills[1].top() - 0.1);
        let lines = shapes.filter(|shape| {
            matches!(shape, egui::Shape::LineSegment { stroke, .. } if stroke.color == TABLE_LINE)
        });
        // Бока у каждого абзаца, верх и низ — один раз на рамку.
        assert_eq!(lines.count(), 6);
    }

    #[test]
    fn text_stands_in_the_middle_of_a_tall_cell() {
        use ro_writer::{CellAlign, Fill};
        let mut session = WriterSession::new(Document::from_lines([""]));
        let edit = session.model().insert_table(session.selection(), 1, 3, &[]);
        session.commit(edit.unwrap()).unwrap();
        let mut document = session.model().clone();
        let edges = &mut document.tables[0].edges;
        edges.heights.insert(0, 1440);
        let fill = Some(Fill::Color([1, 2, 3]));
        edges.looks.insert((0, 1), (fill, CellAlign::Center));
        edges.looks.insert((0, 2), (None, CellAlign::Bottom));
        let context = egui::Context::default();
        let mut kit = Kit::new(Language::Russian);
        let mut view = WriterView::default();
        let mut session = WriterSession::new(document);
        let mut frame = context.run_ui(egui::RawInput::default(), |ui| {
            view.show(ui, &mut kit, &mut session, 1.0, true, &|_| None);
        });
        frame.textures_delta.clear();
        let cells = &view.layout.cells;
        // Дюйм в точках экрана.
        assert!((cells[0].rect.height() - 96.0).abs() < 0.1);
        assert_eq!((cells[0].fill, cells[1].fill), (None, Some([1, 2, 3])));
        let text = |cell: usize| {
            let mut placed = view.layout.placed.iter();
            let own = placed.find(|own| own.cell == Some(cell)).unwrap();
            let piece = &own.pieces[0];
            (piece.y - cells[cell].rect.top(), piece.height)
        };
        let (top, height) = text(0);
        let free = 96.0 - height;
        assert!(top < 5.0);
        assert!((text(1).0 - free / 2.0).abs() < 1.0);
        assert!((text(2).0 - free).abs() < 1.0);
    }

    #[test]
    fn aligned_table_stands_in_the_middle_or_at_the_right_margin() {
        let context = egui::Context::default();
        let mut kit = Kit::new(Language::Russian);
        let mut place = |align| {
            let mut session = WriterSession::new(Document::from_lines([""]));
            let edit = session.model().insert_table(session.selection(), 1, 1, &[]);
            session.commit(edit.unwrap()).unwrap();
            let mut document = session.model().clone();
            document.tables[0].widths = vec![2880];
            document.tables[0].align = align;
            let mut session = WriterSession::new(document);
            let mut view = WriterView::default();
            let mut frame = context.run_ui(egui::RawInput::default(), |ui| {
                view.show(ui, &mut kit, &mut session, 1.0, true, &|_| None);
            });
            frame.textures_delta.clear();
            let sheet = view.layout.pages[0].sheet;
            let rect = view.layout.cells[0].rect;
            let right = sheet.width - sheet.right;
            (rect.left() - sheet.left, right - rect.right())
        };
        let (left, right) = place(ro_writer::Alignment::Center);
        assert!((left - right).abs() < 0.1 && left > 50.0, "{left} {right}");
        let (left, right) = place(ro_writer::Alignment::End);
        assert!(right.abs() < 0.1 && left > 100.0, "{left} {right}");
    }

    /// До Word 2013 у поля стоял текст первой ячейки, теперь — её граница.
    #[test]
    fn table_edge_follows_the_version_of_word() {
        let context = egui::Context::default();
        let mut kit = Kit::new(Language::Russian);
        let mut left = |has_old_tables| {
            let mut document = Document::from_lines([""]);
            document.has_old_tables = has_old_tables;
            let mut session = WriterSession::new(document);
            let edit = session.model().insert_table(session.selection(), 1, 1, &[]);
            session.commit(edit.unwrap()).unwrap();
            let mut view = WriterView::default();
            let mut frame = context.run_ui(egui::RawInput::default(), |ui| {
                view.show(ui, &mut kit, &mut session, 1.0, true, &|_| None);
            });
            frame.textures_delta.clear();
            let layout = &view.layout;
            layout.cells[0].rect.left() - layout.pages[0].sheet.left
        };
        let modern = left(false);
        assert!(modern.abs() < 0.1, "{modern}");
        let old = left(true);
        // Поле ячейки 108 твипов в точках экрана.
        assert!((old + 7.2).abs() < 0.1, "{old}");
    }

    #[test]
    fn hiding_borders_keeps_cell_geometry() {
        let context = egui::Context::default();
        let mut kit = Kit::new(Language::Russian);
        let mut view = WriterView::default();
        let mut session = WriterSession::new(Document::from_lines([""]));
        let edit = session
            .model()
            .insert_table(session.selection(), 2, 2, &[])
            .unwrap();
        session.commit(edit).unwrap();
        let mut render = |session: &mut WriterSession| {
            let mut frame = context.run_ui(egui::RawInput::default(), |ui| {
                view.show(ui, &mut kit, session, 1.0, true, &|_| None);
            });
            frame.textures_delta.clear();
            let frames = frame.shapes.iter().filter(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == TABLE_LINE)
            }).count();
            let cells: Vec<_> = view.layout.cells.iter().map(|cell| cell.rect).collect();
            (frames, cells)
        };
        let (shown, cells) = render(&mut session);
        assert_eq!(shown, 4);
        session
            .commit(session.model().set_table_borders(0, false).unwrap())
            .unwrap();
        assert_eq!(render(&mut session), (0, cells.clone()));
        assert!(session.undo());
        assert_eq!(render(&mut session), (4, cells.clone()));
        session
            .commit(
                session
                    .model()
                    .set_border(0, Some(ro_writer::BorderSide::Horizontal), false)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(render(&mut session), (0, cells));
        let shown = |cell: usize| view.layout.cells[cell].edges.map(|edge| edge.is_some());
        assert_eq!(shown(0), [true, true, false, true]);
        assert_eq!(shown(2), [false, true, true, true]);
        session
            .commit(
                session
                    .model()
                    .style_border(0, ro_writer::BorderSide::Top, Some([12, 34, 56]), Some(16))
                    .unwrap(),
            )
            .unwrap();
        let frame = context.run_ui(egui::RawInput::default(), |ui| {
            view.show(ui, &mut kit, &mut session, 1.0, true, &|_| None);
        });
        let lines=frame.shapes.iter().filter(|shape| matches!(&shape.shape,egui::Shape::LineSegment{stroke,..} if stroke.color==Color32::from_rgb(12,34,56) && stroke.width>=2.0)).count();
        assert_eq!(lines, 2);
    }
}
