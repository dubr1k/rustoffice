use std::ops::Range;

use ro_equations::Equation;
use ro_i18n::Phrase;
use ro_session::Model;

use crate::{
    Alignment, Document, EditError, EquationPlace, Fragment, ListMark, Paragraph, ParagraphId,
    Place, RevisionKind, Selection,
};

/// Простейшие правки. Сложные действия составляются из них в транзакцию.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    InsertTable(Box<crate::TableContent>),
    RemoveTable(usize),
    BorderStyle(usize, crate::BorderSide, crate::BorderStyle),
    TableBorders(usize, crate::TableBorders),
    /// Признак повтора у каждой строки таблицы.
    HeadingRows(usize, Vec<bool>),
    /// Вставляет строку или столбец таблицы.
    InsertLine(Box<crate::LineContent>),
    RemoveLine {
        table: usize,
        axis: crate::Axis,
        index: u32,
        /// Ширины оставшихся столбцов.
        widths: Vec<u32>,
    },
    /// Заменяет часть таблицы: объединения, разделения и их последствия.
    Cells(Box<crate::CellsContent>),
    ColumnPair(usize, usize, [u32; 2]),
    /// Положение объекта с этим номером в абзаце.
    ImageWrap(ParagraphId, usize, crate::ImageWrap),
    ImageSize(ParagraphId, usize, (f32, f32)),
    /// Поворот и обрезка рисунка с этим номером в абзаце.
    PictureLook(ParagraphId, usize, crate::PictureLook),
    /// Вид и данные диаграммы с этим номером в абзаце.
    Chart(ParagraphId, usize, Box<crate::EmbeddedChart>),
    /// Вид и текст фигуры с этим номером в абзаце.
    Shape(ParagraphId, usize, Box<crate::EmbeddedShape>),
    ParagraphLayout(ParagraphId, Box<crate::ParagraphFormat>),
    /// Разметка раздела, который завершает абзац, или последнего раздела.
    /// `None` убирает границу раздела.
    Section(Option<ParagraphId>, Option<Box<crate::Section>>),
    Replace {
        paragraph: ParagraphId,
        range: Range<usize>,
        with: Fragment,
    },
    /// Заменяет конец абзаца, когда его текст уже перенесён в новый. Чужая
    /// правка этого текста идёт за ним.
    Split {
        paragraph: ParagraphId,
        /// Перенесённый конец абзаца.
        range: Range<usize>,
        with: Fragment,
        /// Абзац и место в нём, где теперь начинается этот текст.
        into: crate::Position,
    },
    SetStyle {
        paragraph: ParagraphId,
        style: Option<String>,
    },
    SetPageRule {
        paragraph: ParagraphId,
        rule: crate::PageRule,
        value: Option<bool>,
    },
    SetAlignment {
        paragraph: ParagraphId,
        alignment: Option<Alignment>,
    },
    /// Список и уровень. `None` превращает пункт в обычный абзац.
    SetList {
        paragraph: ParagraphId,
        list: Option<ListMark>,
    },
    /// Записывает стиль целиком, добавляет новый или убирает ненужный.
    PutStyle {
        /// Место нового стиля среди остальных.
        index: usize,
        id: String,
        style: Option<Box<crate::Style>>,
    },
    /// Добавляет определение списка или убирает неиспользуемое.
    PutList(String, Option<Box<crate::List>>),
    /// Вставляет абзац перед указанным местом списка.
    Insert {
        index: usize,
        paragraph: Box<Paragraph>,
    },
    Remove {
        paragraph: ParagraphId,
    },
    /// Ставит знак сноски вместе с её текстом.
    InsertNote(Box<crate::NoteContent>),
    RemoveNote(crate::Position),
    NoteText(crate::NoteKind, String, String),
    /// Обсуждения целиком. Их текст помечает [`crate::TextFormat`].
    SetComments(Vec<crate::Comment>),
    /// Источники целиком.
    SetSources(Box<crate::Sources>),
    /// Сведения о файле целиком.
    SetProperties(Box<ro_properties::Properties>),
    /// Проект VBA целиком. `None` — макросов нет.
    SetMacros(Option<std::sync::Arc<ro_macros::Project>>),
    /// Правка внутри колонтитула. Она сама открывает его, поэтому отмена
    /// показывает, что вернулось.
    Within(crate::BandPlace, Box<Operation>),
    /// Открывает колонтитул или возвращает текст документа.
    Open(Option<crate::BandPlace>),
    /// Свои колонтитулы у чётных страниц.
    EvenPages(bool),
    /// Запись исправлений.
    TrackChanges(bool),
    /// Включает или снимает ограничение правки.
    Protect(Option<Box<crate::Protection>>),
    /// Исправление конца абзаца.
    Mark(ParagraphId, Option<crate::RevisionMark>),
    /// Меняет содержимое формулы. Сама она остаётся на месте.
    SetEquation {
        place: EquationPlace,
        equation: Equation,
    },
    /// Новое вложение меняет только одну ссылку, сохраняя исходный узел рисунка.
    PictureData(ParagraphId, usize, String, Option<std::sync::Arc<[u8]>>),
}

