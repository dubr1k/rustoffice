//! Настройки абзаца и печатной страницы. Длины в двадцатых долях пункта.
use crate::{
    Axis, Band, Column, Document, EditError, LineSpacing, Operation, PageSetup, Section,
    SectionStart, Selection, TabStop, WriterTransaction,
};
use ro_i18n::Phrase;

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutEdit {
    /// Пустая таблица: строки и столбцы.
    InsertTable(u32, u32),
    RemoveTable,
    /// Повторяет на каждой странице строки по выделенную или снимает повтор.
    HeadingRows(bool),
    TableBorders(bool),
    AlignCells(crate::Alignment, crate::CellAlign, bool),
    TableBorder(crate::BorderSide, bool),
    BorderStyle(crate::BorderSide, Option<[u8; 3]>, Option<u8>),
    /// Вставляет столько строк или столбцов, сколько выделено. `true` — после.
    InsertLine(Axis, bool),
    RemoveLine(Axis),
    /// Объединяет ячейки между концами выделения.
    MergeCells,
    SplitCell,
    ColumnWidth(i32),
    ImageWidth(i32),
    ImageHeight(i32),
    WrapImage(crate::ImageWrap),
    /// Обрезка слева, сверху, справа и снизу в стотысячных долях изображения.
    CropImage([i32; 4]),
    CorrectImage(ro_shapes::Correction),
    /// Угол по часовой стрелке в градусах, кратный 90.
    TurnImage(i32),
    Before(i32),
    After(i32),
    AutoBefore,
    AutoAfter,
    InheritBefore,
    InheritAfter,
    Left(i32),
    Right(i32),
    First(i32),
    Line(LineSpacing),
    Tab(i32),
    Tabs(Vec<crate::TabStop>),
    /// Ноль слева добавляет позицию, справа — снимает. Вид сохраняется.
    MoveTab(i32, i32),
    /// Меняет вид и заполнитель или добавляет позицию.
    SetTab(crate::TabStop),
    /// Разрыв раздела после абзаца. `None` снимает его.
    Section(Option<SectionStart>),
    Paper(PageSetup),
    /// Равные колонки.
    Columns(u8),
    ColumnGap(u32),
    /// Колонки разной ширины.
    OwnColumns(Vec<Column>),
    FirstPage(bool),
    Start(Option<u16>),
    /// Простой текст колонтитула с номерами `{PAGE}` и `{PAGES}`.
    Band(usize, String),
    /// Свой колонтитул раздела. `false` возвращает общий с предыдущим.
    OwnBand(usize, bool),
    /// У чётных страниц свои колонтитулы.
    EvenPages(bool),
}

/// Набор позиций после правки.
fn retab(stops: impl Iterator<Item = TabStop>, change: &LayoutEdit) -> Vec<TabStop> {
    let mut stops: Vec<TabStop> = stops.collect();
    let placed = match change {
        LayoutEdit::Tab(at) => return vec![TabStop::left(*at)],
        LayoutEdit::Tabs(stops) => return stops.clone(),
        LayoutEdit::MoveTab(old, new) => {
            let known = stops.iter().position(|stop| stop.at == *old);
            let known = known.map(|index| stops.remove(index));
            let stop = TabStop {
                at: *new,
                ..known.unwrap_or_default()
            };
            (*new != 0 && stops.iter().all(|other| other.at != *new)).then_some(stop)
        }
        LayoutEdit::SetTab(stop) => {
            stops.retain(|other| other.at != stop.at);
            Some(*stop)
        }
        _ => None,
    };
    stops.extend(placed);
    stops.sort_unstable_by_key(|stop| stop.at);
    stops
}

pub(crate) fn invalid() -> EditError {
    EditError::Structure(Phrase::new(
        "Проверьте размер страницы, поля и интервалы",
        "Check paper size, margins and spacing",
    ))
}

impl crate::ParagraphFormat {
    /// Меняет интервал или отступ. `false` — правка другого вида.
    pub(crate) fn space(&mut self, change: &LayoutEdit) -> Result<bool, EditError> {
        use LayoutEdit::{After, Before, First, Left, Line, Right};
        let (value, least, slot) = match *change {
            LayoutEdit::AutoBefore | LayoutEdit::InheritBefore => {
                self.auto_before = matches!(change, LayoutEdit::AutoBefore).then_some(true);
                self.space_before = None;
                return Ok(true);
            }
            LayoutEdit::AutoAfter | LayoutEdit::InheritAfter => {
                self.auto_after = matches!(change, LayoutEdit::AutoAfter).then_some(true);
                self.space_after = None;
                return Ok(true);
            }
            Before(n) => (n, 0, &mut self.space_before),
            After(n) => (n, 0, &mut self.space_after),
            Left(n) => (n, -31680, &mut self.indent_start),
            Right(n) => (n, -31680, &mut self.indent_end),
            First(n) => (n, -31680, &mut self.indent_first),
            Line(line) => {
                let (LineSpacing::Exact(n) | LineSpacing::AtLeast(n) | LineSpacing::Multiple(n)) =
                    line;
                if !(1..=31680).contains(&n) {
                    return Err(invalid());
                }
                self.line = Some(line);
                return Ok(true);
            }
            _ => return Ok(false),
        };
        if !(least..=31680).contains(&value) {
            return Err(invalid());
        }
        *slot = Some(value);
        match change {
            Before(_) => self.auto_before = Some(false),
            After(_) => self.auto_after = Some(false),
            _ => {}
        }
        Ok(true)
    }
}

