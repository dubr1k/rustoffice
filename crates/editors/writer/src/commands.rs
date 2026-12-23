use std::ops::Range;

use ro_i18n::Phrase;

use crate::review::is_deleted;
use crate::{
    Alignment, Document, EditError, Fragment, ListMark, Operation, Paragraph, ParagraphId,
    Position, Selection, StyleKind, TextFormat, WriterTransaction,
};

/// Найденный фрагмент.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub paragraph: ParagraphId,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatChange {
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Strike(bool),
    HalfPoints(u16),
    Color([u8; 3]),
    Font(String),
    /// Символьный стиль. `None` возвращает вид стиля абзаца.
    Style(Option<String>),
}

impl FormatChange {
    pub(crate) fn apply(&self, format: &mut TextFormat) {
        match self {
            Self::Bold(value) => format.bold = Some(*value),
            Self::Italic(value) => format.italic = Some(*value),
            Self::Underline(value) => format.underline = Some(*value),
            Self::Strike(value) => format.strike = Some(*value),
            Self::HalfPoints(value) => format.half_points = Some(*value),
            Self::Color(value) => format.color = Some(*value),
            Self::Font(name) => format.font = Some(name.clone()),
            Self::Style(style) => format.style.clone_from(style),
        }
    }
}

/// Составляют транзакции из простых операций. Документ при этом не меняется.
impl Document {
    /// Заменяет выделение текстом. Перевод строки начинает новый абзац.
    pub fn insert_text(
        &self,
        selection: &Selection,
        text: &str,
    ) -> Result<WriterTransaction, EditError> {
        let (start, end) = self.ordered(selection);
        if !text.is_empty()
            && let Some(prompt) = self.prompt_at(start, end)
        {
            return Ok(self.type_over_prompt(&prompt, text));
        }
        if self.tracks_changes && start != end {
            return self.beside_deleted((start, end), |document, at| {
                document.insert_text(&Selection::caret(at), text)
            });
        }
        let mut operations = self.deletion(start, end)?;
        let content = &self.paragraph(start.paragraph)?.content;
        let format = typing_format(self, content, start.offset);
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = normalized.split('\n');
        let first = Fragment::plain(lines.next().unwrap_or_default(), format.clone());
        let mut caret = Position::new(start.paragraph, start.offset + first.len());
        let rest: Vec<&str> = lines.collect();
        if rest.is_empty() {
            operations.push(Operation::Replace {
                paragraph: start.paragraph,
                range: start.offset..start.offset,
                with: first,
            });
        } else {
            caret = self.insert_lines(&mut operations, start, end, first, &rest, &format)?;
        }
        Ok(
            WriterTransaction::new(Phrase::new("Ввод текста", "Typing"), operations)
                .select(Selection::caret(caret)),
        )
    }

    fn insert_lines(
        &self,
        operations: &mut Vec<Operation>,
        start: Position,
        end: Position,
        first: Fragment,
        rest: &[&str],
        format: &TextFormat,
    ) -> Result<Position, EditError> {
        let index = self.index_of(start.paragraph)?;
        let source = &self.paragraphs()[index];
        let tail_source = &self.paragraph(end.paragraph)?.content;
        let tail = tail_source.slice(end.offset..tail_source.len())?;
        if let Some(object) = tail.objects().iter().find(|object| !object.is_removable()) {
            return Err(EditError::ProtectedObject {
                what: object.label.clone(),
            });
        }
        // Новый конец получают все части, кроме последней: у неё прежний.
        if source.mark != format.revision {
            operations.push(Operation::Mark(start.paragraph, format.revision.clone()));
        }
        let mut caret = start;
        for (number, line) in rest.iter().enumerate() {
            let id = ParagraphId(self.next_id + number as u32);
            // Закладка заголовка на следующий абзац не переходит.
            let plain = TextFormat {
                bookmarks: Vec::new(),
                control: None,
                ..format.clone()
            };
            let mut paragraph = Paragraph {
                id,
                content: Fragment::plain(line, plain),
                origin: None,
                template: source.origin.or(source.template),
                section: None,
                mark: match number + 1 == rest.len() {
                    true => self.paragraph(end.paragraph)?.mark.clone(),
                    false => format.revision.clone(),
                },
                ..source.clone()
            };
            if tail.is_empty() {
                let style = self.style_after(paragraph.style.as_deref());
                self.continue_with(&mut paragraph, style);
            }
            caret = Position::new(id, paragraph.len());
            if number + 1 == rest.len() {
                paragraph.content.extend(tail.clone());
            }
            operations.push(Operation::Insert {
                index: index + 1 + number,
                paragraph: Box::new(paragraph),
            });
        }
        // После удаления выделения хвост стоит сразу за точкой вставки. Убирать
        // его можно, когда он уже есть в последнем из новых абзацев.
        operations.push(Operation::Split {
            paragraph: start.paragraph,
            range: start.offset..start.offset + tail.len(),
            with: first,
            into: caret,
        });
        // Раздел завершает последняя из частей абзаца. Граница переходит
        // отдельно: вместе с ней абзац нельзя убрать, и отмена не прошла бы.
        if source.section.is_some() {
            operations.push(Operation::Section(Some(start.paragraph), None));
            operations.push(Operation::Section(
                Some(caret.paragraph),
                source.section.clone(),
            ));
        }
        Ok(caret)
    }

