//! Перенос по словам между соседними базовыми линиями исходного PDF.

use std::ops::Range;

use ro_i18n::Phrase;

use super::content::MAX_TEXT;
use crate::{
    Document, EditError, LineEdit, Operation, Page, Part, PdfTransaction, Rect, Selection,
};

const MAX_CHARS: usize = 20_000;

/// Шрифт для замены строк в содержимом PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParagraphFont {
    #[default]
    Original,
    UbuntuLight,
}

/// Номера исходных строк с нуля. Диапазон задаёт порядок в потоке PDF,
/// явный список — порядок сверху вниз внутри одной колонки.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph<L = Range<usize>> {
    pub lines: L,
    pub text: String,
    /// Ширина блока в пунктах с учётом отступов. По умолчанию — исходная.
    pub width: Option<f32>,
    pub font: ParagraphFont,
}

impl Paragraph {
    pub const MAX_LINES: usize = 100;
}

mod column;

fn indices(lines: &(impl Clone + IntoIterator<Item = usize>)) -> Vec<usize> {
    lines
        .clone()
        .into_iter()
        .take(Paragraph::MAX_LINES + 1)
        .collect()
}

fn unrelated() -> EditError {
    EditError::InvalidParagraph(Phrase::new(
        "выберите от 2 до 100 соседних строк одного столбца с похожим кеглем",
        "select 2–100 adjacent lines of similar size in one column",
    ))
}

fn overflow() -> EditError {
    EditError::InvalidParagraph(Phrase::new(
        "текст не помещается в абзаце. Увеличьте ширину, выберите больше строк или сократите текст",
        "the paragraph overflows. Increase the width, select more lines or shorten the text",
    ))
}

impl Page {
    /// Номера строк и отступы не зависят от поворота, добавленного при правке.
    /// Пустое место, оставшееся после сокращения абзаца, можно занять снова.
    fn paragraph_rect(&self, index: usize) -> Option<Rect> {
        let line = self.text.get(index)?;
        let edit = self.line_edits.get(&index);
        let mut rect = self.straight(&line.rect);
        if let Some(width) = edit.and_then(|edit| edit.paragraph_width) {
            rect.width = width;
        } else if line.is_blank() {
            return None;
        }
        let source = edit.map_or(line, |edit| &edit.origin);
        let original = edit.map_or(rect, |edit| edit.origin.rect);
        if !rect.is_finite()
            || !(1.0..=1000.0).contains(&rect.height)
            || rect.width <= 0.0
            || (original.height > original.width * 1.5 && source.text.chars().count() > 2)
        {
            return None;
        }
        Some(rect)
    }

    fn follows(&self, index: usize, next: usize) -> bool {
        let (Some(a), Some(b)) = (self.paragraph_rect(index), self.paragraph_rect(next)) else {
            return false;
        };
        let size = a.height.max(b.height);
        let step = b.y - a.y;
        (a.height - b.height).abs() <= 0.1 * size
            && (a.x - b.x).abs() <= size * 2.0
            && (0.8 * size..=2.1 * size).contains(&step)
    }

    /// Предлагает связный диапазон вокруг выбранной строки.
    pub fn paragraph_lines(&self, line: usize) -> Option<Range<usize>> {
        self.part_rect(Part::Line(line))?;
        let mut lines = line..line + 1;
        while lines.len() < Paragraph::MAX_LINES
            && lines.start > 0
            && self.follows(lines.start - 1, lines.start)
        {
            lines.start -= 1;
        }
        while lines.len() < Paragraph::MAX_LINES && self.follows(lines.end - 1, lines.end) {
            lines.end += 1;
        }
        (lines.len() > 1).then_some(lines)
    }

    fn edges(&self, lines: &[usize]) -> Result<(f32, f32), EditError> {
        if !(2..=Paragraph::MAX_LINES).contains(&lines.len())
            || !lines.windows(2).all(|pair| self.follows(pair[0], pair[1]))
        {
            return Err(unrelated());
        }
        let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
        for &index in lines {
            let rect = self.paragraph_rect(index).ok_or_else(unrelated)?;
            left = left.min(rect.x);
            right = right.max(rect.right());
        }
        Ok((left, right))
    }

