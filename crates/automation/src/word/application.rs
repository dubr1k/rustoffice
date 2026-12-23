//! Программа, документ и окно.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_commands::{Edit, Restriction};
use ro_i18n::Phrase;
use ro_writer::properties::Property;
use ro_writer::{Document, NoteKind, ProtectionMode};

use super::Word;
use super::place::{between, linear, whole as all};
use super::thing::Thing;
use crate::given::{arranged, given as present, needed, nothing, text, whole};
use crate::properties;

const FILES: Phrase = Phrase::new(
    "макрос не открывает, не создаёт и не сохраняет файлы. Сохраните документ сами после его работы",
    "a macro does not open, create or save files. Save the document yourself after it finishes",
);
const SYSTEM: Phrase = Phrase::new(
    "макрос не может управлять программой: запускать по времени, менять клавиши и закрывать окно",
    "a macro cannot control the program: run on a schedule, change keys or close the window",
);

/// Настройки, которые макрос меняет и возвращает. На документ они не влияют.
fn switch(member: &str) -> Option<Value> {
    Some(match member {
        "screenupdating"
        | "displaystatusbar"
        | "visible"
        | "pagination"
        | "replaceselection"
        | "autoformatasyoutypereplacequotes"
        | "checkspellingasyoutype"
        | "checkgrammarasyoutype" => Value::Boolean(true),
        "displayalerts" => Value::Long(-1),
        "statusbar" | "caption" => Value::from(""),
        "windowstate" => Value::Long(0),
        _ => return None,
    })
}

/// Слова текста: отрезки между пробелами, как считает Word.
fn words(document: &Document) -> usize {
    let own = document.paragraphs().iter();
    own.map(|own| own.current_text().split_whitespace().count())
        .sum()
}