impl Document {
    fn line_spot(&self, s: &Selection, axis: Axis) -> Result<(usize, u32, u32), EditError> {
        self.selected_lines(s, axis).ok_or_else(|| {
            EditError::Structure(Phrase::new(
                "Поставьте курсор в таблицу. Вложенные таблицы и исправления структуры защищают её от правки",
                "Place the caret in a table. Nested tables and tracked structure changes protect it",
            ))
        })
    }

    pub fn layout_edit(
        &self,
        selection: &Selection,
        change: &LayoutEdit,
    ) -> Result<WriterTransaction, EditError> {
        use LayoutEdit::*;
        let mut operations = Vec::new();
        match change {
            InsertTable(rows, columns) => {
                return self.insert_table(selection, *rows, *columns, &[]);
            }
            RemoveTable => {
                let table = self.removable_table(selection).ok_or_else(|| {
                    EditError::Structure(Phrase::new(
                        "Поставьте курсор в таблицу. Таблицу со скрытыми или вложенными частями удалить нельзя",
                        "Place the caret in a table. A table with hidden or nested parts cannot be deleted",
                    ))
                })?;
                return self.remove_table(table);
            }
            HeadingRows(repeats) => {
                let (table, count) = self.heading_spot(selection).ok_or_else(|| {
                    EditError::Structure(Phrase::new(
                        "Поставьте курсор в последнюю строку заголовка таблицы",
                        "Place the caret in the last header row of a table",
                    ))
                })?;
                return self.set_heading_rows(table, if *repeats { count } else { 0 });
            }
            InsertLine(axis, after) => {
                let (table, first, count) = self.line_spot(selection, *axis)?;
                let at = if *after { first + count } else { first };
                return self.insert_table_lines(table, *axis, at, count);
            }
            BorderStyle(side, color, width) => {
                let (table, ..) = self.line_spot(selection, Axis::Rows)?;
                return self.style_border(table, *side, *color, *width);
            }
            TableBorder(side, visible) => {
                let (table, ..) = self.line_spot(selection, Axis::Rows)?;
                return self.set_border(table, Some(*side), *visible);
            }
            AlignCells(h, v, whole) => return self.align_cells(selection, *h, *v, *whole),
            TableBorders(visible) => {
                let (table, ..) = self.line_spot(selection, Axis::Rows)?;
                return self.set_table_borders(table, *visible);
            }
            RemoveLine(axis) => {
                let (table, first, count) = self.line_spot(selection, *axis)?;
                return self.remove_table_lines(table, *axis, first, count);
            }
            MergeCells | SplitCell => {
                let cells = self.selected_cells(selection).ok_or_else(|| {
                    EditError::Structure(Phrase::new(
                        "Выделите ячейки одной таблицы",
                        "Select cells of one table",
                    ))
                })?;
                return match (change, cells) {
                    (SplitCell, (table, cell, _)) => self.split_cell(table, cell),
                    (_, (table, from, to)) => self.merge_cells(table, from, to),
                };
            }
            ColumnWidth(n) => operations.push(self.resize_column(selection, *n)?),
            CorrectImage(correction) => {
                operations = self.correct_picture(selection, *correction)?
            }
            CropImage(crop) => operations = self.crop_picture(selection, *crop)?,
            TurnImage(degrees) => operations = self.turn_picture(selection, *degrees)?,
            WrapImage(mode) => operations.push(self.wrap_picture(selection, *mode)?),
            ImageWidth(n) | ImageHeight(n) => operations.push(self.resize_image(
                selection,
                *n,
                matches!(change, ImageWidth(_)),
            )?),
            Paper(_) | Columns(_) | ColumnGap(_) | OwnColumns(_) | FirstPage(_) | Start(_)
            | Band(..) | OwnBand(..) => return self.section_edit(selection, change),
            EvenPages(value) => operations.push(Operation::EvenPages(*value)),
            Section(start) => {
                self.check_body()?;
                let paragraph = self.paragraph(selection.head.paragraph)?;
                return Ok(WriterTransaction::new(
                    Phrase::new("Разрыв раздела", "Section break"),
                    self.break_section(paragraph, *start)?,
                ));
            }
            _ => {
                for p in self.touched(selection)? {
                    let mut f = p.format.clone();
                    match *change {
                        _ if f.space(change)? => {}
                        Tab(_) | Tabs(_) | MoveTab(_, _) | SetTab(_)
                            if self.paragraph_format(p).custom_tabs =>
                        {
                            return Err(EditError::Structure(Phrase::new(
                                "Табуляция неизвестного вида защищена от замены",
                                "Tab stops of an unknown kind are protected",
                            )));
                        }
                        // Ноль убирает прямые позиции, у стиля они остаются.
                        Tab(0) => f.tabs.clear(),
                        Tab(_) | Tabs(_) | MoveTab(_, _) | SetTab(_) => {
                            let style = self.style_of(p).map(|style| &style.paragraph.tabs);
                            let wanted = retab(self.paragraph_format(p).stops(), change);
                            f.tabs = crate::tabs::own(&wanted, style.map_or(&[], Vec::as_slice))?;
                        }
                        _ => return Err(invalid()),
                    }
                    operations.push(Operation::ParagraphLayout(p.id, Box::new(f)));
                }
            }
        }
        Ok(WriterTransaction::new(
            Phrase::new("Разметка", "Layout"),
            operations,
        ))
    }

