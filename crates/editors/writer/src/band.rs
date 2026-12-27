//! Колонтитулы. У каждого свои абзацы и таблицы. На время правки они встают
//! на место текста документа, поэтому работают все обычные команды.

use std::borrow::Cow;
use std::sync::Arc;

use ro_i18n::Phrase;

use crate::{
    Alignment, Document, EditError, Fragment, InlineObject, ObjectKind, Operation, PageSetup,
    Paragraph, ParagraphId, Position, Section, Selection, StyleKind, Table, TextFormat,
    WriterSession, WriterTransaction,
};

/// Абзацы и таблицы одной части документа.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Story {
    pub paragraphs: Vec<Paragraph>,
    pub tables: Vec<Table>,
    next_id: u32,
}

/// Запас номеров на содержимое не влияет.
impl PartialEq for Story {
    fn eq(&self, other: &Self) -> bool {
        self.paragraphs == other.paragraphs && self.tables == other.tables
    }
}

impl Story {
    pub fn new(mut paragraphs: Vec<Paragraph>, tables: Vec<Table>) -> Self {
        if paragraphs.is_empty() {
            paragraphs.push(Paragraph::new(ParagraphId(0), ""));
        }
        let next_id = paragraphs.iter().map(|p| p.id.0 + 1).max().unwrap_or(0);
        Self {
            paragraphs,
            tables,
            next_id,
        }
    }

    fn is_blank(&self) -> bool {
        self.tables.is_empty() && matches!(&*self.paragraphs, [only] if only.content.is_empty())
    }

    /// Содержимое, которое можно заменить простым текстом без потерь.
    fn is_plain(&self) -> bool {
        self.tables.is_empty()
            && self.paragraphs.iter().all(|paragraph| {
                let content = &paragraph.content;
                let mut formats = content.runs().iter().map(|run| &run.format);
                let first = formats.next();
                content
                    .objects()
                    .iter()
                    .all(|object| object.number.is_some())
                    && formats.all(|format| Some(format) == first)
                    && first.is_none_or(|format| format.link.is_none() && format.revision.is_none())
                    && paragraph.list.is_none()
                    && paragraph.mark.is_none()
            })
    }
}

/// Верхний или нижний колонтитул раздела.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Band {
    pub story: Arc<Story>,
    /// Часть файла не прочиталась. Она остаётся как есть.
    pub is_protected: bool,
    /// Часть исходного файла.
    pub origin: Option<Arc<str>>,
}

impl Band {
    /// Сколько колонтитулов может быть у раздела.
    pub const COUNT: usize = 6;

    pub fn title(index: usize) -> Phrase {
        match index {
            0 => Phrase::new("Верхний колонтитул", "Header"),
            1 => Phrase::new("Нижний колонтитул", "Footer"),
            2 => Phrase::new("Верхний колонтитул первой страницы", "First page header"),
            3 => Phrase::new("Нижний колонтитул первой страницы", "First page footer"),
            4 => Phrase::new("Верхний колонтитул чётных страниц", "Even page header"),
            _ => Phrase::new("Нижний колонтитул чётных страниц", "Even page footer"),
        }
    }

    /// Текст с номерами страниц в виде `{PAGE}` и `{PAGES}`. Абзацы
    /// разделены переводом строки.
    pub fn text(&self) -> String {
        let mut output = String::new();
        for (index, paragraph) in self.story.paragraphs.iter().enumerate() {
            if index > 0 {
                output.push('\n');
            }
            let mut objects = paragraph.content.objects().iter();
            for (index, part) in paragraph.text().split(crate::OBJECT).enumerate() {
                if index > 0 {
                    let object = objects.next();
                    output.push_str(match object.and_then(|object| object.number) {
                        Some(number) => number.mark(),
                        None => "",
                    });
                }
                output.push_str(part);
            }
        }
        output
    }

    /// Можно ли заменить содержимое простым текстом.
    pub fn is_plain(&self) -> bool {
        !self.is_protected && self.story.is_plain()
    }
}

/// Номер, который зависит от страницы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PageNumber {
    Page,
    /// Число страниц документа.
    Pages,
}

impl PageNumber {
    pub const ALL: [Self; 2] = [Self::Page, Self::Pages];

    pub fn mark(self) -> &'static str {
        match self {
            Self::Page => "{PAGE}",
            Self::Pages => "{PAGES}",
        }
    }
}