impl Word {
    pub(super) fn of_application(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "application" | "parent" => Ok(Thing::Application.value()),
            "" | "name" => Ok(Value::from("Microsoft Word")),
            "version" => Ok(Value::from("16.0")),
            "build" => Ok(Value::from("16.0")),
            // Имя пользователя и сведения о компьютере макросу не сообщаются.
            "username" | "userinitials" | "path" => Ok(Value::from("")),
            "pathseparator" => Ok(Value::from("/")),
            "activedocument" | "thisdocument" => Ok(Thing::Document.value()),
            "documents" => match given.is_empty() {
                true => Ok(Thing::Documents.value()),
                false => self.of_documents("item", given),
            },
            "activewindow" | "windows" => Ok(Thing::Window.value()),
            "selection" => {
                nothing(given)?;
                Ok(self.selection_value())
            }
            "options" => Ok(Thing::Options.value()),
            "centimeterstopoints"
            | "inchestopoints"
            | "millimeterstopoints"
            | "linestopoints"
            | "picastopoints"
            | "pointstocentimeters"
            | "pointstoinches"
            | "pointstomillimeters" => {
                let [own] = arranged(given, ["value"])?;
                let own = self.number(needed(present(&own))?)?;
                Ok(Value::Single(match member {
                    "centimeterstopoints" => own * 72.0 / 2.54,
                    "millimeterstopoints" => own * 72.0 / 25.4,
                    "inchestopoints" => own * 72.0,
                    "linestopoints" | "picastopoints" => own * 12.0,
                    "pointstocentimeters" => own * 2.54 / 72.0,
                    "pointstomillimeters" => own * 25.4 / 72.0,
                    _ => own / 72.0,
                } as f32))
            }
            "screenrefresh" | "screenrefreshex" => Ok(Value::Empty),
            "quit" | "ontime" | "keybindings" | "dialogs" | "filedialog" | "vbe"
            | "commandbars" | "addins" | "templates" | "normaltemplate" | "tasks"
            | "mailmessage" => Err(self.unsupported(SYSTEM)),
            _ => match switch(member) {
                Some(value) => Ok(self.switches.get(member).unwrap_or(value)),
                None => Err(Fault::MEMBER.about(member)),
            },
        }
    }

    pub(super) fn set_application(&mut self, member: &str, value: Value) -> Result<(), Fault> {
        if switch(member).is_none() {
            return Err(Fault::MEMBER.about(member));
        }
        self.switches.set(member, value);
        Ok(())
    }

    /// Настройки программы макрос меняет только для себя.
    pub(super) fn of_options(&mut self, member: &str) -> Result<Value, Fault> {
        let known = self.switches.get(&format!("options.{member}"));
        Ok(known.unwrap_or(Value::Boolean(false)))
    }

    pub(super) fn set_options(&mut self, member: &str, value: Value) {
        self.switches.set(&format!("options.{member}"), value);
    }

    pub(super) fn of_documents(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(1)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let is_own = match needed(present(&index))? {
                    Value::Text(own) => own.to_lowercase() == self.name.to_lowercase(),
                    own => own.whole()? == 1,
                };
                match is_own {
                    true => Ok(Thing::Document.value()),
                    false => Err(Fault::SUBSCRIPT),
                }
            }
            "add" | "open" | "close" | "save" => Err(self.unsupported(FILES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_document(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let model = self.model();
        match member {
            "" | "name" | "fullname" => Ok(Value::from(self.name.as_str())),
            // Где лежит файл, макросу знать не нужно.
            "path" => Ok(Value::from("")),
            "application" | "parent" => Ok(Thing::Application.value()),
            "content" => {
                nothing(given)?;
                let own = all(model);
                Ok(self.shown(own))
            }
            "range" => {
                let [start, end] = arranged(given, ["start", "end"])?;
                let everything = all(model);
                let size = super::place::linear_end(model, everything);
                let start = whole(&start)?.unwrap_or(0);
                let end = whole(&end)?.unwrap_or(size as i64);
                let limit = |own: i64| usize::try_from(own).ok().filter(|own| *own <= size);
                let (Some(start), Some(end)) = (limit(start), limit(end)) else {
                    return Err(Fault::ARGUMENT);
                };
                let own = between(model, start, end);
                Ok(self.shown(own))
            }
            "styles" => match given.is_empty() {
                true => Ok(Thing::Styles.value()),
                false => self.of_styles("item", given),
            },
            "sections" => match given.is_empty() {
                true => Ok(Thing::Sections.value()),
                false => self.of_sections("item", given),
            },
            "pagesetup" => {
                let first = model.paragraphs().first();
                let end = first.and_then(|own| model.section_end(own.id));
                Ok(Thing::Page(end).value())
            }
            "paragraphs" | "words" | "characters" | "sentences" | "tables" | "fields"
            | "hyperlinks" | "revisions" | "inlineshapes" | "bookmarks" | "comments"
            | "footnotes" | "endnotes" => {
                let own = all(model);
                let own = self.keep(own);
                if member == "bookmarks" && given.is_empty() {
                    return Ok(Thing::Bookmarks(None).value());
                }
                self.of_range(&own, member, given)
            }
            "activewindow" | "windows" => Ok(Thing::Window.value()),
            "saved" => Ok(Value::Boolean(!self.draft.is_changed())),
            "readonly" => Ok(Value::Boolean(false)),
            "hasvbproject" => Ok(Value::Boolean(true)),
            "codename" => Ok(Value::from("ThisDocument")),
            "activate" | "repaginate" => {
                nothing(given)?;
                Ok(Value::Empty)
            }
            "trackrevisions" => Ok(Value::Boolean(model.tracks_changes)),
            "showrevisions" | "printrevisions" => Ok(Value::Boolean(true)),
            "acceptallrevisions" | "rejectallrevisions" => {
                nothing(given)?;
                let own = all(model);
                let own = self.keep(own);
                let member = if member.starts_with("accept") {
                    "acceptall"
                } else {
                    "rejectall"
                };
                self.of_revisions(&own, member, &[])
            }
            "deleteallcomments" => {
                nothing(given)?;
                let edit = model.remove_comments();
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "protectiontype" => Ok(Value::Long(
                match model.protection.as_ref().map(|own| own.mode) {
                    None => -1,
                    Some(ProtectionMode::TrackedChanges) => 0,
                    Some(ProtectionMode::Comments) => 1,
                    Some(ProtectionMode::Forms) => 2,
                    Some(ProtectionMode::ReadOnly) => 3,
                },
            )),
            "protect" => {
                let [mode, _, password, ..] = arranged(
                    given,
                    ["type", "noreset", "password", "useirm", "enforcestylelock"],
                )?;
                let mode = match needed(whole(&mode)?)? {
                    0 => Restriction::TrackedChanges,
                    1 => Restriction::Comments,
                    2 => Restriction::Forms,
                    3 => Restriction::ReadOnly,
                    _ => return Err(Fault::ARGUMENT),
                };
                let password = text(&password, self.locale())?;
                self.edit(&Edit::Protect { mode, password })?;
                Ok(Value::Empty)
            }
            "unprotect" => {
                let [password] = arranged(given, ["password"])?;
                let password = text(&password, self.locale())?;
                self.edit(&Edit::Unprotect { password })?;
                Ok(Value::Empty)
            }
            "computestatistics" => {
                let [kind, _] = arranged(given, ["statistic", "includefootnotesandendnotes"])?;
                self.statistics(needed(whole(&kind)?)?)
            }
            "builtindocumentproperties" => match given.is_empty() {
                true => Ok(Thing::Properties.value()),
                false => self.of_properties("item", given),
            },
            "tablesofcontents" => Err(self.unsupported(Phrase::new(
                "оглавление обновляет Fields.Update",
                "use Fields.Update to refresh a table of contents",
            ))),
            "undo" | "redo" | "undoclear" => Err(self.unsupported(Phrase::new(
                "макрос не управляет историей: все его правки отменяются одним шагом",
                "a macro does not control the history: all its edits are undone in one step",
            ))),
            "goto" => {
                let own = all(model);
                let own = self.keep(own);
                self.of_range(&own, "goto", given)
            }
            "select" => {
                nothing(given)?;
                let own = all(model);
                self.choose(own);
                Ok(Value::Empty)
            }
            "variables"
            | "customdocumentproperties"
            | "shapes"
            | "contentcontrols"
            | "formfields"
            | "mailmerge"
            | "attachedtemplate"
            | "customxmlparts" => Err(self.unsupported(Phrase::new(
                "эта часть документа макросу пока недоступна",
                "this part of the document is not available to macros yet",
            ))),
            "save"
            | "saveas"
            | "saveas2"
            | "close"
            | "exportasfixedformat"
            | "printout"
            | "printpreview"
            | "sendmail"
            | "followhyperlink"
            | "merge"
            | "compare" => Err(self.unsupported(FILES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_document(&mut self, member: &str, value: &Value) -> Result<(), Fault> {
        match member {
            // Признак сохранения принадлежит окну: молча сбросить его нельзя.
            "saved"
            | "showrevisions"
            | "printrevisions"
            | "showspellingerrors"
            | "showgrammaticalerrors"
            | "updatestylesonopen"
            | "autohyphenation" => Ok(()),
            "trackrevisions" => {
                let edit = Edit::TrackChanges {
                    enabled: self.truth(value)?,
                    author: None,
                };
                self.edit(&edit)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn statistics(&self, kind: i64) -> Result<Value, Fault> {
        let model = self.model();
        let texts = || model.paragraphs().iter().map(|own| own.current_text());
        Ok(Value::count(match kind {
            0 => words(model),
            2 => {
                let pages = model.surroundings.pages.and_then(|own| (own.0)(model));
                let pages = pages.ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "вёрстка документа сейчас недоступна",
                        "the document layout is not available now",
                    ))
                })?;
                pages.total as usize
            }
            3 => texts()
                .map(|own| own.chars().filter(|own| !own.is_whitespace()).count())
                .sum(),
            // Word считает только непустые абзацы.
            4 => texts().filter(|own| !own.trim().is_empty()).count(),
            5 => texts().map(|own| own.chars().count()).sum(),
            _ => {
                return Err(self.unsupported(Phrase::new(
                    "число строк зависит от вёрстки и макросу недоступно",
                    "the number of lines depends on the layout and is not available to macros",
                )));
            }
        }))
    }

    pub(super) fn of_properties(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = properties::find(needed(present(&index))?)?;
                Ok(Thing::Property(own).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_property(&mut self, own: Property, member: &str) -> Result<Value, Fault> {
        match member {
            "" | "value" => Ok(Value::from(self.model().properties.get(own))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_property(
        &mut self,
        own: Property,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if !matches!(member, "" | "value") {
            return Err(Fault::MEMBER.about(member));
        }
        let edit = properties::edit(own, self.text(value)?);
        self.edit(&Edit::SetProperties(edit))
    }

    pub(super) fn of_window(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "" | "item" | "view" | "activepane" | "panes" | "zoom" => Ok(Thing::Window.value()),
            "count" => Ok(Value::Long(1)),
            "document" => Ok(Thing::Document.value()),
            "selection" => {
                nothing(given)?;
                Ok(self.selection_value())
            }
            "activate" | "smallscroll" | "largescroll" | "pagescroll" | "scrollintoview"
            | "setfocus" => Ok(Value::Empty),
            "type" | "seekview" | "splitspecial" | "percentage" | "showall" | "caption"
            | "displayrulers" | "windowstate" | "tablegridlines" | "showfieldcodes"
            | "showhiddentext" | "pagefit" => {
                Ok(self.switches.get(member).unwrap_or(Value::Long(0)))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_window(&mut self, member: &str, value: Value) -> Result<(), Fault> {
        match member {
            // Колонтитул открывает объект HeaderFooter, а не вид окна.
            "seekview" if value.whole()? != 0 => Err(self.unsupported(Phrase::new(
                "колонтитулы меняются через Sections(…).Headers(…).Range",
                "change headers and footers with Sections(…).Headers(…).Range",
            ))),
            "type" | "seekview" | "splitspecial" | "percentage" | "showall" | "caption"
            | "displayrulers" | "windowstate" | "tablegridlines" | "showfieldcodes"
            | "showhiddentext" | "pagefit" => {
                self.switches.set(member, value);
                Ok(())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_notes(
        &mut self,
        kind: NoteKind,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let model = self.model();
        let own = || model.notes.iter().filter(|own| own.kind == kind);
        match member {
            "count" => Ok(Value::count(own().count())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = crate::given::place(needed(present(&index))?, own().count())?;
                let id = own().nth(index).ok_or(Fault::SUBSCRIPT)?.id.clone();
                Ok(Thing::Note(kind, id).value())
            }
            "add" => {
                let [at, _, text] = arranged(given, ["range", "reference", "text"])?;
                let text = match present(&text) {
                    Some(text) => self.text(text)?,
                    None => String::new(),
                };
                let at = self.place_of(needed(present(&at))?)?.span();
                let edit = self.model().insert_note(at.end, kind, &text);
                self.upset(|own| own.commit(edit))?;
                let last = self.model().notes.iter().rfind(|own| own.kind == kind);
                let id = last.ok_or(Fault::OBJECT)?.id.clone();
                Ok(Thing::Note(kind, id).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_note(
        &mut self,
        (kind, id): (NoteKind, &str),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let model = self.model();
        let own = model.note(kind, id).ok_or_else(|| self.gone())?;
        match member {
            // Текст сноски стоит отдельно от документа, поэтому диапазон с ним —
            // сама сноска.
            "range" => Ok(Thing::Note(kind, id.to_owned()).value()),
            "" | "text" => Ok(Value::from(own.text.replace('\n', "\r").as_str())),
            "index" => {
                let mut all = model.notes.iter().filter(|own| own.kind == kind);
                Ok(Value::count(
                    all.position(|own| own.id == id).map_or(0, |at| at + 1),
                ))
            }
            "reference" => {
                let at = model.note_marks(kind, id).first().copied();
                let at = at.ok_or_else(|| self.gone())?;
                let from = linear(model, at);
                let span = between(model, from, from + 1);
                Ok(self.shown(span))
            }
            "delete" => {
                let edit = model.remove_note(kind, id);
                self.upset(|own| own.commit(edit))?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_note(
        &mut self,
        (kind, id): (NoteKind, &str),
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "" | "text" | "range" => {
                let text = self.text(value)?.replace("\r\n", "\n").replace('\r', "\n");
                let edit = self.model().set_note(kind, id, &text);
                self.commit(edit)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}
