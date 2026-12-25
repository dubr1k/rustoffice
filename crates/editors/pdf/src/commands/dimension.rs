//! Размер на чертеже — обычная пометка Ink и отдельная надпись FreeText.
//! Масштаб линейки остаётся свойством вида, в файл попадает готовое число.

use ro_i18n::Phrase;

use crate::{
    AnnotationId, AnnotationKind, Caption, Document, EditError, Ink, MarkStyle, Operation, Page,
    PagePlace, PdfTransaction, Point, Rect, Selection, TextBox,
};

const WIDTH: f32 = 1.5;
const SIZE: f32 = 11.0;
const COLOR: [u8; 3] = [19, 84, 180];

/// Измерение, подготовленное на конкретном листе с учётом его поворота.
#[derive(Clone, Debug, PartialEq)]
pub struct Dimension {
    place: PagePlace,
    bounds: Rect,
    lines: Ink,
    label: String,
    rect: Rect,
}

impl Dimension {
    pub const MAX_VERTICES: usize = 256;

    /// Две точки задают отрезок, три и больше — замкнутый контур.
    /// Каждая сторона — отдельный штрих, чтобы перо не скруглило углы.
    pub fn new(page: &Page, points: &[Point], label: String) -> Result<Self, EditError> {
        let bounds = page.bounds();
        if !(2..=Self::MAX_VERTICES).contains(&points.len())
            || !bounds.is_finite()
            || !points.iter().all(|&point| bounds.contains(point))
            || points.windows(2).any(|pair| pair[0] == pair[1])
            || points.first() == points.last()
        {
            return Err(EditError::InvalidRegion);
        }
        if label.trim().is_empty() || label.len() > 512 || label.contains(['\n', '\r']) {
            return Err(EditError::TextTooLong);
        }
        if let Some(symbol) = ro_lettering::missing(&label) {
            return Err(EditError::NoSymbol(symbol));
        }

        let mut strokes: Vec<_> = points.windows(2).map(<[Point]>::to_vec).collect();
        if points.len() > 2 {
            strokes.push(vec![points[points.len() - 1], points[0]]);
        }
        let lines = Ink {
            strokes,
            width: WIDTH,
            opacity: 100,
        };
        let area = lines.bounds().ok_or(EditError::InvalidDrawing)?;
        if !inside(bounds, area) {
            // Сдвиг концов внутрь страницы исказил бы само измерение.
            return Err(EditError::InvalidRegion);
        }
        let style = TextBox {
            size: SIZE,
            turns: 0,
            page_number: None,
        };
        let size = style.single_line(&label);
        let rect = position(bounds, area, &lines, size).ok_or(EditError::TextTooLong)?;
        Ok(Self {
            place: page.place(),
            bounds,
            lines,
            label,
            rect,
        })
    }

    pub fn applies_to(&self, page: &Page) -> bool {
        page.place() == self.place && page.bounds() == self.bounds
    }
}

impl Document {
    /// Обе пометки проходят обычные проверки и добавляются одной транзакцией.
    pub fn add_dimension(
        &self,
        page: usize,
        dimension: &Dimension,
        author: &str,
    ) -> Result<PdfTransaction, EditError> {
        if let Some(reason) = self.read_only {
            return Err(EditError::ReadOnly(reason));
        }
        if !dimension.applies_to(self.page(page)?) {
            return Err(EditError::InvalidRegion);
        }
        let mut drawing = self.draw(
            page,
            dimension.lines.clone(),
            COLOR,
            Caption {
                author,
                contents: "",
            },
        )?;
        let mut text = self.annotate_as(
            page,
            AnnotationKind::TextBox,
            dimension.rect,
            Caption {
                author,
                contents: &dimension.label,
            },
            MarkStyle {
                color: Some(COLOR),
                size: Some(SIZE),
            },
        )?;
        // Обе операции рассчитаны по одному состоянию документа. Второй
        // пометке нужен следующий номер и место сразу после первой.
        let [
            Operation::AddAnnotation {
                index, annotation, ..
            },
        ] = text.operations.as_mut_slice()
        else {
            return Err(EditError::InvalidDrawing);
        };
        let used = self
            .pages
            .iter()
            .flat_map(|p| &p.annotations)
            .map(|a| a.id.0);
        let first = drawing
            .selection
            .and_then(|selected| selected.annotation)
            .ok_or(EditError::InvalidDrawing)?
            .0;
        let next = self.lane.next(used.chain([0, first]));
        if !self.lane.owns(first) || !self.lane.owns(next) {
            return Err(EditError::InvalidDrawing);
        }
        annotation.id = AnnotationId(next);
        *index += 1;
        drawing.operations.extend(text.operations);
        drawing.label = Phrase::new("Размер на чертеже", "Drawing dimension");
        Ok(drawing.select(Selection {
            page,
            ..Selection::default()
        }))
    }
}

fn inside(sheet: Rect, rect: Rect) -> bool {
    rect.is_finite()
        && rect.x >= sheet.x
        && rect.y >= sheet.y
        && rect.right() <= sheet.right()
        && rect.bottom() <= sheet.bottom()
}

/// Сначала ищем место у середины отрезка или внутри контура, затем по краям.
/// Текст не должен перечёркиваться ни одной из проведённых линий.
fn position(page: Rect, area: Rect, ink: &Ink, size: (f32, f32)) -> Option<Rect> {
    let (w, h) = size;
    if w > page.width || h > page.height {
        return None;
    }
    let cx = area.x + area.width / 2.0;
    let cy = area.y + area.height / 2.0;
    let mut centers = Vec::new();
    if let [stroke] = ink.strokes.as_slice()
        && let [a, b] = stroke.as_slice()
    {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = dx.hypot(dy);
        let (x, y) = (dy / len, -dx / len);
        let offset = (x.abs() * w + y.abs() * h) / 2.0 + 4.0;
        centers.push((cx + x * offset, cy + y * offset));
        centers.push((cx - x * offset, cy - y * offset));
    } else {
        centers.push((cx, cy));
    }
    centers.extend([
        (cx, area.y - h / 2.0 - 4.0),
        (cx, area.bottom() + h / 2.0 + 4.0),
        (area.x - w / 2.0 - 4.0, cy),
        (area.right() + w / 2.0 + 4.0, cy),
    ]);
    centers.into_iter().find_map(|(x, y)| {
        let left = (x - w / 2.0).clamp(0.0, page.width - w);
        let top = (y - h / 2.0).clamp(0.0, page.height - h);
        let rect = Rect::new(left, top, w, h);
        let padded = Rect::new(left - 2.0, top - 2.0, w + 4.0, h + 4.0);
        let clear = ink
            .strokes
            .iter()
            .all(|pair| !crosses(padded, pair[0], pair[1]));
        (clear && inside(page, rect)).then_some(rect)
    })
}

/// Пересечение отрезка с прямоугольником по диапазону параметра t от 0 до 1.
fn crosses(rect: Rect, a: Point, b: Point) -> bool {
    let (mut from, mut to) = (0.0_f32, 1.0_f32);
    for (start, end, lo, hi) in [
        (a.x, b.x, rect.x, rect.right()),
        (a.y, b.y, rect.y, rect.bottom()),
    ] {
        if start == end {
            if !(lo..=hi).contains(&start) {
                return false;
            }
        } else {
            let one = (lo - start) / (end - start);
            let two = (hi - start) / (end - start);
            from = from.max(one.min(two));
            to = to.min(one.max(two));
        }
    }
    from <= to
}