/// Последний абзац раздела и номер колонтитула в нём.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct BandPlace {
    pub end: Option<ParagraphId>,
    pub index: usize,
}

/// Текст документа, отложенный на время правки колонтитула.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Aside {
    pub(crate) place: BandPlace,
    body: Story,
    comments: Vec<crate::Comment>,
    last_section: Section,
    pub(crate) selection: Selection,
}

fn locked() -> EditError {
    EditError::Structure(Phrase::new(
        "Колонтитул не удалось прочитать, он сохранится без изменений",
        "This header or footer could not be read and stays as it is",
    ))
}

impl Document {
    /// Колонтитул, который сейчас правят.
    pub fn open_band(&self) -> Option<BandPlace> {
        self.aside.as_ref().map(|aside| aside.place)
    }

    /// Весь документ с колонтитулами на своих местах.
    pub fn whole(&self) -> Cow<'_, Self> {
        if self.aside.is_none() {
            return Cow::Borrowed(self);
        }
        let mut whole = self.clone();
        whole.leave_band();
        Cow::Owned(whole)
    }

    /// Колонтитул отдельным документом с общими стилями и списками.
    pub fn band_document(&self, band: &Band, page: PageSetup) -> Self {
        let story = (*band.story).clone();
        let mut document = Self {
            paragraphs: story.paragraphs,
            tables: story.tables,
            next_id: story.next_id,
            lane: self.lane,
            styles: self.styles.clone(),
            default_style: self.default_style.clone(),
            style_base: self.style_base.clone(),
            numbering: self.numbering.clone(),
            tab_step: self.tab_step,
            has_old_tables: self.has_old_tables,
            adds_paragraph_spacing: self.adds_paragraph_spacing,
            theme: std::sync::Arc::clone(&self.theme),
            last_section: Section {
                page,
                ..Section::default()
            },
            ..Self::default()
        };
        document.renumber();
        document
    }

    /// Ставит на место полей номер страницы и число страниц.
    pub fn number_pages(&mut self, page: u32, pages: usize) {
        for paragraph in &mut self.paragraphs {
            for index in 0..paragraph.content.objects().len() {
                if let Some(object) = paragraph.content.object_mut(index)
                    && let Some(number) = object.number
                {
                    object.label = match number {
                        PageNumber::Page => page.to_string(),
                        PageNumber::Pages => pages.to_string(),
                    };
                }
            }
        }
    }

    /// Колонтитул страницы: сначала первой, затем чётной, затем обычный.
    pub fn band_of_page(&self, is_first: bool, number: u32, is_footer: bool) -> usize {
        let pair = match (is_first, self.has_even && number.is_multiple_of(2)) {
            (true, _) => 2,
            (false, true) => 4,
            (false, false) => 0,
        };
        pair + usize::from(is_footer)
    }

    /// Абзацы, которых сейчас нет в [`Self::paragraphs`].
    pub fn hidden_paragraphs(&self) -> impl Iterator<Item = &Paragraph> {
        let aside = self.aside.iter();
        let body = aside.clone().flat_map(|aside| &aside.body.paragraphs);
        let last = aside.map(|aside| &aside.last_section);
        let sections = body
            .clone()
            .filter_map(|p| p.section.as_deref())
            .chain(last);
        let bands = self.sections().map(|(_, section)| section).chain(sections);
        let bands = bands.flat_map(|section| section.bands.iter().flatten());
        body.chain(bands.flat_map(|band| &band.story.paragraphs))
    }

    fn section_mut(&mut self, end: Option<ParagraphId>) -> Option<&mut Section> {
        match end {
            None => Some(&mut self.last_section),
            Some(id) => {
                let index = self.index_of(id).ok()?;
                self.paragraphs[index].section.as_deref_mut()
            }
        }
    }

    /// Ставит колонтитул на место текста.
    pub(crate) fn enter_band(&mut self, place: BandPlace) -> Result<(), EditError> {
        if self.open_band() == Some(place) {
            return Ok(());
        }
        self.leave_band();
        let paragraph = place.end.map(|id| self.paragraph(id)).transpose()?;
        if place.index >= Band::COUNT || paragraph.is_some_and(|p| p.section.is_none()) {
            return Err(EditError::InvalidFragment);
        }
        let section = self.section(place.end);
        let band = section.bands[place.index].as_ref();
        if band.is_some_and(|band| band.is_protected) {
            return Err(locked());
        }
        let story = match band {
            Some(band) => (*band.story).clone(),
            None => self.blank_band(place.index),
        };
        let page = section.page;
        // Колонтитул стоит на листе того же размера там, где его печатают.
        // Нижний начинается у края текста и растёт вниз.
        let sheet = PageSetup {
            margin_top: match place.index % 2 {
                0 => page.header,
                _ => page.height.saturating_sub(page.margin_bottom),
            },
            margin_bottom: 0,
            ..page
        };
        let last_section = Section {
            page: sheet,
            ..Section::default()
        };
        self.aside = Some(Box::new(Aside {
            place,
            comments: std::mem::take(&mut self.comments),
            last_section: std::mem::replace(&mut self.last_section, last_section),
            selection: Selection::default(),
            body: Story {
                paragraphs: std::mem::replace(&mut self.paragraphs, story.paragraphs),
                tables: std::mem::replace(&mut self.tables, story.tables),
                next_id: std::mem::replace(&mut self.next_id, story.next_id),
            },
        }));
        self.recount();
        self.renumber();
        Ok(())
    }

    /// Возвращает текст документа и прежнее выделение.
    pub(crate) fn leave_band(&mut self) -> Option<Selection> {
        let aside = *self.aside.take()?;
        let story = Story {
            paragraphs: std::mem::replace(&mut self.paragraphs, aside.body.paragraphs),
            tables: std::mem::replace(&mut self.tables, aside.body.tables),
            next_id: std::mem::replace(&mut self.next_id, aside.body.next_id),
        };
        self.recount();
        self.comments = aside.comments;
        self.last_section = aside.last_section;
        let BandPlace { end, index } = aside.place;
        // Пустой новый колонтитул ничего не значит, пока не закрывает собой
        // колонтитул предыдущего раздела.
        if let Some(section) = self.section_mut(end)
            && (section.bands[index].is_some() || !story.is_blank())
        {
            let band = section.bands[index].get_or_insert_default();
            if *band.story != story {
                band.story = Arc::new(story);
            }
            let is_new = band.origin.is_none() && band.story.is_blank();
            if is_new && !self.is_inherited(end, index) {
                self.section_mut(end)?.bands[index] = None;
            }
        }
        self.renumber();
        Some(aside.selection)
    }

    /// Есть ли такой колонтитул у предыдущих разделов.
    fn is_inherited(&self, end: Option<ParagraphId>, index: usize) -> bool {
        let before = self.sections().take_while(|(known, _)| *known != end);
        before.into_iter().any(|(_, s)| s.bands[index].is_some())
    }

    fn blank_band(&self, index: usize) -> Story {
        let name = if index.is_multiple_of(2) {
            "header"
        } else {
            "footer"
        };
        let mut styles = self.styles.iter();
        let style = styles.find(|style| {
            style.kind == StyleKind::Paragraph && style.name.eq_ignore_ascii_case(name)
        });
        let mut paragraph = Paragraph::new(ParagraphId(0), "");
        paragraph.style = style.map(|style| style.id.clone());
        paragraph.format.alignment = Some(Alignment::Center);
        Story::new(vec![paragraph], Vec::new())
    }

    /// Где лежит колонтитул раздела: у него самого или у предыдущего. Нового
    /// нет ни у кого, поэтому он встаёт в первый раздел и действует везде.
    pub fn band_place(&self, end: Option<ParagraphId>, index: usize) -> BandPlace {
        let owner = match self.band(end, index) {
            Some((owner, _)) => owner,
            None => self.sections().next().and_then(|(first, _)| first),
        };
        BandPlace { end: owner, index }
    }

    /// Свой колонтитул раздела вместо общего с предыдущим и обратно.
    pub(crate) fn own_band(
        &self,
        end: Option<ParagraphId>,
        index: usize,
        is_own: bool,
    ) -> Result<Option<Section>, EditError> {
        let is_first = self
            .sections()
            .next()
            .is_some_and(|(first, _)| first == end);
        if index >= Band::COUNT || is_first {
            return Err(EditError::InvalidFragment);
        }
        let mut section = self.section(end).clone();
        if section.bands[index].is_some() == is_own {
            return Ok(None);
        }
        if self
            .band(end, index)
            .is_some_and(|(_, band)| band.is_protected)
        {
            return Err(locked());
        }
        section.bands[index] = is_own.then(|| match self.band(end, index) {
            Some((_, band)) => band.clone(),
            None => Band {
                story: Arc::new(self.blank_band(index)),
                ..Band::default()
            },
        });
        Ok(Some(section))
    }

    /// Простой текст колонтитула. Абзацы сохраняют оформление.
    pub(crate) fn plain_band(
        &self,
        known: Option<&Band>,
        index: usize,
        text: &str,
    ) -> Result<Band, EditError> {
        if known.is_some_and(|band| band.is_protected) {
            return Err(locked());
        }
        if known.is_some_and(|band| !band.is_plain()) {
            return Err(EditError::Structure(Phrase::new(
                "В колонтитуле есть оформление, рисунки или таблицы. Откройте его для правки",
                "The header or footer has formatting, pictures or tables. Open it for editing",
            )));
        }
        let is_wrong = |symbol: char| symbol.is_control() && symbol != '\n';
        if text.len() > 4096 || text.chars().any(is_wrong) {
            return Err(EditError::Structure(Phrase::new(
                "Текст колонтитула — до 4096 байт без управляющих символов",
                "Header or footer text is up to 4096 bytes without control characters",
            )));
        }
        let mut story = match known {
            Some(band) => (*band.story).clone(),
            None => self.blank_band(index),
        };
        let lines: Vec<&str> = text.split('\n').collect();
        while story.paragraphs.len() < lines.len()
            && let Some(last) = story.paragraphs.last()
        {
            let next = Paragraph {
                id: ParagraphId(story.next_id),
                template: last.origin.or(last.template),
                origin: None,
                mark: None,
                ..last.clone()
            };
            story.next_id += 1;
            story.paragraphs.push(next);
        }
        story.paragraphs.truncate(lines.len());
        for (paragraph, line) in story.paragraphs.iter_mut().zip(lines) {
            let content = &paragraph.content;
            let format = content.runs().first().map(|run| run.format.clone());
            let content = numbered(line, &format.unwrap_or_default());
            let is_same = content.text() == paragraph.text()
                && content.objects().iter().map(|o| o.number).eq(paragraph
                    .content
                    .objects()
                    .iter()
                    .map(|object| object.number));
            // Прежние поля остаются связаны с файлом.
            if !is_same {
                paragraph.content = content;
            }
        }
        Ok(Band {
            story: Arc::new(story),
            is_protected: false,
            origin: known.and_then(|band| band.origin.clone()),
        })
    }

    /// Ставит номер страницы вместо выделения. Только в колонтитуле.
    pub fn insert_number(
        &self,
        selection: &Selection,
        number: PageNumber,
    ) -> Result<WriterTransaction, EditError> {
        if self.aside.is_none() {
            return Err(EditError::Structure(Phrase::new(
                "Номер страницы ставится в колонтитуле. Сначала откройте его",
                "Page numbers go into a header or footer. Open one first",
            )));
        }
        let (start, end) = self.ordered(selection);
        if start.paragraph != end.paragraph {
            return Err(EditError::InvalidFragment);
        }
        if self.tracks_changes && start != end {
            return self.beside_deleted((start, end), |document, at| {
                document.insert_number(&Selection::caret(at), number)
            });
        }
        let content = &self.paragraph(start.paragraph)?.content;
        let mut fragment = Fragment::default();
        fragment.push_object(
            InlineObject::page_number(number),
            crate::commands::typing_format(self, content, start.offset),
        );
        let next = Position::new(start.paragraph, start.offset + fragment.len());
        let operation = Operation::Replace {
            paragraph: start.paragraph,
            range: start.offset..end.offset,
            with: fragment,
        };
        let label = Phrase::new("Номер страницы", "Page number");
        Ok(WriterTransaction::single(label, operation).select(Selection::caret(next)))
    }

    /// Отказ для действий, которые относятся к самому документу.
    pub(crate) fn check_body(&self) -> Result<(), EditError> {
        match self.aside {
            None => Ok(()),
            Some(_) => Err(EditError::Structure(Phrase::new(
                "В колонтитуле это недоступно. Сначала закройте его",
                "This does not work in a header or footer. Close it first",
            ))),
        }
    }
}

