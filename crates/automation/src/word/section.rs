//! Разделы, параметры страницы и колонтитулы.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_writer::{LayoutEdit, PageSetup, Position, Section, Selection};

use super::Word;
use super::thing::{End, Span, Thing};
use crate::given::{arranged, given as present, needed, nothing, place, whole};

impl Word {
    /// Разделы по порядку.
    fn ends(&self) -> Vec<End> {
        self.model().sections().map(|(end, _)| end).collect()
    }

    fn section(&self, end: End) -> Result<&Section, Fault> {
        let model = self.model();
        let is_known = end.is_none_or(|id| model.paragraph(id).is_ok_and(|p| p.section.is_some()));
        is_known
            .then(|| model.section(end))
            .ok_or_else(|| self.gone())
    }

    /// Курсор внутри раздела: по нему модель находит, что менять.
    fn inside(&self, end: End) -> Selection {
        let model = self.model();
        let last = model.paragraphs().last().map(|own| own.id);
        Selection::caret(Position::new(end.or(last).unwrap_or_default(), 0))
    }

    fn change_section(&mut self, end: End, change: &LayoutEdit) -> Result<(), Fault> {
        let edit = self.model().layout_edit(&self.inside(end), change);
        self.commit(edit)
    }

    pub(super) fn of_sections(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let ends = self.ends();
        match member {
            "count" => Ok(Value::count(ends.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(needed(present(&index))?, ends.len())?;
                Ok(Thing::Section(ends[index]).value())
            }
            "first" => Ok(Thing::Section(ends[0]).value()),
            "last" => Ok(Thing::Section(None).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_section(
        &mut self,
        end: End,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        self.section(end)?;
        match member {
            "headers" | "footers" => {
                let own = Thing::Bands(end, member == "footers");
                match given.is_empty() {
                    true => Ok(own.value()),
                    false => self.member(&own, "item", given),
                }
            }
            "pagesetup" => Ok(Thing::Page(end).value()),
            "index" => {
                let at = self.ends().iter().position(|own| *own == end);
                Ok(Value::count(at.map_or(0, |at| at + 1)))
            }
            "range" => {
                nothing(given)?;
                let ends = self.ends();
                let at = ends.iter().position(|own| *own == end).unwrap_or(0);
                let before = at.checked_sub(1).and_then(|at| ends[at]);
                let model = self.model();
                let index = |id| model.index_of(id).unwrap_or(0);
                let first = before.map_or(0, |id| index(id) + 1);
                let last = end.map_or(model.paragraphs().len() - 1, index);
                let own = model.paragraphs();
                let span = Span {
                    start: Position::new(own[first.min(last)].id, 0),
                    end: Position::new(own[last].id, own[last].len()),
                    mark: true,
                };
                Ok(self.shown(span))
            }
            "protectedforforms" => Ok(Value::Boolean(false)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_page(
        &mut self,
        end: End,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let section = self.section(end)?;
        let page = &section.page;
        let points = |own: u32| Ok(Value::Single(own as f32 / 20.0));
        match member {
            "pagewidth" => points(page.width),
            "pageheight" => points(page.height),
            "topmargin" => points(page.margin_top),
            "bottommargin" => points(page.margin_bottom),
            "leftmargin" => points(page.margin_left),
            "rightmargin" => points(page.margin_right),
            "headerdistance" => points(page.header),
            "footerdistance" => points(page.footer),
            "gutter" => points(0),
            "orientation" => Ok(Value::Long(i32::from(page.width > page.height))),
            "differentfirstpageheaderfooter" => {
                Ok(Value::Long(if section.has_first { -1 } else { 0 }))
            }
            "oddandevenpagesheaderfooter" => {
                Ok(Value::Long(if self.model().has_even { -1 } else { 0 }))
            }
            "textcolumns" => Ok(Thing::TextColumns(end).value()),
            "mirrormargins" | "verticalalignment" | "sectiondirection" => Ok(Value::Long(0)),
            "papersize" => {
                let sides = (page.width.min(page.height), page.width.max(page.height));
                let known = PAPERS.iter().find(|(_, short, long)| {
                    sides.0.abs_diff(*short) < 20 && sides.1.abs_diff(*long) < 20
                });
                Ok(Value::Long(known.map_or(41, |(id, ..)| *id)))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_page(&mut self, end: End, member: &str, value: &Value) -> Result<(), Fault> {
        let section = self.section(end)?;
        let mut page: PageSetup = section.page;
        let points = |own: &Self| -> Result<u32, Fault> {
            let own = own.number(value)?;
            match (0.0..=1_584.0).contains(&own) {
                true => Ok((own * 20.0).round() as u32),
                false => Err(Fault::ARGUMENT),
            }
        };
        match member {
            "pagewidth" => page.width = points(self)?,
            "pageheight" => page.height = points(self)?,
            "topmargin" => page.margin_top = points(self)?,
            "bottommargin" => page.margin_bottom = points(self)?,
            "leftmargin" => page.margin_left = points(self)?,
            "rightmargin" => page.margin_right = points(self)?,
            "headerdistance" => page.header = points(self)?,
            "footerdistance" => page.footer = points(self)?,
            "orientation" => {
                let is_wide = value.whole()? == 1;
                if is_wide != (page.width > page.height) {
                    // Поля поворачиваются вместе с листом, как в Word.
                    page = PageSetup {
                        width: page.height,
                        height: page.width,
                        margin_top: page.margin_left,
                        margin_right: page.margin_top,
                        margin_bottom: page.margin_right,
                        margin_left: page.margin_bottom,
                        ..page
                    };
                }
            }
            "papersize" => {
                let id = value.whole()?;
                let known = PAPERS.iter().find(|(own, ..)| i64::from(*own) == id);
                let (_, short, long) = known.ok_or(Fault::ARGUMENT)?;
                (page.width, page.height) = match page.width > page.height {
                    true => (*long, *short),
                    false => (*short, *long),
                };
            }
            "differentfirstpageheaderfooter" => {
                let is_on = self.truth(value)?;
                return self.change_section(end, &LayoutEdit::FirstPage(is_on));
            }
            "oddandevenpagesheaderfooter" => {
                let is_on = self.truth(value)?;
                return self.change_section(end, &LayoutEdit::EvenPages(is_on));
            }
            // Значения, с которыми их записывает Word, ничего не меняют.
            "gutter"
            | "mirrormargins"
            | "verticalalignment"
            | "suppressendnotes"
            | "twopagesonone"
            | "bookfoldprinting"
            | "gutterpos"
            | "sectiondirection"
            | "bookfoldrevprinting" => {
                return match self.number(value)? {
                    0.0 => Ok(()),
                    _ => Err(self.unsupported(Phrase::new(
                        "этот параметр страницы пока не поддерживается",
                        "this page setting is not supported yet",
                    ))),
                };
            }
            "firstpagetray" | "otherpagestray" | "bookfoldprintingsheets" | "sectionstart" => {
                return Ok(());
            }
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.change_section(end, &LayoutEdit::Paper(page))
    }

    pub(super) fn of_text_columns(
        &mut self,
        end: End,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let columns = &self.section(end)?.columns;
        match member {
            "count" => Ok(Value::Long(i32::from(columns.count.max(1)))),
            "spacing" => Ok(Value::Single(columns.gap as f32 / 20.0)),
            "evenlyspaced" => Ok(Value::Long(if columns.own.is_empty() { -1 } else { 0 })),
            "setcount" => {
                let [count] = arranged(given, ["numcolumns"])?;
                let count = u8::try_from(needed(whole(&count)?)?).map_err(|_| Fault::ARGUMENT)?;
                self.change_section(end, &LayoutEdit::Columns(count))?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_text_columns(
        &mut self,
        end: End,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "spacing" => {
                let own = self.number(value)?;
                if !(0.0..=1_584.0).contains(&own) {
                    return Err(Fault::ARGUMENT);
                }
                self.change_section(end, &LayoutEdit::ColumnGap((own * 20.0).round() as u32))
            }
            "evenlyspaced" | "linebetween" => {
                match self.truth(value)? == (member == "evenlyspaced") {
                    true => Ok(()),
                    false => Err(self.unsupported(Phrase::new(
                        "макрос делает только равные колонки без линий между ними",
                        "a macro can only make equal columns without lines between them",
                    ))),
                }
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_bands(
        &mut self,
        (end, is_footer): (End, bool),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(3)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(needed(present(&index))?, 3)?;
                Ok(Thing::Band(end, index * 2 + usize::from(is_footer)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_band(
        &mut self,
        (end, index): (End, usize),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let section = self.section(end)?;
        match member {
            // Текст колонтитула стоит отдельно от документа, поэтому диапазон с
            // ним — сам колонтитул.
            "range" => Ok(Thing::Band(end, index).value()),
            "" | "text" => {
                let known = self.model().band(end, index);
                let text = known.map(|(_, band)| band.text().replace('\n', "\r"));
                Ok(Value::from(format!("{}\r", text.unwrap_or_default()).as_str()))
            }
            "exists" => Ok(Value::Boolean(match index / 2 {
                0 => true,
                1 => section.has_first,
                _ => self.model().has_even,
            })),
            "linktoprevious" => {
                let is_first = self.ends().first() == Some(&end);
                Ok(Value::Boolean(section.bands[index].is_none() && !is_first))
            }
            "pagenumbers" => Ok(Thing::PageNumbers(end, index).value()),
            "isheader" => Ok(Value::Boolean(index.is_multiple_of(2))),
            "index" => Ok(Value::count(index / 2 + 1)),
            "delete" => {
                self.change_section(end, &LayoutEdit::Band(index, String::new()))?;
                Ok(Value::Empty)
            }
            "paragraphs" | "font" | "paragraphformat" | "fields" | "tables" | "inlineshapes"
            | "find" | "shapes" => Err(self.unsupported(Phrase::new(
                "макрос меняет в колонтитуле только текст. Номера {PAGE} и {PAGES} можно писать прямо в нём",
                "a macro can only change the text of a header or footer. Write {PAGE} and {PAGES} right in it",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_band(
        &mut self,
        (end, index): (End, usize),
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        self.section(end)?;
        match member {
            "" | "text" | "range" => {
                let text = self.text(value)?.replace("\r\n", "\n").replace('\r', "\n");
                // Последний конец абзаца у колонтитула уже есть.
                let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
                self.change_section(end, &LayoutEdit::Band(index, text))
            }
            "linktoprevious" => {
                let is_own = !self.truth(value)?;
                self.change_section(end, &LayoutEdit::OwnBand(index, is_own))
            }
            "exists" => {
                let is_on = self.truth(value)?;
                match index / 2 {
                    0 => Ok(()),
                    1 => self.change_section(end, &LayoutEdit::FirstPage(is_on)),
                    _ => self.change_section(end, &LayoutEdit::EvenPages(is_on)),
                }
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_page_numbers(
        &mut self,
        (end, index): (End, usize),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let section = self.section(end)?;
        match member {
            "startingnumber" => Ok(Value::Long(i32::from(section.number.unwrap_or(0)))),
            "restartnumberingatsection" => Ok(Value::Boolean(section.number.is_some())),
            "count" => {
                let known = self.model().band(end, index);
                let text = known.map(|(_, band)| band.text()).unwrap_or_default();
                Ok(Value::count(text.matches("{PAGE}").count()))
            }
            "add" => {
                let [_, first] = arranged(given, ["pagenumberalignment", "firstpage"])?;
                let on_first =
                    present(&first).is_none_or(|own| own.truth(self.locale()) != Ok(false));
                if !on_first {
                    self.change_section(end, &LayoutEdit::FirstPage(true))?;
                }
                let known = self.model().band(end, index);
                let text = known.map(|(_, band)| band.text()).unwrap_or_default();
                if !text.contains("{PAGE}") {
                    let text = match text.trim().is_empty() {
                        true => "{PAGE}".to_owned(),
                        false => format!("{text}\n{{PAGE}}"),
                    };
                    self.change_section(end, &LayoutEdit::Band(index, text))?;
                }
                Ok(Thing::PageNumbers(end, index).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_page_numbers(
        &mut self,
        end: End,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let start = match member {
            "startingnumber" => Some(u16::try_from(value.whole()?).map_err(|_| Fault::ARGUMENT)?),
            "restartnumberingatsection" => match self.truth(value)? {
                true => Some(self.section(end)?.number.unwrap_or(1)),
                false => None,
            },
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.change_section(end, &LayoutEdit::Start(start))
    }
}

/// Номер бумаги и её стороны в двадцатых долях пункта.
const PAPERS: [(i32, u32, u32); 6] = [
    (7, 11_906, 16_838),
    (6, 16_838, 23_811),
    (9, 8_391, 11_906),
    (2, 12_240, 15_840),
    (4, 12_240, 20_160),
    (5, 10_440, 15_120),
];