    pub fn paragraph_width(
        &self,
        lines: &(impl Clone + IntoIterator<Item = usize>),
    ) -> Result<f32, EditError> {
        self.edges(&indices(lines))
            .map(|(left, right)| right - left)
    }

    /// Разбивка на строки для просмотра и для единственной транзакции.
    /// Точную ширину кодов исходного шрифта дополнительно проверяет запись PDF.
    pub fn wrap_paragraph<L: Clone + IntoIterator<Item = usize>>(
        &self,
        input: &Paragraph<L>,
    ) -> Result<Vec<LineEdit>, EditError> {
        self.wrap_columns(input, &[])
    }

    fn right_edge(
        &self,
        lines: &[usize],
        width: Option<f32>,
        paired: bool,
    ) -> Result<f32, EditError> {
        let (left, original) = self.edges(lines)?;
        let right = width.map_or(original, |width| left + width);
        if !right.is_finite()
            || right <= left
            || left < 0.0
            || right > self.straight_size().0 + 0.01
        {
            return Err(EditError::InvalidRegion);
        }
        // В колонке с разрывами в нумерации проверяем и исходную область:
        // между строками мог остаться фрагмент, не вошедший в абзац.
        let disjoint = lines.windows(2).any(|p| p[0] + 1 != p[1]);
        if paired || disjoint || right > original + 0.01 {
            let top = self.paragraph_rect(lines[0]).ok_or_else(unrelated)?.y;
            let bottom = self
                .paragraph_rect(lines[lines.len() - 1])
                .ok_or_else(unrelated)?
                .bottom();
            let edge = if disjoint || paired { left } else { original };
            let extra = Rect::new(edge, top, right - edge, bottom - top);
            if self.text.iter().enumerate().any(|(index, line)| {
                !line.is_blank()
                    && self.straight(&line.rect).intersects(&extra)
                    && !lines.contains(&index)
            }) || self
                .widgets
                .iter()
                .any(|w| self.straight(&w.rect).intersects(&extra))
            {
                return Err(EditError::InvalidParagraph(Phrase::new(
                    "на этой ширине абзац перекроет соседний текст или поле формы",
                    "the paragraph would overlap adjacent text or a form field at this width",
                )));
            }
        }
        Ok(right)
    }

    /// Вторая колонка задаётся явным списком, в том числе при применении
    /// предпросмотра. При несовпадении геометрии отказываем до правки.
    pub fn wrap_columns<L: Clone + IntoIterator<Item = usize>>(
        &self,
        input: &Paragraph<L>,
        next: &[usize],
    ) -> Result<Vec<LineEdit>, EditError> {
        let lines = indices(&input.lines);
        let right = self.right_edge(&lines, input.width, !next.is_empty())?;
        let second = if next.is_empty() {
            right
        } else {
            if self.next_column(&lines).as_deref() != Some(next) || right >= self.edges(next)?.0 {
                return Err(EditError::InvalidParagraph(Phrase::new(
                    "выберите две непересекающиеся колонки по 2–50 строк на одной высоте",
                    "select two separate columns of 2–50 aligned lines each",
                )));
            }
            self.right_edge(next, input.width, true)?
        };
        if input.text.chars().take(MAX_CHARS + 1).count() > MAX_CHARS {
            return Err(overflow());
        }
        let text = input.text.replace("\r\n", "\n").replace('\r', "\n");
        if text.is_empty()
            || text.starts_with('\n')
            || text.ends_with('\n')
            || text
                .split('\n')
                .any(|line| line.trim() != line || line.chars().any(char::is_control))
        {
            return Err(EditError::InvalidParagraph(Phrase::new(
                "уберите управляющие символы, пробелы по краям строк и пустые строки по краям абзаца",
                "remove control characters, spaces at line edges and empty lines at paragraph edges",
            )));
        }
        if input.font == ParagraphFont::UbuntuLight
            && let Some(symbol) = ro_lettering::missing(&text)
        {
            return Err(EditError::NoSymbol(symbol));
        }

        let mut rows = Vec::with_capacity(lines.len() + next.len());
        let mut rest = Some(text.as_str());
        for (n, &index) in lines.iter().chain(next).enumerate() {
            let mut edit = self.line_edit(index).ok_or_else(unrelated)?;
            let right = if n < lines.len() { right } else { second };
            let room = right - self.paragraph_rect(index).ok_or_else(unrelated)?.x;
            if room <= 0.0 {
                return Err(overflow());
            }
            let row = if let Some(pending) = rest {
                let (hard, following) = pending
                    .split_once('\n')
                    .map_or((pending, None), |(line, rest)| (line, Some(rest)));
                let split = fit(hard, &edit, input.font, room)?;
                rest = if split < hard.len() {
                    Some(&hard[split + 1..])
                } else {
                    following
                };
                &hard[..split]
            } else {
                ""
            };
            if row.chars().count() > MAX_TEXT {
                return Err(overflow());
            }
            row.clone_into(&mut edit.text);
            edit.font = input.font;
            edit.paragraph_width = Some(room);
            rows.push(edit);
        }
        if rest.is_some() {
            return Err(overflow());
        }
        Ok(rows)
    }
}

