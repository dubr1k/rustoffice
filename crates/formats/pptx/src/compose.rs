//! Файл PPTX для презентации, которая пришла из другого формата.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_i18n::Language;
use ro_slides::{
    Frame, LayoutId, Presentation, Shape, ShapeKind, Slide, SlideId, TextParagraph, by_layout,
};

use crate::{PptxError, PptxFile, blank};

/// Слайд меньше дюйма и больше 56 дюймов PowerPoint не открывает.
const SIDE: std::ops::RangeInclusive<i64> = 914_400..=51_206_400;

impl PptxFile {
    /// Собирает новый файл. Слайды и макеты `deck` — новые, без источников, все
    /// макеты принадлежат первому образцу. Без макетов берутся обычные.
    pub fn compose(
        deck: Presentation,
        language: Language,
        limits: Limits,
    ) -> Result<(Self, Presentation), PptxError> {
        let size = (side(deck.width), side(deck.height));
        let package = blank::package(language, size)?;
        let (file, mut first) = Self::open(package.to_bytes()?, limits)?;
        stretch(&mut first, size);
        if !deck.layouts.is_empty() {
            first.layouts = Arc::clone(&deck.layouts);
        }
        first.media.clone_from(&deck.media);
        settle(&mut first);
        // Ссылки между слайдами требуют готовых частей, поэтому сначала
        // записываются пустые слайды с теми же номерами.
        let last = first.layouts.len().saturating_sub(1) as u32;
        let empty = deck.slides.iter().zip(256..).map(|(slide, id)| Slide {
            id: SlideId(id),
            layout: LayoutId(slide.layout.0.min(last)),
            shows_master: true,
            ..Slide::default()
        });
        first.slides = empty.collect();
        let (file, mut ready) = Self::open(file.write(&first)?, limits)?;
        ready.custom_shows = deck
            .shows_for_slides(&ready.slides)
            .ok_or(PptxError::Shows)?;
        ready.show_options = deck.show_options;
        let mut slides = deck.slides;
        for (slide, empty) in slides.iter_mut().zip(&ready.slides) {
            slide.id = empty.id;
            slide.source = empty.source;
            slide.layout = empty.layout;
            let from = |shape: &Shape| ready.inherited(slide.layout, shape.holder.as_ref());
            slide.shapes.iter_mut().for_each(|shape| tidy(shape, &from));
        }
        ready.slides = slides;
        ready.media = deck.media;
        ready.properties = deck.properties;
        Self::open(file.write(&ready)?, limits)
    }
}

fn side(own: i64) -> i64 {
    own.clamp(*SIDE.start(), *SIDE.end())
}

/// Растягивает заполнители обычных макетов под другой размер слайда.
fn stretch(deck: &mut Presentation, (width, height): (i64, i64)) {
    let (usual, tall) = blank::SIZE;
    if (width, height) == blank::SIZE {
        return;
    }
    let scale = |frame: Frame| Frame {
        x: frame.x * width / usual,
        y: frame.y * height / tall,
        width: frame.width * width / usual,
        height: frame.height * height / tall,
        ..frame
    };
    let apply = |page: &mut Slide| {
        for shape in page.shapes.iter_mut().filter(|shape| shape.own.frame) {
            shape.frame = scale(shape.frame);
        }
    };
    for master in &mut deck.masters {
        apply(&mut Arc::make_mut(master).page);
    }
    for layout in Arc::make_mut(&mut deck.layouts) {
        apply(&mut layout.page);
    }
}

/// Приводит страницы макетов к виду, в котором их прочитает файл.
fn settle(deck: &mut Presentation) {
    for master in &mut deck.masters {
        Arc::make_mut(master).settle();
    }
    let Some(master) = deck.masters.first().cloned() else {
        return;
    };
    let layouts = Arc::make_mut(&mut deck.layouts);
    for (layout, number) in layouts.iter_mut().zip(0..) {
        layout.page.id = SlideId::of_layout(LayoutId(number));
        layout.page.layout = LayoutId(number);
        let from = |shape: &Shape| by_layout(&master, shape.holder.as_ref());
        let shapes = layout.page.shapes.iter_mut();
        shapes.for_each(|shape| tidy(shape, &from));
        layout.settle();
    }
}

/// Дополняет фигуру унаследованным: проверка записи сравнивает и его.
fn tidy(shape: &mut Shape, from: &dyn Fn(&Shape) -> ro_slides::Inherited) {
    if shape.kind == ShapeKind::Line {
        // У линии в файле текста не бывает.
        shape.text = None;
    }
    let cells = shape.table.iter_mut().flat_map(|table| &mut table.rows);
    let cells = cells.flat_map(|row| &mut row.cells);
    let texts = cells.map(|cell| &mut cell.text).chain(&mut shape.text);
    for text in texts.filter(|text| text.is_empty()) {
        text.push(TextParagraph::default());
    }
    shape.inherit(&from(shape));
    let inner = shape.group.iter_mut().flat_map(|group| &mut group.shapes);
    inner.for_each(|shape| tidy(shape, from));
}