impl InlineObject {
    pub fn page_number(number: PageNumber) -> Self {
        Self {
            number: Some(number),
            ..Self::new(ObjectKind::Field, "1")
        }
    }
}

/// Строка с номерами страниц на месте `{PAGE}` и `{PAGES}`.
fn numbered(line: &str, format: &TextFormat) -> Fragment {
    let mut output = Fragment::default();
    let mut rest = line;
    loop {
        let places = PageNumber::ALL.into_iter();
        let places = places.filter_map(|number| Some((rest.find(number.mark())?, number)));
        let Some((at, number)) = places.min_by_key(|(at, _)| *at) else {
            output.push_text(rest, format.clone());
            return output;
        };
        output.push_text(&rest[..at], format.clone());
        output.push_object(InlineObject::page_number(number), format.clone());
        rest = &rest[at + number.mark().len()..];
    }
}

/// Открывает колонтитул для правки. Содержимое документа не меняется.
pub fn open_band(session: &mut WriterSession, place: BandPlace) -> Result<(), EditError> {
    let selection = match session.model().aside.as_deref() {
        Some(aside) => aside.selection,
        None => *session.selection(),
    };
    let result = session.show(|document| {
        document.enter_band(place)?;
        if let Some(aside) = &mut document.aside {
            aside.selection = selection;
        }
        Ok(())
    });
    let model = session.model();
    let start = match model.open_band() {
        Some(_) => Selection::caret(Position::new(model.paragraphs[0].id, 0)),
        None => selection,
    };
    session.select(start);
    result
}

