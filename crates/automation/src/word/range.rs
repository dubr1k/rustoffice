//! Члены, общие у `Range` и `Selection`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_writer::{Fragment, NoteKind, OBJECT, Operation, Place as Home, Position, SectionStart};
use ro_writer::{LayoutEdit, TextFormat, WriterTransaction};

use super::Word;
use super::place::{after, between, following, linear, linear_end, pieces, step, whole as all};
use super::thing::{FontOwner, FormatOwner, Place, Span, Thing, Unit};
use super::write::selection;
use crate::given::{arranged, given as present, needed, nothing, text, whole};

const FILES: Phrase = Phrase::new(
    "макрос не читает и не пишет файлы. Откройте и сохраните документ сами",
    "a macro does not read or write files. Open and save the document yourself",
);
const LINES: Phrase = Phrase::new(
    "строки и страницы зависят от вёрстки, и макросу они недоступны. Двигайтесь по абзацам, предложениям и словам",
    "lines and pages depend on the layout and are not available to macros. Move by paragraphs, sentences and words",
);
const OBJECTS: Phrase = Phrase::new(
    "макрос копирует только текст с оформлением, а здесь есть рисунки, поля, сноски или таблицы",
    "a macro only copies formatted text, but there are pictures, fields, notes or tables here",
);

/// Куда двигаются по тексту: по частям или сразу к краю.
pub(super) enum Way {
    Pieces(Unit),
    Story,
    /// Ячейка, строка или таблица целиком.
    Home(i64),
}

/// Скопированный текст: по куску на абзац.
#[derive(Debug, Clone)]
pub(super) struct Clip {
    lines: Vec<Fragment>,
    mark: bool,
}

impl Word {
    pub(super) fn way(&self, value: &Value, usual: i64) -> Result<Way, Fault> {
        Ok(match whole(value)?.unwrap_or(usual) {
            1 => Way::Pieces(Unit::Character),
            2 => Way::Pieces(Unit::Word),
            3 => Way::Pieces(Unit::Sentence),
            4 => Way::Pieces(Unit::Paragraph),
            6 => Way::Story,
            own @ (9 | 10 | 12 | 15) => Way::Home(own),
            5 | 7 | 11 => return Err(self.unsupported(LINES)),
            _ => return Err(Fault::ARGUMENT),
        })
    }

    /// Сдвигает место на несколько частей и говорит, на сколько удалось.
    pub(super) fn walk(&self, at: Position, unit: Unit, count: i64) -> (Position, i64) {
        let model = self.model();
        let (mut at, mut done) = (at, 0);
        while done != count {
            match step(model, at, unit, count > 0) {
                Some(next) => at = next,
                None => {
                    // Последний шаг доводит до края текста.
                    let edge = match count > 0 {
                        true => super::place::end(model),
                        false => all(model).start,
                    };
                    if edge != at {
                        at = edge;
                        done += count.signum();
                    }
                    break;
                }
            }
            done += count.signum();
        }
        (at, done)
    }

    /// Часть текста вокруг отрезка: слово, абзац, ячейка, весь текст.
    pub(super) fn around(&self, span: Span, way: &Way) -> Result<Span, Fault> {
        let model = self.model();
        Ok(match way {
            Way::Pieces(unit) => {
                let own = pieces(model, span, *unit)?;
                match (own.first(), own.last()) {
                    (Some(first), Some(last)) => Span {
                        start: first.start,
                        ..*last
                    },
                    _ => span,
                }
            }
            Way::Story => all(model),
            Way::Home(kind) => {
                let own = model.paragraph(span.start.paragraph);
                let home = own.map_or(Home::Body, |own| own.place);
                let Home::Cell { table, row, column } = home else {
                    return Err(self.unsupported(Phrase::new(
                        "место не в таблице",
                        "this place is not in a table",
                    )));
                };
                let is_own = |other: Home| match other {
                    Home::Cell {
                        table: t,
                        row: r,
                        column: c,
                    } => {
                        t == table
                            && match kind {
                                12 => (r, c) == (row, column),
                                10 => r == row,
                                9 => c == column,
                                _ => true,
                            }
                    }
                    Home::Body => false,
                };
                let mut own = model.paragraphs().iter().filter(|own| is_own(own.place));
                let first = own.next().ok_or(Fault::OBJECT)?;
                let last = own.next_back().unwrap_or(first);
                Span {
                    start: Position::new(first.id, 0),
                    end: Position::new(last.id, last.len()),
                    mark: true,
                }
            }
        })
    }