impl Model for Document {
    type Operation = Operation;
    type Selection = Selection;
    type Error = EditError;

    fn apply(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        match operation {
            Operation::Within(place, inner) => {
                self.enter_band(*place)?;
                let back = self.run(inner)?;
                Ok(Operation::Within(*place, Box::new(back)))
            }
            Operation::Open(place) => {
                let old = self.open_band();
                match place {
                    Some(place) => self.enter_band(*place)?,
                    None => drop(self.leave_band()),
                }
                Ok(Operation::Open(old))
            }
            _ => {
                self.leave_band();
                self.run(operation)
            }
        }
    }

    fn complete(&self, operations: Vec<Operation>) -> Result<Vec<Operation>, EditError> {
        self.check_protection(&operations)?;
        Ok(operations)
    }

    /// Правка открытого колонтитула должна вернуться в него и после закрытия.
    fn seal(&self, operation: Operation) -> Operation {
        match (self.open_band(), &operation) {
            (None, _) | (_, Operation::Within(..) | Operation::Open(_)) => operation,
            (Some(place), _) => Operation::Within(place, Box::new(operation)),
        }
    }

    fn settle(&mut self) {
        self.renumber();
    }
}

impl Document {
    pub(crate) fn run(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        match operation {
            Operation::Within(..) | Operation::Open(_) => Err(EditError::InvalidFragment),
            Operation::EvenPages(value) => {
                let old = std::mem::replace(&mut self.has_even, *value);
                Ok(Operation::EvenPages(old))
            }
            Operation::TrackChanges(value) => {
                let old = std::mem::replace(&mut self.tracks_changes, *value);
                Ok(Operation::TrackChanges(old))
            }
            Operation::Protect(protection) => {
                let new = protection.as_deref().cloned();
                let old = std::mem::replace(&mut self.protection, new);
                Ok(Operation::Protect(old.map(Box::new)))
            }
            Operation::Mark(id, mark) => {
                let index = self.index_of(*id)?;
                let old = std::mem::replace(&mut self.paragraphs[index].mark, mark.clone());
                Ok(Operation::Mark(*id, old))
            }
            Operation::InsertTable(content) => self.put_table(content),
            Operation::RemoveTable(number) => self.take_table(*number),
            Operation::BorderStyle(number, side, style) => {
                let table = self
                    .tables
                    .get_mut(*number)
                    .filter(|t| {
                        t.can_set_borders()
                            && t.borders.side(*side) == Some(true)
                            && !t.border_styles[*side as usize].protected
                            && !style.protected
                            && (2..=96).contains(&style.eighths)
                    })
                    .ok_or(EditError::InvalidFragment)?;
                Ok(Operation::BorderStyle(
                    *number,
                    *side,
                    std::mem::replace(&mut table.border_styles[*side as usize], *style),
                ))
            }
            Operation::HeadingRows(number, flags) => self.swap_headings(*number, flags),
            Operation::TableBorders(number, borders) => {
                let table = self
                    .tables
                    .get_mut(*number)
                    .filter(|t| t.can_set_borders() && *borders != crate::TableBorders::Custom)
                    .ok_or(EditError::InvalidFragment)?;
                Ok(Operation::TableBorders(
                    *number,
                    std::mem::replace(&mut table.borders, *borders),
                ))
            }
            Operation::InsertLine(content) => self.insert_line(content),
            Operation::RemoveLine {
                table,
                axis,
                index,
                widths,
            } => self.remove_line(*table, *axis, *index, widths),
            Operation::Cells(content) => self.swap_cells(content),
            Operation::ColumnPair(table, first, widths) => {
                let pair = self
                    .tables
                    .get_mut(*table)
                    .and_then(|t| t.widths.get_mut(*first..))
                    .and_then(|s| s.first_chunk_mut::<2>())
                    .ok_or_else(crate::sizing::invalid_column)?;
                Ok(Operation::ColumnPair(
                    *table,
                    *first,
                    std::mem::replace(pair, *widths),
                ))
            }
            Operation::ImageWrap(id, index, mode) => self.swap_wrap(*id, *index, *mode),
            Operation::PictureData(id, index, name, data) => {
                self.swap_picture(*id, *index, name, data.clone())
            }
            Operation::PictureLook(id, index, look) => self.swap_look(*id, *index, *look),
            Operation::Chart(id, index, chart) => self.swap_chart(*id, *index, chart),
            Operation::Shape(id, index, shape) => self.swap_shape(*id, *index, shape),
            Operation::ImageSize(id, index, size) => {
                let at = self.index_of(*id)?;
                let current = self.paragraphs[at]
                    .content
                    .object_mut(*index)
                    .filter(|o| o.kind.is_framed())
                    .and_then(|o| o.size.as_mut())
                    .ok_or_else(crate::sizing::invalid_image)?;
                Ok(Operation::ImageSize(
                    *id,
                    *index,
                    std::mem::replace(current, *size),
                ))
            }
            Operation::ParagraphLayout(id, format) => {
                let index = self.index_of(*id)?;
                Ok(Operation::ParagraphLayout(
                    *id,
                    Box::new(std::mem::replace(
                        &mut self.paragraphs[index].format,
                        (**format).clone(),
                    )),
                ))
            }
            Operation::Section(None, section) => {
                let section = section.as_deref().ok_or(EditError::InvalidFragment)?;
                let old = std::mem::replace(&mut self.last_section, section.clone());
                Ok(Operation::Section(None, Some(Box::new(old))))
            }
            Operation::Section(Some(id), section) => {
                let index = self.index_of(*id)?;
                let paragraph = &mut self.paragraphs[index];
                if paragraph.place != Place::Body {
                    return Err(EditError::InvalidFragment);
                }
                let old = std::mem::replace(&mut paragraph.section, section.clone());
                Ok(Operation::Section(Some(*id), old))
            }
            Operation::Replace {
                paragraph,
                range,
                with,
            } => self.replace(*paragraph, range.clone(), with, &[]),
            Operation::Split {
                paragraph,
                range,
                with,
                into,
            } => {
                let moved = self.paragraph(into.paragraph)?.content.objects().to_vec();
                self.replace(*paragraph, range.clone(), with, &moved)
            }
            Operation::SetStyle { paragraph, style } => {
                if let Some(id) = style
                    && self.style(id).is_none()
                {
                    return Err(EditError::UnknownStyle(id.clone()));
                }
                let index = self.index_of(*paragraph)?;
                let previous = std::mem::replace(&mut self.paragraphs[index].style, style.clone());
                Ok(Operation::SetStyle {
                    paragraph: *paragraph,
                    style: previous,
                })
            }
            Operation::SetPageRule {
                paragraph,
                rule,
                value,
            } => {
                let index = self.index_of(*paragraph)?;
                let slot = rule.slot(&mut self.paragraphs[index].format);
                Ok(Operation::SetPageRule {
                    paragraph: *paragraph,
                    rule: *rule,
                    value: std::mem::replace(slot, *value),
                })
            }
            Operation::SetAlignment {
                paragraph,
                alignment,
            } => {
                let index = self.index_of(*paragraph)?;
                let slot = &mut self.paragraphs[index].format.alignment;
                let previous = std::mem::replace(slot, *alignment);
                Ok(Operation::SetAlignment {
                    paragraph: *paragraph,
                    alignment: previous,
                })
            }
            Operation::SetList { paragraph, list } => {
                if let Some(mark) = list
                    && self.numbering.level(&mark.list, mark.level).is_none()
                {
                    return Err(EditError::Structure(Phrase::new(
                        "в документе нет такого списка",
                        "the document has no such list",
                    )));
                }
                let index = self.index_of(*paragraph)?;
                let previous = std::mem::replace(&mut self.paragraphs[index].list, list.clone());
                Ok(Operation::SetList {
                    paragraph: *paragraph,
                    list: previous,
                })
            }
            Operation::Insert { index, paragraph } => {
                if *index > self.paragraphs.len() {
                    return Err(EditError::Structure(Phrase::new(
                        "место вставки вне документа",
                        "the insertion point is outside the document",
                    )));
                }
                // Свои номера растут, поэтому новый абзац не нужно искать среди всех.
                let is_new = self.lane.owns(paragraph.id.0) && paragraph.id.0 >= self.next_id;
                if !is_new && self.index_of(paragraph.id).is_ok() {
                    return Err(EditError::Structure(Phrase::new(
                        "абзац с таким номером уже есть",
                        "a paragraph with this id already exists",
                    )));
                }
                self.meet(paragraph.id);
                self.paragraphs.insert(*index, (**paragraph).clone());
                Ok(Operation::Remove {
                    paragraph: paragraph.id,
                })
            }
            Operation::SetEquation { place, equation } => {
                self.replace_equation(*place, equation.clone())
            }
            Operation::PutStyle { index, id, style } => {
                self.put_style(*index, id, style.as_deref())
            }
            Operation::PutList(id, list) => self.put_list(id, list.as_deref().cloned()),
            Operation::InsertNote(content) => self.put_note(content),
            Operation::RemoveNote(at) => self.take_note(*at),
            Operation::SetComments(comments) => Ok(self.swap_comments(comments)),
            Operation::SetSources(sources) => {
                let before = std::mem::replace(&mut self.sources, (**sources).clone());
                Ok(Operation::SetSources(Box::new(before)))
            }
            Operation::SetMacros(macros) => {
                let before = std::mem::replace(&mut self.macros, macros.clone());
                Ok(Operation::SetMacros(before))
            }
            Operation::SetProperties(properties) => {
                let before = std::mem::replace(&mut self.properties, (**properties).clone());
                Ok(Operation::SetProperties(Box::new(before)))
            }
            Operation::NoteText(kind, id, text) => self.swap_note_text(*kind, id, text),
            Operation::Remove { paragraph } => {
                let index = self.index_of(*paragraph)?;
                self.check_removable(index)?;
                let removed = self.paragraphs.remove(index);
                Ok(Operation::Insert {
                    index,
                    paragraph: Box::new(removed),
                })
            }
        }
    }