    /// Стиль нового абзаца. Номер прежнего стиля к другому не переходит.
    fn continue_with(&self, paragraph: &mut Paragraph, style: Option<String>) {
        if style == paragraph.style {
            return;
        }
        let list = |id: Option<&str>| {
            let style = id
                .or(self.default_style.as_deref())
                .and_then(|id| self.style(id));
            style.and_then(|style| style.list.clone())
        };
        let own = paragraph.list.as_ref();
        let own = own.map(|mark| (mark.list.clone(), mark.level));
        if own == list(paragraph.style.as_deref()) {
            paragraph.list = list(style.as_deref()).map(|(list, level)| ListMark {
                list,
                level,
                label: String::new(),
                number: 0,
            });
        }
        paragraph.style = style;
    }

    /// Операции, удаляющие текст между двумя точками.
    fn deletion(&self, start: Position, end: Position) -> Result<Vec<Operation>, EditError> {
        if start == end {
            return Ok(Vec::new());
        }
        if self.tracks_changes {
            return Ok(self.mark_deleted(start, end)?.operations);
        }
        self.check_field_edges(start, end)?;
        let first = self.index_of(start.paragraph)?;
        let last = self.index_of(end.paragraph)?;
        if first == last {
            let removed = self
                .paragraph(start.paragraph)?
                .content
                .slice(start.offset..end.offset)?;
            return Ok(vec![Operation::Replace {
                paragraph: start.paragraph,
                range: start.offset..end.offset,
                with: removed.only(is_deleted)?,
            }]);
        }
        let paragraphs = self.paragraphs();
        if paragraphs[first..=last]
            .iter()
            .any(|paragraph| paragraph.place != paragraphs[first].place)
        {
            return Err(EditError::Structure(Phrase::new(
                "выделение захватывает границу ячейки, удаление структуры таблицы пока недоступно",
                "the selection crosses a cell border; deleting table structure is not available yet",
            )));
        }
        let head = &paragraphs[first];
        let tail = &paragraphs[last];
        let mut with = head
            .content
            .slice(start.offset..head.len())?
            .only(is_deleted)?;
        with.extend(tail.content.slice(end.offset..tail.len())?);
        let mut operations = vec![Operation::Replace {
            paragraph: head.id,
            range: start.offset..head.len(),
            with,
        }];
        if head.mark != tail.mark {
            operations.push(Operation::Mark(head.id, tail.mark.clone()));
        }
        // Граница раздела после последнего абзаца остаётся после первого.
        if last > first && tail.section.is_some() && head.section.is_none() {
            operations.push(Operation::Section(Some(tail.id), None));
            operations.push(Operation::Section(Some(head.id), tail.section.clone()));
        }
        for (index, paragraph) in paragraphs[first + 1..=last].iter().enumerate() {
            let is_last = first + 1 + index == last;
            // Хвост последнего абзаца уже перенесён, его объекты не теряются.
            if is_last && end.offset < tail.len() {
                let kept = tail.content.slice(end.offset..tail.len())?;
                if kept.objects().iter().any(|object| !object.is_removable()) {
                    return Err(EditError::Structure(Phrase::new(
                        "соединение абзацев со сносками и полями пока недоступно",
                        "joining paragraphs with footnotes or fields is not available yet",
                    )));
                }
            }
            operations.push(Operation::Remove {
                paragraph: paragraph.id,
            });
        }
        Ok(operations)
    }

