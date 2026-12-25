//! Пометки: создание, штрихи пера, текст и вид.

use ro_i18n::Phrase;

use crate::{
    Annotation, AnnotationId, AnnotationKind, Body, Document, EditError, Ink, Lines, Operation,
    Page, PdfTransaction, Picture, Rect, Selection, TextBox,
};

pub(super) const FOREIGN_KIND: Phrase =
    Phrase::new("пометка этого вида", "annotations of this kind");
pub(super) const FOREIGN_LOOK: Phrase = Phrase::new(
    "рисунок этой пометки создан другой программой",
    "the drawing of this annotation was made by another program",
);

/// Кегль новой надписи.
const SIZE: f32 = 12.0;
const SIZES: std::ops::RangeInclusive<f32> = 4.0..=144.0;
/// Толщина пера.
const WIDTHS: std::ops::RangeInclusive<f32> = 0.25..=40.0;

/// Текст пометки и её автор.
#[derive(Debug, Clone, Copy, Default)]
pub struct Caption<'a> {
    pub contents: &'a str,
    pub author: &'a str,
}

/// Вид пометки. Незаданное берётся по умолчанию или не меняется.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MarkStyle {
    pub color: Option<[u8; 3]>,
    /// Кегль надписи.
    pub size: Option<f32>,
}

impl Annotation {
    /// Рисует ли пометку приложение, а не её рисунок из файла.
    fn is_redrawn(&self) -> bool {
        match self.kind {
            AnnotationKind::Stamp | AnnotationKind::Other => false,
            _ => self.origin.is_none() || matches!(self.body, Body::Text(_)),
        }
    }

    /// Можно ли менять текст. У надписи он виден на странице, поэтому вместе с
    /// ним меняется и рисунок.
    pub fn has_free_text(&self) -> bool {
        match self.kind {
            AnnotationKind::Other => false,
            AnnotationKind::TextBox => self.is_redrawn(),
            _ => true,
        }
    }

    /// Что можно менять в виде пометки: цвет и кегль.
    pub fn free_style(&self) -> (bool, bool) {
        let is_text = matches!(self.body, Body::Text(_));
        (self.is_redrawn(), self.is_redrawn() && is_text)
    }
}

impl Document {
    pub fn annotate(
        &self,
        page: usize,
        kind: AnnotationKind,
        rect: Rect,
        contents: &str,
        author: &str,
    ) -> Result<PdfTransaction, EditError> {
        let caption = Caption { contents, author };
        self.annotate_as(page, kind, rect, caption, MarkStyle::default())
    }

    pub fn annotate_as(
        &self,
        page: usize,
        kind: AnnotationKind,
        rect: Rect,
        caption: Caption<'_>,
        style: MarkStyle,
    ) -> Result<PdfTransaction, EditError> {
        let mut rect = self.region(page, rect)?;
        let sheet = self.page(page)?;
        let (color, body) = match kind {
            AnnotationKind::Highlight => ([255, 224, 102], Body::Plain),
            AnnotationKind::Rectangle => ([214, 69, 65], Body::Plain),
            AnnotationKind::Note => ([255, 196, 0], Body::Plain),
            AnnotationKind::Redaction => ([192, 0, 0], Body::Plain),
            AnnotationKind::Underline | AnnotationKind::Strikeout => {
                let areas = sheet.lines_in(&rect);
                let whole = areas.iter().copied().reduce(|all, area| all.union(&area));
                rect = whole.unwrap_or(rect);
                let color = match kind {
                    AnnotationKind::Underline => [31, 95, 196],
                    _ => [192, 0, 0],
                };
                (color, Body::Lines(Lines { areas, turns: 0 }))
            }
            AnnotationKind::TextBox => {
                let size = checked_size(style.size.unwrap_or(SIZE))?;
                (
                    [0, 0, 0],
                    Body::Text(TextBox {
                        size,
                        turns: 0,
                        page_number: None,
                    }),
                )
            }
            AnnotationKind::Ink | AnnotationKind::Stamp | AnnotationKind::Other => {
                return Err(EditError::Unsupported(FOREIGN_KIND));
            }
        };
        let mut annotation = Annotation {
            id: self.next_annotation(),
            kind,
            rect,
            contents: caption.contents.into(),
            author: caption.author.into(),
            color: style.color.unwrap_or(color),
            body,
            origin: None,
        };
        sheet.fit(&mut annotation)?;
        self.add(page, annotation, Phrase::new("Пометка", "Annotation"))
    }

