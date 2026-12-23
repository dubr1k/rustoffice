//! Перенос абзацев и объектов из другого документа: стили и списки
//! находятся по имени и виду, рисунки берутся из его файла.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use ro_session::Lane;

use super::build::Build;
use super::content::bytes;
use super::{Compared, ReadResource};
use crate::{
    CommentId, Document, EditError, FieldPart, Fragment, InlineObject, Link, ListMark, NoteKind,
    OBJECT, ObjectKind, Operation, Paragraph, ParagraphId, Position, RevisionMark, TextFormat,
};

/// Сноска, знак которой встанет на это место.
#[derive(Debug, Clone)]
pub(super) struct NewNote {
    pub offset: usize,
    pub kind: NoteKind,
    pub text: String,
    pub format: TextFormat,
}

/// Содержимое абзаца и новые сноски в нём по возрастанию мест.
#[derive(Debug, Clone, Default)]
pub(super) struct Carried {
    pub content: Fragment,
    pub notes: Vec<NewNote>,
}

impl Carried {
    pub fn own(content: Fragment) -> Self {
        Self {
            content,
            notes: Vec::new(),
        }
    }

    /// Продолжает содержимое. Знаки сносок занимают своё место позже, когда
    /// встанут сами сноски.
    pub fn push(&mut self, more: Carried) {
        let before = self.content.len() + self.notes.len() * OBJECT.len_utf8();
        let notes = more.notes.into_iter().map(|note| NewNote {
            offset: before + note.offset,
            ..note
        });
        self.notes.extend(notes);
        self.content.extend(more.content);
    }
}

/// Уже найденные соответствия.
#[derive(Default)]
pub(super) struct Known {
    styles: HashMap<String, Option<String>>,
    lists: HashMap<String, Option<String>>,
    pub comments: HashMap<CommentId, CommentId>,
    pictures: usize,
}

