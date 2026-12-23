//! Служебные группы: что они значат в начале и что оставляют в конце.

use ro_i18n::Phrase;
use ro_manuscript::{Comment, Flow, NoteKind, Piece, date};
use ro_properties::Property;

use super::Reader;
use super::state::{Band, Closing, Dest};

const OBJECTS: Phrase = Phrase::new(
    "Вложенные объекты не перенесены, остался их вид",
    "Embedded objects were not carried over, only their look was kept",
);
const SHAPES: Phrase = Phrase::new(
    "От фигур остались текст и рисунки",
    "Only the text and pictures of shapes were kept",
);
const MATH: Phrase = Phrase::new(
    "Уравнения прочитаны обычным текстом",
    "Equations were read as plain text",
);

impl Reader {
    /// Меняет назначение группы. `false` — слово не начинает группу.
    pub(super) fn destination(&mut self, word: &str, value: Option<i32>) -> bool {
        // Свойства формул устроены одинаково: `mfPr`, `mctrlPr`.
        if word.starts_with('m') && word.ends_with("Pr") {
            self.state.dest = Dest::Skip;
            return true;
        }
        if self.state.is_info && self.info(word) {
            return true;
        }
        match word {
            "fonttbl" => self.state.dest = Dest::Fonts,
            "colortbl" => self.state.dest = Dest::Colors,
            "revtbl" => self.state.dest = Dest::Authors,
            "stylesheet" => {
                self.state.dest = Dest::Quiet;
                self.state.is_sheet = true;
            }
            "listtable" | "listoverridetable" | "shpinst" | "shpgrp" | "sp" | "sv"
            | "nesttableprops" | "background" => {
                self.state.is_nested = word == "nesttableprops";
                if word != "nesttableprops" {
                    self.state.dest = Dest::Quiet;
                }
            }
            "list" if self.state.dest == Dest::Quiet => {
                self.lists.open();
                self.closing(Closing::List);
            }
            "listlevel" => {
                self.lists.open_level();
                self.state.look = Default::default();
                self.state.text = Default::default();
                self.closing(Closing::Level);
            }
            "leveltext" => {
                self.capture(Closing::LevelText);
                self.state.dest = Dest::LevelText;
            }
            "listoverride" => {
                self.lists.open_override();
                self.closing(Closing::Override);
            }
            "info" => {
                self.state.dest = Dest::Quiet;
                self.state.is_info = true;
            }
            "userprops" => self.state.dest = Dest::Quiet,
            "propname" => self.capture(Closing::CustomName),
            "staticval" => self.capture(Closing::CustomValue),
            "field" => {
                self.flow().line.begin();
                self.closing(Closing::Field);
            }
            "fldinst" => {
                self.state.dest = Dest::Code;
                self.closing(Closing::Code);
            }
            "fldrslt" | "result" | "shppict" | "mmath" | "moMath" | "moMathPara" => {
                self.state.dest = Dest::Body;
                if word == "mmath" {
                    self.notice(MATH);
                }
            }
            "object" => {
                self.state.dest = Dest::Quiet;
                self.notice(OBJECTS);
            }
            "footnote" => self.enter(Closing::Note(NoteKind::Footnote)),
            // Слово стоит первым внутри сноски и делает её концевой.
            "ftnalt" => self.closing(Closing::Note(NoteKind::Endnote)),
            "header" | "headerr" => self.enter(Closing::Band(Band::Every, true)),
            "headerf" => self.enter(Closing::Band(Band::First, true)),
            "headerl" => self.enter(Closing::Band(Band::Even, true)),
            "footer" | "footerr" => self.enter(Closing::Band(Band::Every, false)),
            "footerf" => self.enter(Closing::Band(Band::First, false)),
            "footerl" => self.enter(Closing::Band(Band::Even, false)),
            "annotation" => self.enter(Closing::Remark),
            "shp" => {
                self.state.dest = Dest::Quiet;
                self.shape = Some(Default::default());
                self.closing(Closing::Shape);
            }
            "shptxt" => self.enter(Closing::Aside),
            "sn" => self.capture(Closing::ShapeProperty),
            "bkmkstart" => self.capture(Closing::BookmarkStart),
            "bkmkend" => self.capture(Closing::BookmarkEnd),
            "atrfstart" => self.capture(Closing::RangeStart),
            "atrfend" => self.capture(Closing::RangeEnd),
            "atnid" => self.capture(Closing::Initials),
            "atnauthor" => self.capture(Closing::Author),
            "atnref" => self.capture(Closing::RemarkName),
            "atndate" => self.capture(Closing::RemarkDate),
            "pict" => {
                self.picture = Default::default();
                self.state.dest = Dest::Picture;
                self.closing(Closing::Picture);
            }
            "pn" => {
                self.state.dest = Dest::Quiet;
                self.closing(Closing::Bullet(false));
            }
            "pntext" | "listtext" | "nonshppict" | "nonesttables" | "shprslt" | "panose"
            | "falt" | "mmathPict" | "private" | "xe" | "tc" | "tcn" | "ftnsep" | "ftnsepc"
            | "ftncn" | "aftnsep" | "aftnsepc" | "aftncn" | "template" | "objdata"
            | "levelnumbers" | "listname" | "picprop" | "pntxta" | "pntxtb" | "fontemb"
            | "atnicn" | "atntime" | "atnparent" => self.state.dest = Dest::Skip,
            _ => return self.style_group(word, value),
        }
        true
    }

