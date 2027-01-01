//! Что допустимо менять в копии Keynote. Сравниваем две модели редактора:
//! при промежуточной записи в PPTX содержимое может нормализоваться.
//! С исходным IWA отдельно сверяются привязки и результат записи.

use ro_slides::{Presentation, Shape, Slide, TextParagraph};

use crate::IworkError;

pub fn deck(old: &Presentation, new: &Presentation) -> Result<(), IworkError> {
    let mut show = old.show_options;
    show.loops = new.show_options.loops;
    if show != new.show_options
        || old.custom_shows != new.custom_shows
        || old.sections != new.sections
        || old.width != new.width
        || old.height != new.height
        || old.masters != new.masters
        || old.layouts != new.layouts
        || old.table_styles != new.table_styles
        || old.table_style != new.table_style
        || old.media != new.media
        || old.properties != new.properties
        || old.macros != new.macros
    {
        return Err(IworkError::UnsupportedEdit);
    }
    Ok(())
}

pub fn slide(old: &Slide, new: &Slide) -> Result<(), IworkError> {
    if old.transition != new.transition || old.effects != new.effects {
        return Err(IworkError::KeynotePlayback);
    }
    if old.layout != new.layout
        || old.shows_master != new.shows_master
        || old.background != new.background
        || old.map != new.map
        || old.comments != new.comments
    {
        return Err(IworkError::UnsupportedEdit);
    }
    Ok(())
}

/// Координаты надписи, текст, таблицу и вложенные фигуры проверяет запись в IWA.
/// При сдвиге надписи редактор может заодно отметить собственную рамку.
pub fn shape(old: &Shape, new: &Shape) -> Result<(), IworkError> {
    let mut own = old.own;
    if old.frame != new.frame {
        own.frame = new.own.frame;
    }
    if own != new.own
        || old.name != new.name
        || old.description != new.description
        || old.geometry != new.geometry
        || old.holder != new.holder
        || old.is_text_box != new.is_text_box
        || old.look != new.look
        || old.body != new.body
        || old.levels != new.levels
        || old.anchor != new.anchor
        || old.insets != new.insets
        || old.flow != new.flow
        || old.wraps != new.wraps
        || old.shrinks != new.shrinks
        || old.shrink != new.shrink
        || old.chart != new.chart
        || old.chart_source != new.chart_source
        || old.diagram != new.diagram
        || old.preview != new.preview
        || old.track != new.track
        || old.link != new.link
        || old.resource != new.resource
        || old.crop != new.crop
        || old.tone != new.tone
    {
        return Err(IworkError::UnsupportedEdit);
    }
    Ok(())
}

pub struct UpdatedText {
    pub old: Vec<String>,
    pub new: Vec<String>,
}

/// Содержимое полей и привязки ссылок не записываются как обычные слова.
/// Правки одного оформления при неизменном тексте тоже не попадут в копию.
pub fn text(
    old: &[TextParagraph],
    new: &[TextParagraph],
) -> Result<Option<UpdatedText>, IworkError> {
    fn fixed(lines: &[TextParagraph]) -> impl Iterator<Item = &ro_slides::TextRun> {
        lines.iter().flat_map(|line| &line.runs).filter(|run| {
            run.locked || run.is_number || run.link.is_some() || run.date_format.is_some()
        })
    }
    if old == new {
        return Ok(None);
    }
    if !fixed(old).eq(fixed(new)) {
        return Err(IworkError::UnsupportedEdit);
    }
    let old = super::lines(old);
    let new = super::lines(new);
    if old == new {
        return Err(IworkError::UnsupportedEdit);
    }
    Ok(Some(UpdatedText { old, new }))
}