    pub fn delete_selection(&self, selection: &Selection) -> Result<WriterTransaction, EditError> {
        self.delete_range(selection, false)
    }

    /// Помеченный удалённым текст остаётся на месте. Курсор встаёт с той
    /// стороны, куда двигалось удаление, иначе оно упёрлось бы в этот текст.
    fn delete_range(
        &self,
        selection: &Selection,
        is_forward: bool,
    ) -> Result<WriterTransaction, EditError> {
        let (start, end) = self.ordered(selection);
        let label = Phrase::new("Удаление", "Delete");
        if self.tracks_changes && start != end {
            let deleted = self.mark_deleted(start, end)?;
            let caret = deleted.position(if is_forward { end } else { start });
            let edit = WriterTransaction::new(label, deleted.operations);
            return Ok(edit.select(Selection::caret(caret)));
        }
        let operations = self.deletion(start, end)?;
        Ok(WriterTransaction::new(label, operations).select(Selection::caret(start)))
    }

    /// Удаляет выделение или символ перед курсором.
    pub fn delete_backward(&self, selection: &Selection) -> Result<WriterTransaction, EditError> {
        let (start, end) = self.ordered(selection);
        if start != end {
            return self.delete_selection(selection);
        }
        self.delete_selection(&Selection {
            anchor: self.previous(end),
            head: end,
        })
    }

    pub fn delete_forward(&self, selection: &Selection) -> Result<WriterTransaction, EditError> {
        let (start, end) = self.ordered(selection);
        if start != end {
            return self.delete_range(selection, true);
        }
        let head = self.next(start);
        self.delete_range(
            &Selection {
                anchor: start,
                head,
            },
            true,
        )
    }

    /// Предыдущее положение курсора. Составной символ не разрывается.
    pub fn previous(&self, position: Position) -> Position {
        let position = self.clamp(position);
        let Ok(index) = self.index_of(position.paragraph) else {
            return position;
        };
        let text = &self.paragraphs()[index].text()[..position.offset];
        match ro_text::last_symbol(text) {
            Some(offset) => Position::new(position.paragraph, offset),
            None if index > 0 => {
                let paragraph = &self.paragraphs()[index - 1];
                Position::new(paragraph.id, paragraph.len())
            }
            None => position,
        }
    }

    pub fn next(&self, position: Position) -> Position {
        let position = self.clamp(position);
        let Ok(index) = self.index_of(position.paragraph) else {
            return position;
        };
        let text = &self.paragraphs()[index].text()[position.offset..];
        if let Some(length) = ro_text::symbol_length(text) {
            return Position::new(position.paragraph, position.offset + length);
        }
        match self.paragraphs().get(index + 1) {
            Some(paragraph) => Position::new(paragraph.id, 0),
            None => position,
        }
    }

    pub fn set_style(
        &self,
        selection: &Selection,
        style: Option<&str>,
    ) -> Result<WriterTransaction, EditError> {
        let list = style
            .or(self.default_style.as_deref())
            .and_then(|id| self.style(id))
            .and_then(|style| style.list.clone());
        let mut operations = Vec::new();
        for paragraph in self.touched(selection)? {
            operations.extend(self.assign_style(paragraph, style, list.clone()));
        }
        Ok(WriterTransaction::new(
            Phrase::new("Стиль абзаца", "Paragraph style"),
            operations,
        ))
    }