    /// Сведения о документе.
    fn info(&mut self, word: &str) -> bool {
        let property = match word {
            "title" => Property::Title,
            "subject" => Property::Subject,
            "author" => Property::Author,
            "keywords" => Property::Keywords,
            "doccomm" => Property::Description,
            "category" => Property::Category,
            "manager" => Property::Manager,
            "company" => Property::Company,
            "operator" => Property::LastAuthor,
            "creatim" => {
                self.sheet.created = [0; 5];
                self.closing(Closing::Created);
                return true;
            }
            _ => return false,
        };
        self.capture(Closing::Info(property));
        true
    }

    pub(super) fn closing(&mut self, closing: Closing) {
        if let Some(group) = self.groups.last_mut() {
            group.closing = Some(closing);
        }
    }

    pub(super) fn capture(&mut self, closing: Closing) {
        self.closing(closing);
        self.captures.push(String::new());
        self.state.dest = Dest::Capture;
    }

    /// Начинает отдельный текст: сноску, колонтитул, примечание, надпись.
    fn enter(&mut self, closing: Closing) {
        if self.flows.len() >= ro_manuscript::MAX_DEPTH {
            self.state.dest = Dest::Skip;
            return;
        }
        self.closing(closing);
        self.flows.push(Flow::default());
        self.state.dest = Dest::Body;
        self.state.is_table = false;
        self.state.level = 1;
    }