/// Закрывает колонтитул и возвращает курсор в текст.
pub fn close_band(session: &mut WriterSession) {
    if let Some(selection) = session.show(Document::leave_band) {
        session.select(selection);
    }
}

impl Section {
    /// Высота зоны текста с учётом колонтитулов, которые выше поля.
    /// `heights` — высота верхнего и нижнего в двадцатых долях пункта.
    pub fn page_around(&self, heights: [u32; 2]) -> PageSetup {
        let page = self.page;
        let [top, bottom] = heights;
        let grown = |margin: u32, distance: u32, height: u32| match height {
            0 => margin,
            _ => margin.max(distance.saturating_add(height)),
        };
        // Тексту остаётся хотя бы несколько строк.
        let limit = (page.height / 2).saturating_sub(400);
        PageSetup {
            margin_top: grown(page.margin_top, page.header, top).min(limit.max(page.margin_top)),
            margin_bottom: grown(page.margin_bottom, page.footer, bottom)
                .min(limit.max(page.margin_bottom)),
            ..page
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Operation {
        Operation::Replace {
            paragraph: ParagraphId(0),
            range: 0..0,
            with: Fragment::plain(text, TextFormat::default()),
        }
    }

    #[test]
    fn a_band_is_edited_in_place_and_undone_from_the_text() {
        let mut session = WriterSession::new(Document::from_lines(["Текст"]));
        let before = session.model().clone();
        let place = session.model().band_place(None, 1);
        open_band(&mut session, place).unwrap();
        // Открыть и закрыть колонтитул — не правка.
        close_band(&mut session);
        assert_eq!(session.model(), &before);
        open_band(&mut session, place).unwrap();
        let label = Phrase::new("Набор", "Typing");
        let edit = WriterTransaction::single(label, typed("Лист "));
        session.commit(edit).unwrap();
        close_band(&mut session);
        assert_eq!(session.model().paragraphs()[0].text(), "Текст");
        let text = |session: &WriterSession| {
            let whole = session.model().whole();
            whole.band(None, 1).map(|(_, band)| band.text())
        };
        assert_eq!(text(&session).as_deref(), Some("Лист "));
        let edit = WriterTransaction::single(label, typed("Мой "));
        session.commit(edit).unwrap();
        assert!(session.undo());
        assert_eq!(session.model().open_band(), None);
        // Отмена правки колонтитула снова его открывает.
        assert!(session.undo());
        assert_eq!(session.model().open_band(), Some(place));
        assert_eq!(text(&session), None);
        assert!(session.redo() && session.redo());
        assert_eq!(session.model().paragraphs()[0].text(), "Мой Текст");
        assert_eq!(text(&session).as_deref(), Some("Лист "));
    }

    #[test]
    fn plain_text_keeps_page_numbers() {
        let document = Document::from_lines([""]);
        let band = document
            .plain_band(None, 1, "Лист {PAGE} из {PAGES}\nКонец")
            .unwrap();
        assert_eq!(band.story.paragraphs.len(), 2);
        assert_eq!(band.text(), "Лист {PAGE} из {PAGES}\nКонец");
        assert!(document.plain_band(Some(&band), 1, "а\tб").is_err());
    }
}