    pub(super) fn shown(&mut self, span: Span) -> Value {
        Thing::Range(self.keep(span)).value()
    }

    /// Диапазон из аргумента: `Range`, `Selection`, абзац, ячейка.
    pub(super) fn place_of(&mut self, value: &Value) -> Result<Place, Fault> {
        let own = value.foreign::<Thing>().ok_or(Fault::TYPE)?.clone();
        match own {
            Thing::Range(own) => Ok(own),
            Thing::Selection => Ok(self.chosen.clone()),
            Thing::Paragraph(id) => self.paragraph_place(id),
            other => match self.member(&other, "range", &[])?.foreign::<Thing>() {
                Some(Thing::Range(own)) => Ok(own.clone()),
                _ => Err(Fault::TYPE),
            },
        }
    }

    pub(super) fn of_range(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let span = own.span();
        let font = FontOwner::Text(own.clone());
        // Собрание сразу с номером: `Paragraphs(1)`.
        let list = |own: &mut Self, list: Thing| match given.is_empty() {
            true => Ok(list.value()),
            false => own.member(&list, "item", given),
        };
        match member {
            "paragraphs" => return list(self, Thing::Pieces(own.clone(), Unit::Paragraph)),
            "words" => return list(self, Thing::Pieces(own.clone(), Unit::Word)),
            "characters" => return list(self, Thing::Pieces(own.clone(), Unit::Character)),
            "sentences" => return list(self, Thing::Pieces(own.clone(), Unit::Sentence)),
            "tables" => return list(self, Thing::Tables(own.clone())),
            "fields" => return list(self, Thing::Fields(own.clone())),
            "hyperlinks" => return list(self, Thing::Links(own.clone())),
            "revisions" => return list(self, Thing::Revisions(own.clone())),
            "inlineshapes" => return list(self, Thing::Pictures(own.clone())),
            "bookmarks" => return list(self, Thing::Bookmarks(Some(own.clone()))),
            "comments" => return list(self, Thing::Comments),
            "footnotes" => return list(self, Thing::Notes(NoteKind::Footnote)),
            "endnotes" => return list(self, Thing::Notes(NoteKind::Endnote)),
            "cells" | "rows" | "columns" => {
                let own = self.table_part(span, member)?;
                return list(self, own);
            }
            "sections" => {
                let model = self.model();
                let end = model.section_end(span.start.paragraph);
                let index = match given.is_empty() {
                    true => 1,
                    false => {
                        let [index] = arranged(given, ["index"])?;
                        whole(&index)?.unwrap_or(1)
                    }
                };
                return match index {
                    1 => Ok(Thing::Section(end).value()),
                    _ => Err(Fault::SUBSCRIPT),
                };
            }
            "information" => {
                let [kind] = arranged(given, ["type"])?;
                return self.information(span, needed(whole(&kind)?)?);
            }
            _ => {}
        }
        if let Some(done) = self.moved(own, member, given)? {
            return Ok(done);
        }
        if let Some(done) = self.edited(own, member, given)? {
            return Ok(done);
        }
        nothing(given)?;
        let model = self.model();
        Ok(match member {
            "" | "text" => Value::from(self.text_of(span).as_str()),
            "start" => Value::count(linear(model, span.start)),
            "end" => Value::count(linear_end(model, span)),
            "storylength" => Value::count(linear_end(model, all(model))),
            "storytype" => Value::Long(1),
            "font" => Thing::Font(font).value(),
            "bold" | "italic" | "underline" => return self.of_font(&font, member, &[]),
            "highlightcolorindex" => Value::Long(0),
            "paragraphformat" => Thing::ParagraphFormat(FormatOwner::Text(own.clone())).value(),
            "listformat" => Thing::ListFormat(own.clone()).value(),
            "find" => Thing::Find(own.clone()).value(),
            "style" | "paragraphstyle" => match self.style_of(span) {
                Some(own) => Thing::Style(own).value(),
                None => Value::Empty,
            },
            "duplicate" => self.shown(span),
            "document" | "parent" => Thing::Document.value(),
            "application" => Thing::Application.value(),
            "pagesetup" => Thing::Page(model.section_end(span.start.paragraph)).value(),
            "isendofrowmark" => Value::Boolean(false),
            "languageid" | "noproofing" => Value::Long(0),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    /// Перемещения и сравнения: документ они не меняют.
    fn moved(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Option<Value>, Fault> {
        let span = own.span();
        let model = self.model();
        let is_chosen = *own == self.chosen;
        let output = match member {
            "select" => {
                nothing(given)?;
                self.choose(span);
                Value::Empty
            }
            "collapse" => {
                let [direction] = arranged(given, ["direction"])?;
                let at = match whole(&direction)?.unwrap_or(1) {
                    1 => span.start,
                    0 => after(model, span),
                    _ => return Err(Fault::ARGUMENT),
                };
                own.set(Span::caret(at));
                Value::Empty
            }
            "setrange" => {
                let [start, end] = arranged(given, ["start", "end"])?;
                let start = needed(whole(&start)?)?.max(0) as usize;
                let end = needed(whole(&end)?)?.max(0) as usize;
                own.set(between(model, start, end));
                Value::Empty
            }
            "wholestory" => {
                nothing(given)?;
                own.set(all(model));
                Value::Empty
            }
            "expand" => {
                let [unit] = arranged(given, ["unit"])?;
                let before = linear_end(model, span) - linear(model, span.start);
                let new = self.around(span, &self.way(&unit, 2)?)?;
                own.set(new);
                let model = self.model();
                let size = linear_end(model, new) - linear(model, new.start);
                Value::count(size.saturating_sub(before))
            }
            "move" | "movestart" | "moveend" => {
                let [unit, count] = arranged(given, ["unit", "count"])?;
                let count = self.count(&count)?;
                match self.way(&unit, 1)? {
                    Way::Pieces(unit) => self.move_ends(own, member, unit, count),
                    way => {
                        let edge = self.around(all(model), &way).unwrap_or(all(model));
                        let new = match (member, count > 0) {
                            ("movestart", false) => Span {
                                start: edge.start,
                                ..span
                            },
                            ("moveend", true) => Span {
                                end: edge.end,
                                mark: true,
                                ..span
                            },
                            (_, true) => Span::caret(edge.end),
                            (_, false) => Span::caret(edge.start),
                        };
                        own.set(new);
                        Value::whole_number(count.signum())
                    }
                }
            }
            "startof" | "endof" => {
                let [unit, extend] = arranged(given, ["unit", "extend"])?;
                let extends = whole(&extend)?.unwrap_or(0) == 1;
                let edge = match member {
                    "startof" => Span::caret(span.start),
                    _ => Span::caret(match span.mark {
                        true => span.end,
                        false => after(model, span),
                    }),
                };
                let around = self.around(edge, &self.way(&unit, 2)?)?;
                let was = (linear(model, span.start), linear_end(model, span));
                let (from, to) = (linear(model, around.start), linear_end(model, around));
                let new = match (member, extends) {
                    ("startof", true) => between(model, from, was.1),
                    ("startof", false) => Span::caret(around.start),
                    (_, true) => between(model, was.0, to),
                    (_, false) => Span::caret(after(model, around)),
                };
                own.set(new);
                let gap = match member {
                    "startof" => from as i64 - was.0 as i64,
                    _ => to as i64 - was.1 as i64,
                };
                Value::whole_number(gap)
            }
            "next" | "previous" => {
                let [unit, count] = arranged(given, ["unit", "count"])?;
                let Way::Pieces(unit) = self.way(&unit, 1)? else {
                    return Err(Fault::ARGUMENT);
                };
                let count = self.count(&count)?.max(1);
                let own = pieces(model, span, unit)?;
                let mut at = match (member, own.last()) {
                    ("next", Some(last)) => last.start,
                    _ => own.first().map_or(span.start, |own| own.start),
                };
                let mut left = count;
                while left > 0 {
                    match step(model, at, unit, member == "next") {
                        Some(next) => at = next,
                        None => return Ok(Some(Value::NOTHING)),
                    }
                    left -= 1;
                }
                let new = self.around(Span::caret(at), &Way::Pieces(unit))?;
                self.shown(new)
            }
            "inrange" | "isequal" => {
                let [other] = arranged(given, ["range"])?;
                let other = self.place_of(needed(present(&other))?)?.span();
                let model = self.model();
                let ends = |own: Span| (linear(model, own.start), linear_end(model, own));
                let (one, two) = (ends(span), ends(other));
                Value::Boolean(match member {
                    "isequal" => one == two,
                    _ => two.0 <= one.0 && one.1 <= two.1,
                })
            }
            "goto" => {
                let [what, _, _, name] = arranged(given, ["what", "which", "count", "name"])?;
                // Закладка: остальные места зависят от вёрстки.
                if whole(&what)?.unwrap_or(-1) != -1 {
                    return Err(self.unsupported(LINES));
                }
                let name = needed(text(&name, self.locale())?)?;
                let mark = self.bookmark_span(&name)?;
                if is_chosen {
                    self.choose(mark);
                }
                self.shown(mark)
            }
            _ => return Ok(None),
        };
        Ok(Some(output))
    }

    fn move_ends(&mut self, own: &Place, member: &str, unit: Unit, count: i64) -> Value {
        let span = own.span();
        let (new, done) = match member {
            "movestart" => {
                let (start, done) = self.walk(span.start, unit, count);
                let model = self.model();
                let (from, to) = (linear(model, start), linear_end(model, span));
                (between(model, from, to.max(from)), done)
            }
            "moveend" => {
                let model = self.model();
                let from = after(model, span);
                let is_edge = span.mark && from == span.end;
                // Конец текста уже внутри: дальше двигаться некуда.
                if is_edge && count > 0 && following(model, span.end).is_none() {
                    return Value::Long(0);
                }
                let (end, mut done) = self.walk(from, unit, count);
                let model = self.model();
                let start = linear(model, span.start);
                let mut to = linear(model, end);
                // Последний конец абзаца тоже знак.
                if count > done && end == super::place::end(model) {
                    to += 1;
                    done += 1;
                }
                (between(model, start.min(to), to), done)
            }
            _ => {
                let model = self.model();
                let from = match (span.is_caret(), count > 0) {
                    (true, _) | (false, false) => span.start,
                    (false, true) => after(model, span),
                };
                // Непустой отрезок сначала сжимается, это тоже шаг.
                let spent = i64::from(!span.is_caret()) * count.signum();
                let (at, done) = self.walk(from, unit, count - spent);
                (Span::caret(at), done + spent)
            }
        };
        own.set(new);
        Value::whole_number(done)
    }

    /// Правка текста отрезка.
    fn edited(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Option<Value>, Fault> {
        let span = own.span();
        match member {
            "delete" => {
                let [unit, count] = arranged(given, ["unit", "count"])?;
                let count = self.count(&count)?;
                let mut target = span;
                if span.is_caret() {
                    let Way::Pieces(unit) = self.way(&unit, 1)? else {
                        return Err(Fault::ARGUMENT);
                    };
                    let (at, _) = self.walk(span.start, unit, count);
                    let model = self.model();
                    target = between(model, linear(model, span.start), linear(model, at));
                }
                if target.is_caret() {
                    return Ok(Some(Value::Long(0)));
                }
                let left = self.write(target, "")?;
                own.set(Span::caret(left.start));
                Ok(Some(Value::Long(1)))
            }
            "insertbefore" => {
                let [text] = arranged(given, ["text"])?;
                let text = self.text(needed(present(&text))?)?;
                self.add_before(own, &text)?;
                Ok(Some(Value::Empty))
            }
            "insertafter" => {
                let [text] = arranged(given, ["text"])?;
                let text = self.text(needed(present(&text))?)?;
                let new = self.write(Span::caret(after(self.model(), span)), &text)?;
                let now = own.span();
                // Последний конец абзаца остаётся за новым текстом.
                let keeps = now.mark && following(self.model(), now.end).is_none();
                if !keeps {
                    own.set(Span {
                        end: new.end,
                        mark: false,
                        ..now
                    });
                }
                Ok(Some(Value::Empty))
            }
            "insertparagraph" => {
                nothing(given)?;
                let new = self.write(span, "\r")?;
                own.set(new);
                Ok(Some(Value::Empty))
            }
            "insertparagraphbefore" => {
                nothing(given)?;
                self.add_before(own, "\r")?;
                Ok(Some(Value::Empty))
            }
            "insertparagraphafter" => {
                nothing(given)?;
                // Новый абзац стоит за прежним и продолжает его оформление.
                let new = self.write(Span::caret(span.end), "\r")?;
                let now = own.span();
                own.set(Span {
                    end: new.end,
                    mark: span.mark,
                    ..now
                });
                Ok(Some(Value::Empty))
            }
            "insertbreak" => {
                let [kind] = arranged(given, ["type"])?;
                self.insert_break(own, whole(&kind)?.unwrap_or(7))?;
                Ok(Some(Value::Empty))
            }
            "insertsymbol" => {
                let [code, ..] = arranged(given, ["characternumber", "font", "unicode", "bias"])?;
                let code = needed(whole(&code)?)?;
                // Отрицательные номера — те же знаки Юникода.
                let code = u32::try_from(if code < 0 { code + 65_536 } else { code }).ok();
                let symbol = code.and_then(char::from_u32).ok_or(Fault::ARGUMENT)?;
                let new = self.write(span, &symbol.to_string())?;
                own.set(new);
                Ok(Some(Value::Empty))
            }
            "insertdatetime" => Err(self.unsupported(Phrase::new(
                "дату вставляет Fields.Add или текст из Format(Now, …)",
                "insert a date with Fields.Add or with text from Format(Now, …)",
            ))),
            "copy" | "cut" => {
                nothing(given)?;
                self.clip = Some(self.clipped(span)?);
                if member == "cut" {
                    let left = self.write(span, "")?;
                    own.set(Span::caret(left.start));
                }
                Ok(Some(Value::Empty))
            }
            "paste" | "pasteandformat" | "pastespecial" => {
                let clip = self.clip.clone().ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "макрос видит только то, что скопировал сам. Буфер обмена компьютера ему недоступен",
                        "a macro only sees what it copied itself. The system clipboard is not available to it",
                    ))
                })?;
                let new = self.paste(span, &clip)?;
                own.set(match *own == self.chosen {
                    true => Span::caret(new.end),
                    false => new,
                });
                Ok(Some(Value::Empty))
            }
            "converttotable" => self.converted(own, given).map(Some),
            "insertfile" | "insertdatabase" | "importfragment" | "exportfragment" | "insertxml"
            | "formattedtext" | "wordopenxml" | "xml" => Err(self.unsupported(FILES)),
            "sort"
            | "autoformat"
            | "checkspelling"
            | "checkgrammar"
            | "insertcaption"
            | "insertcrossreference" => Err(self.unsupported(Phrase::new(
                "эта команда Word макросу недоступна",
                "this Word command is not available to macros",
            ))),
            _ => Ok(None),
        }
    }

    fn add_before(&mut self, own: &Place, text: &str) -> Result<(), Fault> {
        let span = own.span();
        let new = self.write(Span::caret(span.start), text)?;
        let now = own.span();
        own.set(match span.is_caret() {
            true => new,
            false => Span {
                start: new.start,
                ..now
            },
        });
        Ok(())
    }

    /// Разрыв страницы, строки или раздела вместо отрезка.
    fn insert_break(&mut self, own: &Place, kind: i64) -> Result<(), Fault> {
        let start = match kind {
            // Строка внутри абзаца.
            6 | 9..=11 => {
                let new = self.write(own.span(), "\u{b}")?;
                own.set(Span::caret(new.end));
                return Ok(());
            }
            7 => None,
            2 => Some(SectionStart::NextPage),
            3 => Some(SectionStart::Continuous),
            4 => Some(SectionStart::EvenPage),
            5 => Some(SectionStart::OddPage),
            _ => {
                return Err(self.unsupported(Phrase::new(
                    "разрыв колонки макрос не вставляет",
                    "a macro cannot insert a column break",
                )));
            }
        };
        let new = self.write(own.span(), "\r")?;
        let edit = match start {
            // Новая страница начинается с нового абзаца.
            None => {
                let at = selection(Span::caret(new.end));
                let rule = ro_writer::PageRule::BreakBefore;
                self.model().set_page_rule(&at, rule, true)
            }
            Some(start) => {
                let at = selection(Span::caret(new.start));
                self.model()
                    .layout_edit(&at, &LayoutEdit::Section(Some(start)))
            }
        };
        self.commit(edit)?;
        own.set(Span::caret(new.end));
        Ok(())
    }

    fn clipped(&self, span: Span) -> Result<Clip, Fault> {
        let model = self.model();
        let home = |at: Position| model.paragraph(at.paragraph).map(|own| own.place).ok();
        let range = super::place::touched(model, span);
        let first = home(span.start);
        let last = range.end() - range.start();
        let mut lines = Vec::new();
        for (at, own) in model.paragraphs()[range].iter().enumerate() {
            let from = if at == 0 { span.start.offset } else { 0 };
            let to = if at == last {
                span.end.offset
            } else {
                own.len()
            };
            let part = own.content.slice(from..to.max(from));
            let part = part.map_err(|error| self.wrong(&error))?;
            if part.text().contains(OBJECT) || Some(own.place) != first {
                return Err(self.unsupported(OBJECTS));
            }
            // Пометки и ссылки на обсуждения остаются у исходного текста.
            lines.push(part.restyle(|own| {
                *own = TextFormat {
                    revision: None,
                    comments: Vec::new(),
                    bookmarks: Vec::new(),
                    control: None,
                    ..own.clone()
                };
            }));
        }
        Ok(Clip {
            lines,
            mark: span.mark && following(model, span.end).is_some(),
        })
    }

    fn paste(&mut self, span: Span, clip: &Clip) -> Result<Span, Fault> {
        let lines: Vec<String> = clip
            .lines
            .iter()
            .map(|own| own.text().replace('\n', "\u{b}"))
            .collect();
        let mut text = lines.join("\r");
        if clip.mark {
            text.push('\r');
        }
        let new = self.write(span, &text)?;
        // При записи исправлений оформление меняет только сам рецензент.
        if self.model().tracks_changes {
            return Ok(new);
        }
        let model = self.model();
        let first = *super::place::touched(model, new).start();
        let mut operations = Vec::new();
        for (at, line) in clip.lines.iter().enumerate() {
            let Some(own) = model.paragraphs().get(first + at) else {
                break;
            };
            let from = if at == 0 { new.start.offset } else { 0 };
            let range = from..from + line.len();
            if own.text().get(range.clone()) == Some(line.text()) && !line.is_empty() {
                operations.push(Operation::Replace {
                    paragraph: own.id,
                    range,
                    with: line.clone(),
                });
            }
        }
        let label = Phrase::new("Вставка", "Paste");
        self.commit(Ok(WriterTransaction::new(label, operations)))?;
        Ok(new)
    }

    fn information(&mut self, span: Span, kind: i64) -> Result<Value, Fault> {
        let model = self.model();
        let own = model.paragraph(span.end.paragraph);
        let home = own.map_or(Home::Body, |own| own.place);
        let table = |table: u32| model.tables.get(table as usize);
        Ok(match (kind, home) {
            (12, _) => Value::Boolean(home != Home::Body),
            (13 | 14, Home::Cell { row, .. }) => Value::count(row as usize + 1),
            (16 | 17, Home::Cell { column, .. }) => Value::count(column as usize + 1),
            (15, Home::Cell { table: own, .. }) => {
                Value::count(table(own).map_or(0, |own| own.rows as usize))
            }
            (18, Home::Cell { table: own, .. }) => {
                Value::count(table(own).map_or(0, |own| own.columns as usize))
            }
            (13..=18, Home::Body) => Value::Long(-1),
            (1 | 3 | 4, _) => {
                let pages = model.surroundings.pages.and_then(|own| (own.0)(model));
                let pages = pages.ok_or_else(|| self.unsupported(LINES))?;
                match kind {
                    4 => Value::count(pages.total as usize),
                    _ => {
                        let own = pages.pages.get(&span.end.paragraph);
                        Value::count(own.copied().unwrap_or(1) as usize)
                    }
                }
            }
            _ => return Err(self.unsupported(LINES)),
        })
    }

    pub(super) fn set_range(
        &mut self,
        own: &Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let span = own.span();
        match member {
            "" | "text" => {
                let text = self.text(value)?;
                let new = self.write(span, &text)?;
                own.set(new);
                Ok(())
            }
            "start" | "end" => {
                let at = value.whole()?.max(0) as usize;
                let model = self.model();
                let (start, end) = (linear(model, span.start), linear_end(model, span));
                own.set(match member {
                    "start" => between(model, at, end.max(at)),
                    _ => between(model, start.min(at), at),
                });
                Ok(())
            }
            "style" => {
                let id = self.style_id(value)?;
                self.assign_style(span, &id)
            }
            "bold" | "italic" | "underline" => {
                self.set_font(&FontOwner::Text(own.clone()), member, value)
            }
            "font" => self.set_font(&FontOwner::Text(own.clone()), "", value),
            "case" => self.set_case(span, value.whole()?),
            "highlightcolorindex" => match value.whole()? {
                0 => Ok(()),
                _ => Err(self.unsupported(Phrase::new(
                    "выделение текста цветом в документах пока не поддерживается",
                    "text highlighting is not supported in documents yet",
                ))),
            },
            "formattedtext" => {
                let from = self.place_of(value)?.span();
                let clip = self.clipped(from)?;
                let new = self.paste(own.span(), &clip)?;
                own.set(new);
                Ok(())
            }
            // Язык проверки правописания документ не хранит.
            "languageid" | "noproofing" | "languageidfareast" | "languageidother" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Меняет регистр, оформление каждого участка остаётся.
    fn set_case(&mut self, span: Span, case: i64) -> Result<(), Fault> {
        let mut is_first = true;
        let mut operations = Vec::new();
        for (id, range) in self.stretches(span) {
            let model = self.model();
            let own = model.paragraph(id).map_err(|error| self.wrong(&error))?;
            let mut with = Fragment::default();
            let (mut at, mut before) = (0, None);
            is_first |= range.start == 0;
            let part = own.content.slice(range.clone());
            let part = part.map_err(|error| self.wrong(&error))?;
            let mut objects = part.objects().iter();
            for run in part.runs() {
                let mut text = String::new();
                for symbol in part.text()[at..at + run.len].chars() {
                    if symbol == OBJECT {
                        with.push_text(&text, run.format.clone());
                        text.clear();
                        if let Some(object) = objects.next() {
                            with.push_object(object.clone(), run.format.clone());
                        }
                        continue;
                    }
                    let is_start = !before.is_some_and(char::is_alphanumeric);
                    before = Some(symbol);
                    let opens = is_first && symbol.is_alphabetic();
                    if symbol.is_alphabetic() {
                        is_first = false;
                    } else if matches!(symbol, '.' | '!' | '?') {
                        is_first = true;
                    }
                    let upper = match case {
                        0 => false,
                        1 => true,
                        2 => is_start,
                        4 => opens,
                        5 => !symbol.is_uppercase(),
                        _ => return Err(Fault::ARGUMENT),
                    };
                    match upper {
                        true => text.extend(symbol.to_uppercase()),
                        false => text.extend(symbol.to_lowercase()),
                    }
                }
                with.push_text(&text, run.format.clone());
                at += run.len;
            }
            operations.push(Operation::Replace {
                paragraph: id,
                range,
                with,
            });
        }
        let label = Phrase::new("Регистр", "Change case");
        self.commit(Ok(WriterTransaction::new(label, operations)))
    }
}
