//! Разделы: бумага, поля, колонки, нумерация и колонтитулы части документа.
//! Раздел хранит его последний абзац, последний раздел — сам документ.

use ro_i18n::Phrase;

use crate::{Band, Document, EditError, PageSetup, Paragraph, ParagraphId, Place};

/// Откуда начинается раздел.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum SectionStart {
    #[default]
    NextPage,
    /// Сразу после предыдущего на том же листе.
    Continuous,
    EvenPage,
    OddPage,
    /// Со следующей колонки. Только из файла.
    NextColumn,
}

impl SectionStart {
    /// Виды разрыва, которые предлагает редактор.
    pub const CHOICES: [Self; 4] = [
        Self::NextPage,
        Self::Continuous,
        Self::EvenPage,
        Self::OddPage,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::NextPage => Phrase::new("С новой страницы", "Next page"),
            Self::Continuous => Phrase::new("Непрерывный", "Continuous"),
            Self::EvenPage => Phrase::new("С чётной страницы", "Even page"),
            Self::OddPage => Phrase::new("С нечётной страницы", "Odd page"),
            Self::NextColumn => Phrase::new("Со следующей колонки", "Next column"),
        }
    }
}

/// Колонка и промежуток после неё.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Column {
    pub width: u32,
    pub gap: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Columns {
    pub count: u8,
    /// Промежуток между равными колонками.
    pub gap: u32,
    /// Колонки разной ширины. Пусто — все равны.
    pub own: Vec<Column>,
}

impl Default for Columns {
    fn default() -> Self {
        Self {
            count: 1,
            gap: 720,
            own: Vec::new(),
        }
    }
}

impl Columns {
    /// Больше колонок редактор не создаёт и не показывает.
    pub const MAX: u8 = 12;
    /// Наименьшая ширина колонки.
    const MIN_WIDTH: u32 = 200;

    /// Настоящие колонки на строке такой ширины.
    pub fn places(&self, room: u32) -> Vec<Column> {
        if !self.own.is_empty() {
            let count = usize::from(Self::MAX);
            return self.own.iter().copied().take(count).collect();
        }
        let count = u32::from(self.count.clamp(1, Self::MAX));
        let free = room.saturating_sub(self.gap.saturating_mul(count - 1));
        let column = Column {
            width: free / count,
            gap: self.gap,
        };
        vec![column; count as usize]
    }