impl Build<'_> {
    /// Фрагмент другого документа с этим исправлением. Без `mark` остаются
    /// исправления, которые в нём уже есть.
    pub fn carry(
        &mut self,
        other: &Document,
        fragment: &Fragment,
        mark: Option<&RevisionMark>,
    ) -> Carried {
        let mut output = Carried::default();
        let mut objects = fragment.objects().iter();
        let mut at = 0;
        for run in fragment.runs() {
            let text = &fragment.text()[at..at + run.len];
            at += run.len;
            let format = self.format(other, &run.format, mark);
            for part in text.split_inclusive(OBJECT) {
                let plain = part.trim_end_matches(OBJECT);
                output.content.push_text(plain, format.clone());
                if plain.len() == part.len() {
                    continue;
                }
                let Some(object) = objects.next() else {
                    continue;
                };
                if let Some(note) = self.note(other, object) {
                    let offset = output.content.len() + output.notes.len() * OBJECT.len_utf8();
                    output.notes.push(NewNote {
                        offset,
                        format: format.clone(),
                        ..note
                    });
                } else if let Some(object) = self.object(object) {
                    output.content.push_object(object, format.clone());
                } else {
                    self.losses.objects += 1;
                }
            }
        }
        output
    }

    fn format(
        &mut self,
        other: &Document,
        format: &TextFormat,
        mark: Option<&RevisionMark>,
    ) -> TextFormat {
        let style = format.style.as_deref();
        let comments = format.comments.iter();
        TextFormat {
            style: style.and_then(|id| self.style(other, id)),
            revision: match mark {
                Some(mark) => Some(mark.clone()),
                None => format.revision.as_ref().map(|mark| self.renamed(mark)),
            },
            comments: comments
                .filter_map(|id| self.known.comments.get(id).copied())
                .collect(),
            bookmarks: Vec::new(),
            control: None,
            // Номер ссылки относится к другому файлу, здесь важен только адрес.
            link: format.link.clone().map(|link| Link {
                origin: None,
                ..link
            }),
            ..format.clone()
        }
    }

    /// Стиль с тем же названием. Без него текст получает обычный вид.
    pub fn style(&mut self, other: &Document, id: &str) -> Option<String> {
        if let Some(known) = self.known.styles.get(id) {
            return known.clone();
        }
        let theirs = other.style(id);
        let found = theirs.and_then(|theirs| {
            let mut own = self.work().styles.iter();
            let name = theirs.name.to_lowercase();
            own.find(|own| own.kind == theirs.kind && own.name.to_lowercase() == name)
        });
        let found = found.map(|own| own.id.clone());
        self.known.styles.insert(id.to_owned(), found.clone());
        found
    }

    /// Такой же список. Если его нет, добавляется определение.
    pub fn list(
        &mut self,
        other: &Document,
        mark: &ListMark,
    ) -> Result<Option<ListMark>, EditError> {
        let found = match self.known.lists.get(&mark.list) {
            Some(known) => known.clone(),
            None => {
                let found = self.add_list(other, &mark.list)?;
                self.known.lists.insert(mark.list.clone(), found.clone());
                found
            }
        };
        let numbering = &self.work().numbering;
        let found = found.filter(|list| numbering.level(list, mark.level).is_some());
        Ok(found.map(|list| ListMark {
            list,
            level: mark.level,
            label: String::new(),
            number: 0,
        }))
    }

    fn add_list(&mut self, other: &Document, id: &str) -> Result<Option<String>, EditError> {
        let Some(theirs) = other.numbering.lists.get(id) else {
            return Ok(None);
        };
        let numbering = &self.work().numbering;
        let is_like = |own: &&String| numbering.lists[*own].levels == theirs.levels;
        let same = numbering
            .lists
            .keys()
            .find(|own| *own == id && is_like(own));
        if let Some(own) = same.or_else(|| numbering.lists.keys().find(is_like)) {
            return Ok(Some(own.clone()));
        }
        let own = numbering.free_id(Lane::HOST);
        let list = crate::List {
            definition: numbering.free_definition(Lane::HOST),
            linked: Vec::new(),
            ..theirs.clone()
        };
        self.run(Operation::PutList(own.clone(), Some(Box::new(list))))?;
        Ok(Some(own))
    }

    /// Новый абзац с оформлением абзаца другого документа.
    pub fn like(
        &mut self,
        other: &Document,
        paragraph: &Paragraph,
    ) -> Result<super::pieces::Source, EditError> {
        let style = paragraph.style.as_deref();
        let style = style.and_then(|id| self.style(other, id));
        let list = match &paragraph.list {
            Some(mark) => self.list(other, mark)?,
            None => None,
        };
        Ok(super::pieces::Source::New {
            style,
            format: paragraph.format.clone(),
            list,
        })
    }

    fn note(&mut self, other: &Document, object: &InlineObject) -> Option<NewNote> {
        // Внутри колонтитула сносок не бывает.
        let kind = NoteKind::of(object).filter(|_| self.is_body())?;
        let note = other.note(kind, &object.label)?;
        Some(NewNote {
            offset: 0,
            kind,
            text: crate::Note::clean(&note.text).ok()?,
            format: TextFormat::default(),
        })
    }

    /// Такой же объект без связей с другим файлом.
    fn object(&mut self, object: &InlineObject) -> Option<InlineObject> {
        match object.kind {
            ObjectKind::PageBreak => Some(InlineObject::new(object.kind, object.label.clone())),
            ObjectKind::Math => Some(InlineObject {
                block: object.block,
                ..InlineObject::math(object.equation.clone()?)
            }),
            ObjectKind::Field => {
                let is_whole = |part: FieldPart| part == FieldPart::Whole;
                match (&object.field, object.number) {
                    (Some(field), _) if is_whole(field.part) => Some(InlineObject::field(
                        field.code.clone(),
                        object.label.clone(),
                    )),
                    (None, Some(number)) => Some(InlineObject {
                        number: Some(number),
                        ..InlineObject::new(object.kind, object.label.clone())
                    }),
                    _ => None,
                }
            }
            ObjectKind::Image => {
                let resource = object.resource.as_deref()?;
                let extension = resource.rsplit_once('.')?.1.to_lowercase();
                if !["png", "jpg", "jpeg"].contains(&extension.as_str()) || object.size.is_none() {
                    return None;
                }
                let data = bytes(object, self.other_resource())?;
                let mut hash = DefaultHasher::new();
                data.hash(&mut hash);
                self.known.pictures += 1;
                let (key, number) = (hash.finish(), self.known.pictures);
                Some(InlineObject {
                    size: object.size,
                    look: object.look,
                    image_data: Some(data.into()),
                    resource: Some(format!("word/media/ro-{key:x}-c{number}.{extension}")),
                    ..InlineObject::new(object.kind, object.label.clone())
                })
            }
            _ => None,
        }
    }

    pub fn add_note(&mut self, id: ParagraphId, note: NewNote) -> Result<(), EditError> {
        let at = Position::new(id, note.offset);
        let edit = self.work().insert_note(at, note.kind, &note.text)?;
        for operation in edit.operations {
            let operation = match operation {
                Operation::InsertNote(mut content) => {
                    content.mark = content.mark.restyle(|format| {
                        format.revision.clone_from(&note.format.revision);
                        format.comments.clone_from(&note.format.comments);
                    });
                    Operation::InsertNote(content)
                }
                other => other,
            };
            self.run(operation)?;
        }
        Ok(())
    }

    fn other_resource(&self) -> ReadResource<'_> {
        let Compared { resource, .. } = self.other;
        resource
    }
}