    /// Делает абзацы заголовками. Если такого стиля в файле нет, он
    /// добавляется, как в Word.
    pub fn set_heading(
        &self,
        selection: &Selection,
        level: u8,
    ) -> Result<WriterTransaction, EditError> {
        if let Some(style) = self.heading_style(level) {
            return self.set_style(selection, Some(&style.id));
        }
        let level = level.clamp(1, 9);
        let mut operations = Vec::new();
        let style =
            crate::field::style::built_in(self, &format!("heading {level}"), &mut operations);
        for paragraph in self.touched(selection)? {
            operations.extend(self.assign_style(paragraph, Some(&style), None));
        }
        Ok(WriterTransaction::new(
            Phrase::new("Стиль абзаца", "Paragraph style"),
            operations,
        ))
    }

    pub fn set_page_rule(
        &self,
        selection: &Selection,
        rule: crate::PageRule,
        enabled: bool,
    ) -> Result<WriterTransaction, EditError> {
        let operations = self
            .touched(selection)?
            .map(|paragraph| Operation::SetPageRule {
                paragraph: paragraph.id,
                rule,
                value: Some(enabled),
            })
            .collect();
        Ok(WriterTransaction::new(
            Phrase::new("Положение на странице", "Pagination"),
            operations,
        ))
    }

    pub fn set_alignment(
        &self,
        selection: &Selection,
        alignment: Alignment,
    ) -> Result<WriterTransaction, EditError> {
        let operations = self
            .touched(selection)?
            .map(|paragraph| Operation::SetAlignment {
                paragraph: paragraph.id,
                alignment: Some(alignment),
            })
            .collect();
        Ok(WriterTransaction::new(
            Phrase::new("Выравнивание", "Alignment"),
            operations,
        ))
    }

    /// Превращает абзацы в пункты списка. `None` убирает их из списка.
    pub fn set_list(
        &self,
        selection: &Selection,
        list: Option<(&str, u8)>,
    ) -> Result<WriterTransaction, EditError> {
        let operations = self
            .touched(selection)?
            .map(|paragraph| Operation::SetList {
                paragraph: paragraph.id,
                list: list.map(|(list, level)| ListMark {
                    list: list.to_owned(),
                    level,
                    label: String::new(),
                    number: 0,
                }),
            })
            .collect();
        Ok(WriterTransaction::new(
            Phrase::new("Список", "List"),
            operations,
        ))
    }

    pub(crate) fn touched(
        &self,
        selection: &Selection,
    ) -> Result<impl Iterator<Item = &Paragraph>, EditError> {
        let (start, end) = self.ordered(selection);
        let first = self.index_of(start.paragraph)?;
        let last = self.index_of(end.paragraph)?;
        Ok(self.paragraphs()[first..=last].iter())
    }

    pub fn set_format(
        &self,
        selection: &Selection,
        change: FormatChange,
    ) -> Result<WriterTransaction, EditError> {
        match &change {
            FormatChange::Font(name) if !is_font_name(name) => {
                return Err(EditError::Structure(Phrase::new(
                    "имя шрифта занимает от 1 до 200 знаков",
                    "a font name has 1 to 200 characters",
                )));
            }
            FormatChange::Style(Some(id)) => {
                let known = self.style(id);
                known
                    .filter(|style| style.kind == StyleKind::Character)
                    .ok_or_else(|| EditError::UnknownStyle(id.clone()))?;
            }
            _ => {}
        }
        Ok(WriterTransaction::new(
            Phrase::new("Оформление", "Formatting"),
            self.restyle_text(selection, |format| change.apply(format))?,
        ))
    }

    /// Меняет прямое оформление выделенного текста.
    pub(crate) fn restyle_text(
        &self,
        selection: &Selection,
        change: impl Fn(&mut TextFormat),
    ) -> Result<Vec<Operation>, EditError> {
        let (start, end) = self.ordered(selection);
        let mut operations = Vec::new();
        for paragraph in self.touched(selection)? {
            let from = if paragraph.id == start.paragraph {
                start.offset
            } else {
                0
            };
            let to = if paragraph.id == end.paragraph {
                end.offset
            } else {
                paragraph.len()
            };
            if from < to {
                let fragment = paragraph.content.slice(from..to)?;
                operations.push(Operation::Replace {
                    paragraph: paragraph.id,
                    range: from..to,
                    with: fragment.restyle(&change),
                });
            }
        }
        Ok(operations)
    }