    /// Сохраняет доли колонок разной ширины на новой строке.
    pub(crate) fn fit(&mut self, old: u32, new: u32) {
        let scale = |value: &mut u32| {
            let scaled = u64::from(*value) * u64::from(new) / u64::from(old.max(1));
            *value = u32::try_from(scaled).unwrap_or(u32::MAX);
        };
        if old != new {
            for column in &mut self.own {
                scale(&mut column.width);
                scale(&mut column.gap);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Section {
    pub start: SectionStart,
    pub page: PageSetup,
    pub columns: Columns,
    /// У первой страницы свои колонтитулы.
    pub has_first: bool,
    /// Номер первой страницы. `None` — продолжить предыдущий раздел.
    pub number: Option<u16>,
    /// Верхний и нижний: обычные, для первой страницы и для чётных. `None` —
    /// такой же, как в предыдущем разделе.
    pub bands: [Option<Band>; Band::COUNT],
    /// Номер раздела в исходном файле. По нему адаптер находит свойства,
    /// которых модель не знает.
    pub origin: Option<u32>,
}

impl Section {
    /// Проверяет то, что изменилось: в файле встречаются и более тесные разделы.
    pub(crate) fn check(&self, old: &Self) -> Result<(), EditError> {
        if self.number == Some(0) {
            return Err(crate::layout::invalid());
        }
        if self.page == old.page && self.columns == old.columns {
            return Ok(());
        }
        let (page, columns) = (&self.page, &self.columns);
        let taken = match columns.own.is_empty() {
            true => {
                let count = u32::from(columns.count);
                let gaps = columns.gap.saturating_mul(count.saturating_sub(1));
                gaps.saturating_add(Columns::MIN_WIDTH * count)
            }
            false => {
                let last = columns.own.len() - 1;
                let sides = columns.own.iter().enumerate().map(|(index, column)| {
                    let gap = if index == last { 0 } else { column.gap };
                    column.width.saturating_add(gap)
                });
                sides.fold(0, u32::saturating_add)
            }
        };
        let is_narrow = |column: &Column| column.width < Columns::MIN_WIDTH;
        let across = page.margin_left.saturating_add(page.margin_right);
        let down = page.margin_top.saturating_add(page.margin_bottom);
        if !(1..=Columns::MAX).contains(&columns.count)
            || columns.own.len() > usize::from(Columns::MAX)
            || columns.own.iter().any(is_narrow)
            || page.width.max(page.height) > 31680
            || page.width < across.saturating_add(taken)
            || page.height <= down.saturating_add(200)
            || page.header.max(page.footer) >= page.height
        {
            return Err(crate::layout::invalid());
        }
        Ok(())
    }

    /// Ширина строки между полями.
    pub fn room(&self) -> u32 {
        let page = &self.page;
        page.width
            .saturating_sub(page.margin_left)
            .saturating_sub(page.margin_right)
    }
}

impl Document {
    /// Разделы по порядку. У последнего вместо абзаца `None`.
    pub fn sections(&self) -> impl Iterator<Item = (Option<ParagraphId>, &Section)> {
        let own = self.paragraphs().iter();
        own.filter_map(|p| Some((Some(p.id), p.section.as_deref()?)))
            .chain([(None, &self.last_section)])
    }

    pub fn section(&self, end: Option<ParagraphId>) -> &Section {
        end.and_then(|id| self.paragraph(id).ok()?.section.as_deref())
            .unwrap_or(&self.last_section)
    }

    /// Последний абзац раздела, в котором стоит этот. `None` — последний раздел.
    pub fn section_end(&self, id: ParagraphId) -> Option<ParagraphId> {
        let index = self.index_of(id).ok()?;
        let mut rest = self.paragraphs()[index..].iter();
        Some(rest.find(|p| p.section.is_some())?.id)
    }

    pub fn section_at(&self, id: ParagraphId) -> &Section {
        self.section(self.section_end(id))
    }

    /// Последний абзац раздела, который начинается после этого.
    pub(crate) fn section_after(&self, id: ParagraphId) -> Option<ParagraphId> {
        let next = self.index_of(id).ok()? + 1;
        self.section_end(self.paragraphs().get(next)?.id)
    }

    /// Вид разрыва после абзаца.
    pub fn break_after(&self, id: ParagraphId) -> Option<SectionStart> {
        self.paragraph(id).ok()?.section.as_ref()?;
        Some(self.section(self.section_after(id)).start)
    }

    /// Колонтитул раздела и раздел, которому он принадлежит. Без своего
    /// действует колонтитул предыдущего.
    pub fn band(
        &self,
        end: Option<ParagraphId>,
        index: usize,
    ) -> Option<(Option<ParagraphId>, &Band)> {
        let mut found = None;
        for (known, section) in self.sections() {
            if let Some(band) = section.bands.get(index).and_then(Option::as_ref) {
                found = Some((known, band));
            }
            if known == end {
                break;
            }
        }
        found
    }

    /// Ширина первой колонки текста в двадцатых долях пункта.
    pub(crate) fn text_width(&self, at: ParagraphId) -> u32 {
        let section = self.section_at(at);
        let columns = section.columns.places(section.room());
        columns.first().map_or(0, |column| column.width)
    }

    /// Операции, которые ставят, меняют и снимают разрыв после абзаца.
    pub(crate) fn break_section(
        &self,
        paragraph: &Paragraph,
        start: Option<SectionStart>,
    ) -> Result<Vec<crate::Operation>, EditError> {
        use crate::Operation;
        if paragraph.place != Place::Body {
            return Err(EditError::Structure(Phrase::new(
                "Разрыв раздела нельзя поставить в ячейке таблицы",
                "A section break cannot be placed in a table cell",
            )));
        }
        let own = paragraph.section.as_deref();
        let next = self.section_after(paragraph.id);
        let put = |end, section| Operation::Section(end, Some(Box::new(section)));
        let mut operations = Vec::new();
        match (own, start) {
            (None, None) => {}
            (Some(_), Some(start)) => {
                let following = self.section(next);
                if following.start != start {
                    let section = following.clone();
                    operations.push(put(next, Section { start, ..section }));
                }
            }
            (None, Some(start)) => {
                let end = self.section_end(paragraph.id);
                let whole = self.section(end);
                let index = self.index_of(paragraph.id)?;
                if index + 1 == self.paragraphs().len() {
                    // Новому разделу нужен хотя бы один абзац.
                    operations.push(Operation::Insert {
                        index: index + 1,
                        paragraph: Box::new(Paragraph {
                            style: paragraph.style.clone(),
                            template: paragraph.origin.or(paragraph.template),
                            ..Paragraph::new(ParagraphId(self.next_id), "")
                        }),
                    });
                }
                // Номер и колонтитулы остаются у первой части, вторая их
                // продолжает.
                operations.push(put(Some(paragraph.id), whole.clone()));
                operations.push(put(
                    end,
                    Section {
                        start,
                        has_first: false,
                        number: None,
                        bands: Default::default(),
                        ..whole.clone()
                    },
                ));
            }
            (Some(own), None) => {
                // Бумага и колонки берутся у следующего раздела, как в Word.
                let following = self.section(next);
                let mut bands = following.bands.clone();
                for (band, old) in bands.iter_mut().zip(&own.bands) {
                    if band.is_none() {
                        band.clone_from(old);
                    }
                }
                operations.push(Operation::Section(Some(paragraph.id), None));
                operations.push(put(
                    next,
                    Section {
                        start: own.start,
                        has_first: own.has_first || following.has_first,
                        number: following.number.or(own.number),
                        bands,
                        ..following.clone()
                    },
                ));
            }
        }
        Ok(operations)
    }
}