    fn replace(
        &mut self,
        id: ParagraphId,
        range: Range<usize>,
        with: &Fragment,
        // Объекты, которые уже стоят в другом абзаце.
        moved: &[crate::InlineObject],
    ) -> Result<Operation, EditError> {
        let index = self.index_of(id)?;
        let runs: usize = with.runs().iter().map(|run| run.len).sum();
        let placeholders = with.text().matches(crate::OBJECT).count();
        if runs != with.len() || placeholders != with.objects().len() {
            return Err(EditError::InvalidFragment);
        }
        let removed = self.paragraphs[index].content.slice(range.clone())?;
        // Объект можно передвинуть внутри фрагмента, но не потерять. Судьбу
        // исправлений решает рецензент, поэтому их объекты исчезают вместе с
        // ними. Сноску с её текстом убирает отдельная операция.
        let is_kept = |object: &crate::InlineObject, format: &crate::TextFormat| {
            let is_settled = format.revision.is_some() && crate::NoteKind::of(object).is_none();
            object.is_removable()
                || is_settled
                || with.objects().contains(object)
                || moved.contains(object)
        };
        let lost = removed
            .styled_objects()
            .find(|(object, format)| !is_kept(object, format));
        if let Some((lost, _)) = lost {
            return Err(EditError::ProtectedObject {
                what: lost.label.clone(),
            });
        }
        let previous = self.paragraphs[index]
            .content
            .splice(range.clone(), with.clone())?;
        Ok(Operation::Replace {
            paragraph: id,
            range: range.start..range.start + with.len(),
            with: previous,
        })
    }