    /// Меняет разметку разделов, которых касается выделение.
    fn section_edit(
        &self,
        selection: &Selection,
        change: &LayoutEdit,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let mut ends = Vec::new();
        for paragraph in self.touched(selection)? {
            let end = match (paragraph.section.is_some(), ends.last()) {
                (true, _) => Some(paragraph.id),
                // Соседний абзац лежит в том же разделе.
                (false, Some(Some(last))) if self.precedes(paragraph.id, *last) => Some(*last),
                (false, Some(None)) => None,
                _ => self.section_end(paragraph.id),
            };
            if ends.last() != Some(&end) {
                ends.push(end);
            }
        }
        let mut operations = Vec::new();
        for end in ends {
            let (end, section) = match change {
                LayoutEdit::Band(index, text) => match self.set_band(end, *index, text)? {
                    Some(edit) => edit,
                    None => continue,
                },
                LayoutEdit::OwnBand(index, is_own) => match self.own_band(end, *index, *is_own)? {
                    Some(section) => (end, section),
                    None => continue,
                },
                _ => {
                    let mut section = self.section(end).clone();
                    set(&mut section, change);
                    (end, section)
                }
            };
            section.check(self.section(end))?;
            let edit = Operation::Section(end, Some(Box::new(section)));
            // Несколько разделов могут брать колонтитул у одного.
            if !operations.contains(&edit) {
                operations.push(edit);
            }
        }
        Ok(WriterTransaction::new(
            Phrase::new("Разметка", "Layout"),
            operations,
        ))
    }

    fn precedes(&self, one: crate::ParagraphId, other: crate::ParagraphId) -> bool {
        match (self.index_of(one), self.index_of(other)) {
            (Ok(one), Ok(other)) => one <= other,
            _ => false,
        }
    }

    /// Меняет колонтитул там, откуда его берёт раздел.
    fn set_band(
        &self,
        end: Option<crate::ParagraphId>,
        index: usize,
        text: &str,
    ) -> Result<Option<(Option<crate::ParagraphId>, Section)>, EditError> {
        if index >= Band::COUNT {
            return Err(invalid());
        }
        let known = self.band(end, index).map(|(_, band)| band);
        if known.is_none() && text.is_empty() {
            return Ok(None);
        }
        let owner = self.band_place(end, index).end;
        let mut section = self.section(owner).clone();
        section.bands[index] = Some(self.plain_band(known, index, text)?);
        Ok(Some((owner, section)))
    }
}

fn set(section: &mut Section, change: &LayoutEdit) {
    match change {
        LayoutEdit::Paper(page) => {
            let old = section.room();
            section.page = *page;
            section.columns.fit(old, section.room());
        }
        LayoutEdit::Columns(count) => {
            section.columns.count = *count;
            section.columns.own.clear();
        }
        LayoutEdit::ColumnGap(gap) => section.columns.gap = *gap,
        LayoutEdit::OwnColumns(own) => {
            section.columns.count = u8::try_from(own.len().max(1)).unwrap_or(u8::MAX);
            section.columns.own.clone_from(own);
        }
        LayoutEdit::FirstPage(value) => section.has_first = *value,
        LayoutEdit::Start(value) => section.number = *value,
        _ => {}
    }
}