    /// Добавляет нарисованное пером.
    pub fn draw(
        &self,
        page: usize,
        ink: Ink,
        color: [u8; 3],
        caption: Caption<'_>,
    ) -> Result<PdfTransaction, EditError> {
        let annotation = Annotation {
            id: self.next_annotation(),
            kind: AnnotationKind::Ink,
            rect: self.page(page)?.drawn(&ink)?,
            contents: caption.contents.into(),
            author: caption.author.into(),
            color,
            body: Body::Ink(ink),
            origin: None,
        };
        self.add(page, annotation, DRAWING)
    }

    /// Дописывает линии к ещё не сохранённому рисунку: буква из трёх линий —
    /// одна пометка.
    pub fn draw_more(
        &self,
        page: usize,
        id: AnnotationId,
        more: Ink,
    ) -> Result<PdfTransaction, EditError> {
        let target = self.page(page)?;
        let mut annotation = target.annotations[target.position(id)?].clone();
        if annotation.origin.is_some() {
            return Err(EditError::Unsupported(FOREIGN_LOOK));
        }
        let Body::Ink(ink) = &mut annotation.body else {
            return Err(EditError::Unsupported(FOREIGN_LOOK));
        };
        if more.opacity != ink.opacity {
            return Err(EditError::InvalidDrawing);
        }
        ink.strokes.extend(more.strokes);
        annotation.rect = target.drawn(ink)?;
        Ok(replace(page, annotation, DRAWING))
    }

    /// Кладёт изображение на страницу. Без области оно встаёт в середину,
    /// `contents` описывает его для программ экранного доступа.
    pub fn insert_picture(
        &self,
        page: usize,
        area: Option<Rect>,
        picture: Picture,
        contents: &str,
        author: &str,
    ) -> Result<PdfTransaction, EditError> {
        let rect = match area {
            Some(area) => picture.fitted(&self.region(page, area)?),
            None => picture.placed(&self.page(page)?.bounds()),
        };
        let annotation = Annotation {
            id: self.next_annotation(),
            kind: AnnotationKind::Stamp,
            rect: self.region(page, rect)?,
            contents: contents.into(),
            author: author.into(),
            color: [0, 0, 0],
            body: Body::Picture(picture),
            origin: None,
        };
        self.add(page, annotation, Phrase::new("Изображение", "Image"))
    }

    fn add(
        &self,
        page: usize,
        annotation: Annotation,
        label: Phrase,
    ) -> Result<PdfTransaction, EditError> {
        let selection = Selection {
            page,
            annotation: Some(annotation.id),
            ..Selection::default()
        };
        let index = self.page(page)?.annotations.len();
        Ok(PdfTransaction::single(
            label,
            Operation::AddAnnotation {
                page,
                index,
                annotation,
            },
        )
        .select(selection))
    }

    pub fn set_contents(
        &self,
        page: usize,
        id: AnnotationId,
        contents: &str,
    ) -> Result<PdfTransaction, EditError> {
        const LABEL: Phrase = Phrase::new("Текст пометки", "Annotation text");
        let target = self.page(page)?;
        let annotation = &target.annotations[target.position(id)?];
        if !annotation.has_free_text() {
            let is_foreign = annotation.kind == AnnotationKind::Other;
            let reason = if is_foreign {
                FOREIGN_KIND
            } else {
                FOREIGN_LOOK
            };
            return Err(EditError::Unsupported(reason));
        }
        if annotation.kind == AnnotationKind::TextBox {
            let mut annotation = annotation.clone();
            annotation.contents = contents.into();
            target.fit(&mut annotation)?;
            return Ok(replace(page, annotation, LABEL));
        }
        Ok(PdfTransaction::single(
            LABEL,
            Operation::SetContents {
                page,
                id,
                contents: contents.into(),
            },
        ))
    }

    /// Меняет цвет и кегль пометки, которую рисует приложение.
    pub fn restyle(
        &self,
        page: usize,
        id: AnnotationId,
        style: MarkStyle,
    ) -> Result<PdfTransaction, EditError> {
        let target = self.page(page)?;
        let mut annotation = target.annotations[target.position(id)?].clone();
        let (has_color, has_size) = annotation.free_style();
        if style.color.is_some() && !has_color || style.size.is_some() && !has_size {
            return Err(EditError::Unsupported(FOREIGN_LOOK));
        }
        annotation.color = style.color.unwrap_or(annotation.color);
        if let (Body::Text(text), Some(size)) = (&mut annotation.body, style.size) {
            text.size = checked_size(size)?;
        }
        target.fit(&mut annotation)?;
        let label = Phrase::new("Вид пометки", "Annotation look");
        Ok(replace(page, annotation, label))
    }