    fn check_removable(&self, index: usize) -> Result<(), EditError> {
        let paragraph = &self.paragraphs[index];
        check_content(paragraph)?;
        let same_place = self
            .paragraphs
            .iter()
            .filter(|other| other.place == paragraph.place)
            .count();
        match paragraph.place {
            Place::Cell { .. } if same_place == 1 => Err(EditError::Structure(Phrase::new(
                "в ячейке должен остаться хотя бы один абзац",
                "a table cell must keep at least one paragraph",
            ))),
            _ if self.paragraphs.len() == 1 => Err(EditError::Structure(Phrase::new(
                "в документе должен остаться хотя бы один абзац",
                "the document must keep at least one paragraph",
            ))),
            _ => Ok(()),
        }
    }
}

/// Можно ли удалить абзац вместе с содержимым.
pub(crate) fn check_content(paragraph: &Paragraph) -> Result<(), EditError> {
    if let Some(object) = paragraph
        .content
        .objects()
        .iter()
        .find(|object| !object.is_removable())
    {
        return Err(EditError::ProtectedObject {
            what: object.label.clone(),
        });
    }
    if paragraph.content.runs().iter().any(|run| {
        run.format
            .revision
            .as_ref()
            .is_some_and(|r| r.kind == RevisionKind::Deleted)
    }) {
        return Err(EditError::ProtectedObject {
            what: revision_label(paragraph),
        });
    }
    if paragraph.section.is_some() {
        return Err(EditError::Structure(Phrase::new(
            "абзац завершает раздел, сначала снимите разрыв раздела на панели свойств",
            "this paragraph ends a section; remove the section break in the inspector first",
        )));
    }
    Ok(())
}

/// Имя автора исправления, чтобы пользователь понял, что именно защищено.
fn revision_label(paragraph: &Paragraph) -> String {
    paragraph
        .content
        .runs()
        .iter()
        .find_map(|run| run.format.revision.as_ref())
        .map(|revision| revision.author.clone())
        .unwrap_or_default()
}
