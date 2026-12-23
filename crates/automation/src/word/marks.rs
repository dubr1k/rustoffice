//! То, чем отмечен текст: закладки, обсуждения, поля, ссылки, исправления и
//! рисунки.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_commands::Edit;
use ro_i18n::Phrase;
use ro_writer::{
    CommentEdit, CommentId, InlineObject, LayoutEdit, OBJECT, ObjectKind, Position, ReviewScope,
    RevisionKind, Signature, ThreadEdit,
};

use super::Word;
use super::place::{between, linear, touched, whole as all};
use super::thing::{Place, Span, Thing};
use super::write::selection;
use crate::given::{arranged, given as present, needed, nothing, place, text, whole};

const FILES: Phrase = Phrase::new(
    "макрос не читает файлы. Вставьте рисунок сами",
    "a macro does not read files. Insert the picture yourself",
);

impl Word {
    /// Элемент собрания по номеру из аргумента `index`.
    fn chosen_of<T>(&self, given: &[Given], mut all: Vec<T>) -> Result<T, Fault> {
        let [index] = arranged(given, ["index"])?;
        let index = place(needed(present(&index))?, all.len())?;
        Ok(all.swap_remove(index))
    }

    /// Находится ли место внутри отрезка.
    fn holds(&self, span: Span, at: Position) -> bool {
        let model = self.model();
        let key = |at: Position| (model.index_of(at.paragraph).unwrap_or(0), at.offset);
        let own = key(at);
        key(span.start) <= own && (own < key(span.end) || (span.mark && own == key(span.end)))
    }

    pub(super) fn bookmark_span(&self, name: &str) -> Result<Span, Fault> {
        let own = self.model().bookmark(name.trim());
        let own = own.ok_or_else(|| {
            self.unsupported(Phrase::new(
                "такой закладки нет",
                "there is no such bookmark",
            ))
        })?;
        Ok(Span {
            start: own.from,
            end: own.to,
            mark: false,
        })
    }