    pub fn remove_annotation(
        &self,
        page: usize,
        id: AnnotationId,
    ) -> Result<PdfTransaction, EditError> {
        let target = self.page(page)?;
        if target.annotations[target.position(id)?].kind == AnnotationKind::Other {
            return Err(EditError::Unsupported(FOREIGN_KIND));
        }
        Ok(PdfTransaction::single(
            Phrase::new("Удаление пометки", "Remove annotation"),
            Operation::RemoveAnnotation { page, id },
        ))
    }
}

const DRAWING: Phrase = Phrase::new("Рисунок пером", "Pen drawing");

/// Пометка с новым рисунком. Объект файла она заменяет целиком, поэтому связь
/// с ним теряет.
fn replace(page: usize, mut annotation: Annotation, label: Phrase) -> PdfTransaction {
    // Ручное исправление текста или оформления выводит номер из серии.
    if let Body::Text(text) = &mut annotation.body {
        text.page_number = None;
    }
    annotation.origin = None;
    let annotation = Box::new(annotation);
    PdfTransaction::single(label, Operation::SetAnnotation { page, annotation })
}

fn checked_size(size: f32) -> Result<f32, EditError> {
    let is_known = SIZES.contains(&size);
    is_known.then_some(size).ok_or(EditError::InvalidTextSize)
}

impl Page {
    /// Части строк внутри области. На скане без текста — вся область.
    fn lines_in(&self, region: &Rect) -> Vec<Rect> {
        let own = self.text.iter().map(|part| &part.rect);
        let words = self.ocr.iter().flat_map(|layer| &layer.words);
        let found = own.chain(words.map(|word| &word.rect)).filter_map(|rect| {
            let middle = rect.y + rect.height / 2.0;
            let is_inside = (region.y..=region.bottom()).contains(&middle);
            let part = rect.intersection(region).filter(|_| is_inside)?;
            Some(Rect::new(part.x, rect.y, part.width, rect.height))
        });
        let mut output: Vec<Rect> = Vec::new();
        for area in found {
            // Слова одной строки подчёркиваются одной чертой.
            let mate = output.iter_mut().find(|known| {
                let shift = (known.y - area.y).abs() + (known.bottom() - area.bottom()).abs();
                let gap = area.x.max(known.x) - area.right().min(known.right());
                shift < area.height * 0.5 && gap < area.height
            });
            match mate {
                Some(known) => *known = known.union(&area),
                None => output.push(area),
            }
        }
        if output.is_empty() {
            output.push(*region);
        }
        output
    }

    /// Увеличивает рамку надписи под текст. Рамка не выходит за страницу.
    pub(super) fn fit(&self, annotation: &mut Annotation) -> Result<(), EditError> {
        let Body::Text(text) = &annotation.body else {
            return Ok(());
        };
        if let Some(symbol) = ro_lettering::missing(&annotation.contents) {
            return Err(EditError::NoSymbol(symbol));
        }
        let rect = &mut annotation.rect;
        let is_upright = text.turns % 2 == 0;
        let width = if is_upright { rect.width } else { rect.height };
        let height = text.height(&annotation.contents, width);
        let (known, room) = match is_upright {
            true => (rect.height, self.height),
            false => (rect.width, self.width),
        };
        if height > room {
            return Err(EditError::TextTooLong);
        }
        let more = (height - known).max(0.0);
        // Новые строки добавляются с той стороны, куда идёт текст.
        match text.turns % 4 {
            0 => rect.height += more,
            1 => (rect.x, rect.width) = (rect.x - more, rect.width + more),
            2 => (rect.y, rect.height) = (rect.y - more, rect.height + more),
            _ => rect.width += more,
        }
        rect.x = rect.x.min(self.width - rect.width).max(0.0);
        rect.y = rect.y.min(self.height - rect.height).max(0.0);
        Ok(())
    }

    /// Проверяет линии и возвращает их область.
    fn drawn(&self, ink: &Ink) -> Result<Rect, EditError> {
        let mut points = ink.strokes.iter().flatten();
        let is_known = points.all(|point| point.x.is_finite() && point.y.is_finite());
        if !is_known
            || !WIDTHS.contains(&ink.width)
            || !(1..=100).contains(&ink.opacity)
            || ink.count() > Ink::MAX_POINTS
        {
            return Err(EditError::InvalidDrawing);
        }
        let area = ink.bounds().ok_or(EditError::InvalidDrawing)?;
        let is_visible = area.intersects(&self.bounds());
        is_visible.then_some(area).ok_or(EditError::InvalidRegion)
    }
}