    /// Закрывает группу и выполняет отложенное действие.
    pub(super) fn close(&mut self) {
        let Some(group) = self.groups.pop() else {
            return;
        };
        let inner = std::mem::replace(&mut self.state, group.state);
        let Some(closing) = group.closing else {
            return;
        };
        let captured = match closing {
            Closing::LevelText
            | Closing::Info(_)
            | Closing::BookmarkStart
            | Closing::BookmarkEnd
            | Closing::RangeStart
            | Closing::RangeEnd
            | Closing::Initials
            | Closing::Author
            | Closing::RemarkName
            | Closing::RemarkDate
            | Closing::ShapeProperty
            | Closing::CustomName
            | Closing::CustomValue
            | Closing::Style => self.captures.pop().unwrap_or_default(),
            _ => String::new(),
        };
        let text = captured.trim();
        match closing {
            Closing::Style => self.finish_style(&inner, text),
            Closing::LevelText => self.lists.level_text(&captured),
            Closing::Level => {
                let font = inner.font.and_then(|font| self.sheet.fonts.get(&font));
                let is_symbol = font.is_some_and(|font| font.is_symbol);
                self.lists.close_level(&inner, is_symbol);
            }
            Closing::List => self.lists.close(),
            Closing::Override => self.lists.close_override(),
            Closing::Info(property) => self.manuscript.properties.set(property, text),
            Closing::Created => {
                let [year, month, day, hour, minute] = self.sheet.created;
                if year > 0 {
                    self.manuscript.properties.created =
                        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:00Z");
                }
            }
            Closing::Code => self.flow().line.separate(),
            Closing::Field => self.flow().line.end(),
            Closing::Note(kind) => {
                let mut blocks = self.leave(&inner);
                ro_manuscript::drop_leading_space(&mut blocks);
                let index = self.manuscript.notes.len();
                self.manuscript
                    .notes
                    .push(ro_manuscript::Note { kind, blocks });
                let look = self.state.text.clone();
                self.flow().line.piece(Piece::Note(index, look));
            }
            Closing::Band(band, is_header) => {
                let blocks = self.leave(&inner);
                let bands = match is_header {
                    true => &mut self.section.headers,
                    false => &mut self.section.footers,
                };
                let place = match band {
                    Band::Every => &mut bands.every,
                    Band::First => &mut bands.first,
                    Band::Even => &mut bands.even,
                };
                *place = Some(blocks);
            }
            Closing::Aside => {
                let blocks = self.leave(&inner);
                self.flow().aside.extend(blocks);
            }
            Closing::Remark => self.finish_remark(&inner),
            Closing::RangeStart => {
                let index = self.manuscript.comments.len();
                self.manuscript.comments.push(Comment::default());
                self.remarks.insert(text.to_owned(), index);
                self.flow().line.piece(Piece::CommentStart(index));
            }
            Closing::RangeEnd => {
                if let Some(index) = self.remarks.get(text).copied() {
                    self.flow().line.piece(Piece::CommentEnd(index));
                }
            }
            Closing::Initials => self.remark.initials = text.to_owned(),
            Closing::Author => self.remark.author = text.to_owned(),
            Closing::RemarkName => self.remark_name = text.to_owned(),
            Closing::RemarkDate => {
                let packed = text.parse::<i64>().unwrap_or_default();
                self.remark.date = date::from_packed(packed as u32);
            }
            Closing::BookmarkStart => {
                let name = text.to_owned();
                self.flow().line.piece(Piece::BookmarkStart(name));
            }
            Closing::BookmarkEnd => {
                let name = text.to_owned();
                self.flow().line.piece(Piece::BookmarkEnd(name));
            }
            Closing::Picture => self.finish_picture(),
            Closing::CustomName => self.custom_name = text.to_owned(),
            Closing::CustomValue => {
                let name = std::mem::take(&mut self.custom_name);
                self.manuscript.properties.add_custom(&name, text);
            }
            Closing::ShapeProperty => {
                if let Some(shape) = &mut self.shape {
                    shape.property = text.to_owned();
                }
            }
            Closing::Shape => {
                let shape = self.shape.take();
                if !shape.is_some_and(|shape| shape.has_picture) {
                    self.notice(SHAPES);
                }
            }
            Closing::Bullet(is_numbered) => {
                let list = self.lists.simple(is_numbered);
                self.state.look.list = Some((list, 0));
            }
        }
    }

    fn finish_remark(&mut self, inner: &super::State) {
        let blocks = self.leave(inner);
        let mut remark = std::mem::take(&mut self.remark);
        remark.blocks = blocks;
        let name = std::mem::take(&mut self.remark_name);
        if let Some(index) = self.remarks.remove(&name) {
            self.manuscript.comments[index] = remark;
            return;
        }
        // Примечание без начала и конца относится к точке в тексте.
        let index = self.manuscript.comments.len();
        self.manuscript.comments.push(remark);
        let line = &mut self.flow().line;
        line.piece(Piece::CommentStart(index));
        line.piece(Piece::CommentEnd(index));
    }
}