    pub(super) fn of_bookmarks(
        &mut self,
        inside: Option<&Place>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let names = |own: &Self| -> Vec<String> {
            let known = own.model().bookmarks().into_iter();
            let mut names: Vec<String> = known
                .filter(|mark| !mark.is_hidden())
                .filter(|mark| inside.is_none_or(|span| own.holds(span.span(), mark.from)))
                .map(|mark| mark.name.to_string())
                .collect();
            names.sort_by_key(|name| name.to_lowercase());
            names
        };
        match member {
            "count" => Ok(Value::count(names(self).len())),
            "exists" => {
                let [name] = arranged(given, ["name"])?;
                let name = self.text(needed(present(&name))?)?;
                Ok(Value::Boolean(self.model().bookmark(name.trim()).is_some()))
            }
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                if let Value::Text(name) = &index {
                    self.bookmark_span(name)?;
                    return Ok(Thing::Bookmark(name.trim().to_owned()).value());
                }
                let name = self.chosen_of(given, names(self))?;
                Ok(Thing::Bookmark(name).value())
            }
            "add" => {
                let [name, at] = arranged(given, ["name", "range"])?;
                let name = self.text(needed(present(&name))?)?;
                let at = match present(&at) {
                    Some(at) => self.place_of(at)?,
                    None => self.chosen.clone(),
                };
                let edit = self.model().set_bookmark(&selection(at.span()), &name);
                self.commit(edit)?;
                Ok(Thing::Bookmark(name.trim().to_owned()).value())
            }
            "showhidden" => Ok(Value::Boolean(false)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_bookmark(
        &mut self,
        name: &str,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let span = self.bookmark_span(name)?;
        let model = self.model();
        match member {
            "" | "name" => Ok(Value::from(name)),
            "range" => Ok(self.shown(span)),
            "start" => Ok(Value::count(linear(model, span.start))),
            "end" => Ok(Value::count(linear(model, span.end))),
            "empty" => Ok(Value::Boolean(span.is_caret())),
            "select" => {
                self.choose(span);
                Ok(Value::Empty)
            }
            "delete" => {
                let edit = model.remove_bookmark(name);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_comments(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.model().comments.len())),
            "" | "item" => {
                let own = self.model().comments.iter().map(|own| own.thread.id());
                let id = self.chosen_of(given, own.collect())?;
                Ok(Thing::Comment(id).value())
            }
            "add" => {
                let [at, text] = arranged(given, ["range", "text"])?;
                let at = self.place_of(needed(present(&at))?)?.span();
                let text = match present(&text) {
                    Some(text) => self.text(text)?.replace('\r', "\n"),
                    None => String::new(),
                };
                let model = self.model();
                let edit = CommentEdit::Add {
                    signature: Signature::new(
                        &model.reviewer.author,
                        model.surroundings.now.clone(),
                    ),
                    text,
                };
                let edit = model.edit_comments(&selection(at), &edit);
                self.commit(edit)?;
                let last = self.model().comments.last().ok_or(Fault::OBJECT)?;
                Ok(Thing::Comment(last.thread.id()).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn change_comment(&mut self, edit: ThreadEdit) -> Result<(), Fault> {
        let at = selection(self.chosen.span());
        let edit = self.model().edit_comments(&at, &CommentEdit::Thread(edit));
        self.commit(edit)
    }

    pub(super) fn of_comment(
        &mut self,
        id: CommentId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let model = self.model();
        let own = model.comment(id).ok_or_else(|| self.gone())?;
        let remark = &own.thread.remark;
        match member {
            // Текст обсуждения стоит отдельно от документа, поэтому диапазон с
            // ним — само обсуждение.
            "range" => Ok(Thing::Comment(id).value()),
            "" | "text" => Ok(Value::from(remark.text.replace('\n', "\r").as_str())),
            "author" => Ok(Value::from(remark.signature.author.as_str())),
            "initial" => {
                let words = remark.signature.author.split_whitespace();
                let own: String = words.filter_map(|own| own.chars().next()).collect();
                Ok(Value::from(own.as_str()))
            }
            "done" => Ok(Value::Boolean(own.thread.is_resolved)),
            "index" => {
                let at = model.comments.iter().position(|own| own.thread.id() == id);
                Ok(Value::count(at.map_or(0, |at| at + 1)))
            }
            "scope" | "reference" => {
                let ranges = model.comment_ranges();
                let (start, end) = *ranges.get(&id).ok_or_else(|| self.gone())?;
                Ok(self.shown(Span {
                    start,
                    end,
                    mark: false,
                }))
            }
            "delete" | "deleterecursively" => {
                self.change_comment(ThreadEdit::Remove(id))?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_comment(
        &mut self,
        id: CommentId,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "" | "text" | "range" => {
                let text = self.text(value)?.replace("\r\n", "\n").replace('\r', "\n");
                self.change_comment(ThreadEdit::SetText(id, text))
            }
            "done" => {
                let is_done = self.truth(value)?;
                self.change_comment(ThreadEdit::Resolve(id, is_done))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Объекты отрезка, которые подходят под условие, и их места.
    fn objects(&self, span: Span, own: impl Fn(&InlineObject) -> bool) -> Vec<Span> {
        let model = self.model();
        let mut output = Vec::new();
        for paragraph in &model.paragraphs()[touched(model, span)] {
            let places = paragraph.text().match_indices(OBJECT);
            for ((at, _), object) in places.zip(paragraph.content.objects()) {
                let start = Position::new(paragraph.id, at);
                if own(object) && self.holds(span, start) {
                    output.push(Span {
                        start,
                        end: Position::new(paragraph.id, at + OBJECT.len_utf8()),
                        mark: false,
                    });
                }
            }
        }
        output
    }

    /// Объект, на который указывает диапазон.
    fn object(&self, own: &Place) -> Result<&InlineObject, Fault> {
        let at = own.span().start;
        let paragraph = self.model().paragraph(at.paragraph);
        let paragraph = paragraph.map_err(|_| self.gone())?;
        let mut places = paragraph.text().match_indices(OBJECT);
        let index = places.position(|(offset, _)| offset == at.offset);
        let index = index.ok_or_else(|| self.gone())?;
        paragraph.content.objects().get(index).ok_or(Fault::OBJECT)
    }

    pub(super) fn of_fields(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let span = own.span();
        let known =
            |own: &Self| own.objects(span, |own| own.code().is_some() || own.edge().is_some());
        match member {
            "count" => Ok(Value::count(known(self).len())),
            "" | "item" => {
                let own = self.chosen_of(given, known(self))?;
                Ok(Thing::Field(self.keep(own)).value())
            }
            // Поля считаются вместе: одни ссылаются на другие.
            "update" => {
                nothing(given)?;
                let edit = self.model().refresh_fields();
                self.upset(|own| own.commit(edit))?;
                Ok(Value::Long(0))
            }
            "unlink" | "togglecodes" | "locked" => Err(self.unsupported(Phrase::new(
                "эта команда для полей макросу недоступна",
                "this field command is not available to macros",
            ))),
            "add" => {
                let [at, kind, code, _] =
                    arranged(given, ["range", "type", "text", "preserveformatting"])?;
                let at = self.place_of(needed(present(&at))?)?;
                let rest = text(&code, self.locale())?.unwrap_or_default();
                let name = match whole(&kind)?.unwrap_or(-1) {
                    -1 => "",
                    3 => "REF",
                    15 => "TITLE",
                    16 => "SUBJECT",
                    17 => "AUTHOR",
                    21 => "CREATEDATE",
                    22 => "SAVEDATE",
                    26 => "NUMPAGES",
                    27 => "NUMWORDS",
                    29 => "FILENAME",
                    31 => "DATE",
                    32 => "TIME",
                    33 => "PAGE",
                    59 => "MERGEFIELD",
                    _ => return Err(Fault::ARGUMENT),
                };
                let code = format!("{name} {rest}");
                let edit = self.model().insert_field(&selection(at.span()), &code);
                let edit = edit.map_err(|error| self.wrong(&error))?;
                let end = edit.selection.as_ref().map(|own| own.head);
                self.upset(|own| own.commit(Ok(edit)))?;
                let model = self.model();
                let end = linear(model, end.unwrap_or(at.span().end));
                let span = between(model, end.saturating_sub(1), end);
                Ok(Thing::Field(self.keep(span)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_field(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let object = self.object(own)?;
        match member {
            "code" => Ok(Thing::FieldCode(own.clone()).value()),
            "" | "result" => Ok(Thing::Range(own.clone()).value()),
            "type" => {
                let name = object.code().and_then(|own| own.split_whitespace().next());
                Ok(Value::Long(
                    match name.unwrap_or("TOC").to_uppercase().as_str() {
                        "REF" => 3,
                        "TOC" => 13,
                        "TITLE" => 15,
                        "SUBJECT" => 16,
                        "AUTHOR" => 17,
                        "CREATEDATE" => 21,
                        "SAVEDATE" => 22,
                        "NUMPAGES" => 26,
                        "NUMWORDS" => 27,
                        "FILENAME" => 29,
                        "DATE" => 31,
                        "TIME" => 32,
                        "PAGE" => 33,
                        "MERGEFIELD" => 59,
                        _ => -1,
                    },
                ))
            }
            "update" => {
                let everything = all(self.model());
                let everything = self.keep(everything);
                self.of_fields(&everything, "update", &[])?;
                Ok(Value::Boolean(true))
            }
            "select" => {
                self.choose(own.span());
                Ok(Value::Empty)
            }
            "delete" => {
                self.write(own.span(), "")?;
                Ok(Value::Empty)
            }
            "unlink" => {
                let text = object.label.clone();
                self.write(own.span(), &text)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_code(&mut self, own: &Place, member: &str) -> Result<Value, Fault> {
        match member {
            "" | "text" => {
                let object = self.object(own)?;
                Ok(Value::from(object.code().unwrap_or("TOC")))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Ссылки отрезка: соседние участки с одним адресом — одна ссылка.
    fn links(&self, span: Span) -> Vec<Span> {
        let mut output: Vec<(Span, &ro_writer::Link)> = Vec::new();
        for (id, range) in self.stretches(span) {
            let Ok(own) = self.model().paragraph(id) else {
                continue;
            };
            let mut at = 0;
            for run in own.content.runs() {
                let start = Position::new(id, at);
                at += run.len;
                let Some(link) = run.format.link.as_ref() else {
                    continue;
                };
                if at <= range.start || start.offset >= range.end {
                    continue;
                }
                let end = Position::new(id, at);
                match output.last_mut() {
                    Some((last, known)) if last.end == start && *known == link => last.end = end,
                    _ => {
                        let mark = false;
                        output.push((Span { start, end, mark }, link));
                    }
                }
            }
        }
        output.into_iter().map(|(span, _)| span).collect()
    }

    pub(super) fn of_links(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.links(own.span()).len())),
            "" | "item" => {
                let own = self.chosen_of(given, self.links(own.span()))?;
                Ok(Thing::Link(self.keep(own)).value())
            }
            "add" => {
                let [at, address, sub, _, shown, _] = arranged(
                    given,
                    [
                        "anchor",
                        "address",
                        "subaddress",
                        "screentip",
                        "texttodisplay",
                        "target",
                    ],
                )?;
                let at = self.place_of(needed(present(&at))?)?;
                let mut target = text(&address, self.locale())?.unwrap_or_default();
                if let Some(sub) = text(&sub, self.locale())?.filter(|own| !own.is_empty()) {
                    target = format!("{target}#{sub}");
                }
                let mut span = at.span();
                span.mark = false;
                match text(&shown, self.locale())?.filter(|own| !own.is_empty()) {
                    Some(shown) => span = self.write(span, &shown)?,
                    None if span.is_caret() => span = self.write(span, &target)?,
                    None => {}
                }
                let edit = self.model().set_link(&selection(span), Some(&target));
                self.commit(edit)?;
                Ok(Thing::Link(self.keep(span)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_link(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let span = own.span();
        let model = self.model();
        let found = model.link_at(&selection(span));
        let (_, _, link) = found.ok_or_else(|| self.gone())?;
        let (address, sub) = link.target.split_once('#').unwrap_or((&link.target, ""));
        match member {
            "" | "address" => Ok(Value::from(address)),
            "subaddress" => Ok(Value::from(sub)),
            "name" => Ok(Value::from(link.target.as_str())),
            "texttodisplay" => Ok(Value::from(self.text_of(span).as_str())),
            "range" => Ok(Thing::Range(own.clone()).value()),
            "screentip" | "target" => Ok(Value::from("")),
            "type" => Ok(Value::Long(0)),
            "delete" => {
                nothing(given)?;
                let edit = model.set_link(&selection(span), None);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            // Переход открыл бы чужой адрес без ведома пользователя.
            "follow" => Err(self.unsupported(Phrase::new(
                "макрос не открывает адреса",
                "a macro does not open addresses",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_link(
        &mut self,
        own: &Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let span = own.span();
        let text = self.text(value)?;
        let found = self.model().link_at(&selection(span));
        let (_, _, link) = found.ok_or_else(|| self.gone())?;
        let (address, sub) = link.target.split_once('#').unwrap_or((&link.target, ""));
        let target = match member {
            "address" if sub.is_empty() => text,
            "address" => format!("{text}#{sub}"),
            "subaddress" if text.is_empty() => address.to_owned(),
            "subaddress" => format!("{address}#{text}"),
            "texttodisplay" => {
                let new = self.write(span, &text)?;
                own.set(new);
                return Ok(());
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        let edit = self.model().set_link(&selection(span), Some(&target));
        self.commit(edit)
    }

    pub(super) fn of_revisions(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let span = own.span();
        let known = |own: &Self| -> Vec<(String, Span)> {
            let all = own.model().revisions().into_iter();
            all.filter(|one| own.holds(span, one.start))
                .map(|one| {
                    let place = Span {
                        start: one.start,
                        end: one.end,
                        mark: one.with_end,
                    };
                    (one.mark.id, place)
                })
                .collect()
        };
        match member {
            "count" => Ok(Value::count(known(self).len())),
            "" | "item" => {
                let (_, span) = self.chosen_of(given, known(self))?;
                Ok(Thing::Revision(self.keep(span)).value())
            }
            "acceptall" | "rejectall" => {
                nothing(given)?;
                let everything = span == all(self.model());
                let scope = ReviewScope {
                    range: (!everything).then_some((span.start, span.end, span.mark)),
                    ..ReviewScope::default()
                };
                self.settle(&scope, member == "acceptall")?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn settle(&mut self, scope: &ReviewScope, accepts: bool) -> Result<(), Fault> {
        let edit = self.model().resolve_revisions(scope, accepts, None);
        self.upset(|own| own.commit(edit))
    }

    pub(super) fn of_revision(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let span = own.span();
        let mut all = self.model().revisions().into_iter();
        let known = all.find(|one| one.start == span.start);
        let known = known.ok_or_else(|| self.gone())?;
        match member {
            "" | "type" => Ok(Value::Long(match known.mark.kind {
                RevisionKind::Inserted => 1,
                RevisionKind::Deleted => 2,
            })),
            "author" => Ok(Value::from(known.mark.author.as_str())),
            "range" => Ok(Thing::Range(own.clone()).value()),
            "accept" | "reject" => {
                self.settle(&ReviewScope::one(&known), member == "accept")?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_pictures(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let span = own.span();
        let known = |own: &Self| own.objects(span, |own| own.kind.is_framed());
        match member {
            "count" => Ok(Value::count(known(self).len())),
            "" | "item" => {
                let own = self.chosen_of(given, known(self))?;
                Ok(Thing::Picture(self.keep(own)).value())
            }
            "addpicture" | "addoleobject" | "addchart" | "addchart2" | "addolecontrol" => {
                Err(self.unsupported(FILES))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_picture(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let object = self.object(own)?;
        let (width, height) = object.size.unwrap_or((0.0, 0.0));
        match member {
            "type" => Ok(Value::Long(match object.kind {
                ObjectKind::Chart => 12,
                _ => 3,
            })),
            "width" => Ok(Value::Single(width)),
            "height" => Ok(Value::Single(height)),
            "haschart" => Ok(Value::Boolean(object.kind == ObjectKind::Chart)),
            "alternativetext" | "title" => Ok(Value::from(object.label.as_str())),
            "range" => Ok(Thing::Range(own.clone()).value()),
            "lockaspectratio" => Ok(Value::Long(-1)),
            "select" => {
                self.choose(own.span());
                Ok(Value::Empty)
            }
            "delete" => {
                self.write(own.span(), "")?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_picture(
        &mut self,
        own: &Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        self.object(own)?;
        let size = |own: &Self| -> Result<i32, Fault> {
            let own = own.number(value)?;
            match (1.0..=1_584.0).contains(&own) {
                true => Ok((own * 20.0).round() as i32),
                false => Err(Fault::ARGUMENT),
            }
        };
        let change = match member {
            "width" => LayoutEdit::ImageWidth(size(self)?),
            "height" => LayoutEdit::ImageHeight(size(self)?),
            // Стороны рисунка всегда меняются вместе.
            "lockaspectratio" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        };
        let edit = self.model().layout_edit(&selection(own.span()), &change);
        self.commit(edit)
    }

    /// Правка общей операцией.
    pub(super) fn edit(&mut self, edit: &Edit) -> Result<(), Fault> {
        let done = self.draft.edit(edit);
        done.map(|_| ())
            .map_err(|error| crate::suite::refused(&error, self.language))
    }
}