/// Переносим только на одиночном пробеле. Не обрезаем длинные слова,
/// не разбиваем неразрывные пробелы и не теряем цепочки пробелов.
fn fit(text: &str, edit: &LineEdit, font: ParagraphFont, room: f32) -> Result<usize, EditError> {
    let source = &edit.origin;
    let size = match font {
        ParagraphFont::Original => {
            source.rect.width / ro_lettering::width(&source.text, 1.0).max(0.1)
        }
        ParagraphFont::UbuntuLight => source.rect.height,
    } * edit.scale;
    let mut filled = 0.0;
    let mut split = None;
    for (at, symbol) in text.char_indices() {
        if symbol == ' '
            && !text[..at].ends_with(char::is_whitespace)
            && !text[at + 1..].starts_with(char::is_whitespace)
        {
            split = Some(at);
        }
        filled += ro_lettering::width(symbol.encode_utf8(&mut [0; 4]), size);
        if !filled.is_finite() || filled > room + 0.01 {
            return split.ok_or_else(overflow);
        }
    }
    Ok(text.len())
}

impl Document {
    /// Все строки заменяются вместе, отмена восстанавливает и очищенные места.
    pub fn change_paragraph<L: Clone + IntoIterator<Item = usize>>(
        &self,
        page: usize,
        input: &Paragraph<L>,
    ) -> Result<PdfTransaction, EditError> {
        self.change_columns(page, input, &[])
    }

    /// Перенос в явно выбранную правую колонку входит в ту же отмену.
    pub fn change_columns<L: Clone + IntoIterator<Item = usize>>(
        &self,
        page: usize,
        input: &Paragraph<L>,
        next: &[usize],
    ) -> Result<PdfTransaction, EditError> {
        let sheet = self.page(page)?;
        let rows = sheet.wrap_columns(input, next)?;
        let mut operations = Vec::new();
        let lines = indices(&input.lines);
        let first = *lines.first().ok_or_else(unrelated)?;
        for (line, mut edit) in lines.into_iter().chain(next.iter().copied()).zip(rows) {
            let known = sheet.line_edit(line).ok_or_else(unrelated)?;
            if edit.text == known.text && edit.font == known.font && known.paragraph_width.is_none()
            {
                continue;
            }
            if edit.text == edit.origin.text && edit.font == ParagraphFont::Original {
                edit.paragraph_width = None;
            }
            if edit != known {
                let edit = (!edit.is_idle()).then(|| Box::new(edit));
                operations.push(Operation::SetLine { page, line, edit });
            }
        }
        if operations.is_empty() {
            return Err(EditError::InvalidParagraph(Phrase::new(
                "абзац не изменился",
                "the paragraph is unchanged",
            )));
        }
        let name = Phrase::new("Правка абзаца PDF", "Edit PDF paragraph");
        Ok(PdfTransaction::new(name, operations).select(Selection {
            page,
            part: Some(Part::Line(first)),
            ..Selection::default()
        }))
    }
}