    /// Заменяет диапазон абзаца, сохраняя оформление первого символа диапазона.
    pub fn replace_range(
        &self,
        paragraph: ParagraphId,
        range: Range<usize>,
        text: &str,
    ) -> Result<WriterTransaction, EditError> {
        let content = &self.paragraph(paragraph)?.content;
        let removed = content.slice(range.clone())?;
        // Удалённое исправлением остаётся рецензенту.
        let struck = removed.only(is_deleted)?;
        let mut runs = removed.runs().iter();
        let Some(first) = runs.find(|run| !is_deleted(&run.format)) else {
            let range = range.end..range.end;
            let format = typing_format(self, content, range.start);
            return Ok(replacement(paragraph, range, Fragment::plain(text, format)));
        };
        if self.tracks_changes {
            let place = |offset| Position::new(paragraph, offset);
            let ends = (place(range.start), place(range.end));
            return self.beside_deleted(ends, |document, at| {
                let content = &document.paragraph(at.paragraph)?.content;
                let format = TextFormat {
                    revision: document.inserted_mark(content, at.offset),
                    ..first.format.clone()
                };
                let with = Fragment::plain(text, format);
                Ok(replacement(at.paragraph, at.offset..at.offset, with))
            });
        }
        let mut with = struck;
        with.extend(Fragment::plain(text, first.format.clone()));
        Ok(replacement(paragraph, range, with))
    }

    /// Все вхождения строки. Удалённый рецензентом текст пропускается.
    pub fn find(&self, needle: &str) -> Vec<Match> {
        if needle.is_empty() {
            return Vec::new();
        }
        self.paragraphs()
            .iter()
            .flat_map(|paragraph| {
                paragraph
                    .text()
                    .match_indices(needle)
                    .map(|(at, found)| at..at + found.len())
                    .filter(|range| !paragraph.is_struck(range))
                    .map(|range| Match {
                        paragraph: paragraph.id,
                        range,
                    })
            })
            .collect()
    }
}

pub(crate) fn is_font_name(name: &str) -> bool {
    let is_short = (1..=200).contains(&name.trim().chars().count());
    is_short && !name.contains(char::is_control)
}

fn replacement(paragraph: ParagraphId, range: Range<usize>, with: Fragment) -> WriterTransaction {
    let caret = Position::new(paragraph, range.start + with.len());
    let operation = Operation::Replace {
        paragraph,
        range,
        with,
    };
    let label = Phrase::new("Замена текста", "Replace text");
    WriterTransaction::single(label, operation).select(Selection::caret(caret))
}

/// Оформление набираемого текста. Он не становится частью чужого исправления
/// и не продолжает ссылку, обсуждение и закладку, которые закончились перед курсором.
pub(crate) fn typing_format(document: &Document, content: &Fragment, offset: usize) -> TextFormat {
    let mut format = content.format_before(offset);
    format.revision = document.inserted_mark(content, offset);
    if crate::note::follows_mark(content, offset) {
        format.style = None;
    }
    let is_marked = !format.comments.is_empty() || !format.bookmarks.is_empty();
    if format.link.is_some() || is_marked {
        let is_last = offset == content.len();
        let after = content.format_after(offset);
        if format.link != after.link {
            crate::link::detach_link(&mut format);
        }
        format.comments.retain(|id| after.comments.contains(id));
        // Дописанный заголовок остаётся целым в оглавлении и ссылках.
        format.bookmarks.retain(|name| {
            after.bookmarks.contains(name) || (is_last && crate::bookmark::is_hidden(name))
        });
    }
    // Текст можно дописать в конце элемента, а список, флажок и дату — нет.
    if let Some(control) = &format.control {
        let after = content.format_after(offset).control;
        let is_inside = after.is_some_and(|after| after.id == control.id);
        if !is_inside && !control.kind.is_text() {
            format.control = None;
        }
    }
    format
}
