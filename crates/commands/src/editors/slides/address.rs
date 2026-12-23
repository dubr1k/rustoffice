//! Адреса презентации: `s256`, `s256/o3`, `s256/title`, `s256/o4/r2c3`, `s256/o4/r2`
//! `s256/c1` — примечание или ответ, `#2` — слайд по порядку. `layout3` и `master1` — макет и образец по порядку
//! в файле.

use ro_slides::{CommentId, LayoutId, Presentation, ShapeId, SlideId, TextPlace};

use crate::CommandError;

/// На что указывает адрес. Строки и столбцы считаются с нуля.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Spot {
    Slide(SlideId),
    Shape(SlideId, ShapeId),
    Cell(TextPlace),
    Row(SlideId, ShapeId, usize),
    Column(SlideId, ShapeId, usize),
    Comment(SlideId, CommentId),
}

impl Spot {
    /// Место, где лежит текст.
    pub fn text(self, at: &str) -> Result<TextPlace, CommandError> {
        match self {
            Self::Shape(slide, shape) => Ok(TextPlace::new(slide, shape)),
            Self::Cell(place) => Ok(place),
            _ => Err(CommandError::unknown_address(at)),
        }
    }
}

/// Адрес текста для ответа.
pub(super) fn name(place: TextPlace) -> String {
    let shape = format!("{}/{}", place.slide, place.shape);
    match place.cell {
        Some((row, column)) => format!("{shape}/r{}c{}", row + 1, column + 1),
        None => shape,
    }
}

fn find_slide(deck: &Presentation, text: &str) -> Option<SlideId> {
    if let Some(number) = text.strip_prefix('#') {
        let index = number.parse::<usize>().ok()?.checked_sub(1)?;
        return deck.slides.get(index).map(|slide| slide.id);
    }
    let place = |name: &str| -> Option<usize> {
        text.strip_prefix(name)?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)
    };
    let id = if let Some(at) = place("layout") {
        SlideId::of_layout(LayoutId(u32::try_from(at).ok()?))
    } else if let Some(at) = place("master") {
        SlideId::of_master(at)
    } else {
        let id = SlideId(text.strip_prefix('s')?.parse().ok()?);
        // Внутренний номер страницы адресом не служит.
        (!id.is_page()).then_some(id)?
    };
    deck.slide(id).ok().map(|slide| slide.id)
}

pub(super) fn slide(deck: &Presentation, at: &str) -> Result<SlideId, CommandError> {
    find_slide(deck, at).ok_or_else(|| CommandError::unknown_address(at))
}

/// Фигура по адресу. Адрес ячейки указывает на её таблицу.
pub(super) fn shape(deck: &Presentation, at: &str) -> Result<(SlideId, ShapeId), CommandError> {
    match spot(deck, at)? {
        Spot::Shape(slide, shape) | Spot::Row(slide, shape, _) | Spot::Column(slide, shape, _) => {
            Ok((slide, shape))
        }
        Spot::Cell(place) => Ok((place.slide, place.shape)),
        Spot::Slide(_) | Spot::Comment(..) => Err(CommandError::unknown_address(at)),
    }
}

pub(super) fn spot(deck: &Presentation, at: &str) -> Result<Spot, CommandError> {
    find(deck, at).ok_or_else(|| CommandError::unknown_address(at))
}

fn find(deck: &Presentation, at: &str) -> Option<Spot> {
    let mut parts = at.split('/');
    let id = find_slide(deck, parts.next()?)?;
    let Some(name) = parts.next() else {
        return Some(Spot::Slide(id));
    };
    let slide = deck.slide(id).ok()?;
    if let Some(number) = name.strip_prefix('c') {
        let comment = slide.remark(CommentId(number.parse().ok()?))?.id;
        return parts.next().is_none().then_some(Spot::Comment(id, comment));
    }
    let shape = match name {
        "title" => slide.title_shape()?,
        _ => slide
            .shape(ShapeId(name.strip_prefix('o')?.parse().ok()?))
            .ok()?,
    };
    let Some(cell) = parts.next() else {
        return Some(Spot::Shape(id, shape.id));
    };
    if parts.next().is_some() {
        return None;
    }
    let table = shape.table.as_ref()?;
    let index = |text: &str, count: usize| {
        let index = text.parse::<usize>().ok()?.checked_sub(1)?;
        (index < count).then_some(index)
    };
    let (rows, columns) = (table.rows.len(), table.widths.len());
    if let Some(column) = cell.strip_prefix('c') {
        return Some(Spot::Column(id, shape.id, index(column, columns)?));
    }
    let row = cell.strip_prefix('r')?;
    match row.split_once('c') {
        Some((row, column)) => Some(Spot::Cell(TextPlace {
            slide: id,
            shape: shape.id,
            cell: Some((index(row, rows)?, index(column, columns)?)),
        })),
        None => Some(Spot::Row(id, shape.id, index(row, rows)?)),
    }
}
