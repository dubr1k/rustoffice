//! Страницы LaTeX: исходник собирается в документ Writer и дальше проходит его
//! вёрстку и его форматы. Команды из исходника не выполняются.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ro_documents::{OpenDocument, OpenOptions, zoned_stamp};
use ro_i18n::{Language, Localize, tr};
use ro_latex::{Absent, Shelf};
use ro_latex_files::{Desk, Folder, load, place};
use ro_latex_manuscript::{Composed, Contents, DrawnPage, Options, Supply, compose};
use ro_manuscript::{Block, Piece};
use ro_render_pdf::Renderer;
use ro_tasks::Cancel;
use ro_writer::{ContentsKind, Document, ParagraphId, Position, Selection};

use crate::{ExportError, Exported, Format, Order, Outcome, Progress, Source, export, surround};

/// Рисунок больше этого в документ не ставится.
const MAX_PICTURE: u64 = 64 << 20;
/// На сколько абзацев вперёд ищется пара: Word добавляет пустые между
/// таблицами.
const NEAR: usize = 12;
/// Точек на дюйм в рисунке из PDF.
const DENSITY: f32 = 200.0;
const MAX_SIDE: f32 = 6000.0;

/// Можно ли читать файл рядом с документом.
pub type Allows = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// Файлы проекта LaTeX. По умолчанию читается только сам документ.
#[derive(Clone, Default)]
pub struct Papers {
    /// Текст открытых файлов по их настоящим путям.
    pub open: HashMap<PathBuf, String>,
    pub allows: Option<Allows>,
    /// Сдвиг местного времени для `\today`.
    pub offset_minutes: i32,
}

/// Место в файле проекта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// Номер в [`Typeset::files`].
    pub file: usize,
    /// Байт от начала файла.
    pub at: usize,
}

/// Что при сборке осталось без внимания.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    pub text: String,
    pub origin: Origin,
    /// Номер строки с единицы.
    pub line: usize,
}

/// Собранный документ.
#[derive(Clone)]
pub struct Typeset {
    pub document: OpenDocument,
    pub remarks: Vec<Remark>,
    /// Прочитанные файлы. Первый — главный.
    pub files: Vec<PathBuf>,
    /// Откуда взяты абзацы, по порядку. Есть не у всех.
    pub origins: Vec<(ParagraphId, Origin)>,
}

struct Shop<'a> {
    folder: Option<Folder<'a>>,
    /// Имя и текст файла, которого ещё нет на диске.
    own: (&'a str, &'a str),
}

impl Shelf for Shop<'_> {
    fn read(&self, path: &str) -> Result<String, Absent> {
        match &self.folder {
            Some(folder) => folder.read(path),
            None if path == self.own.0 => Ok(self.own.1.to_owned()),
            None => Err(Absent::NotFound),
        }
    }

    fn has(&self, path: &str) -> bool {
        self.folder.as_ref().is_some_and(|folder| folder.has(path))
    }
}

impl Supply for Shop<'_> {
    fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.folder.as_ref()?.bytes(path, MAX_PICTURE).ok()
    }

    fn page(&self, data: &[u8]) -> Option<DrawnPage> {
        let renderer = Renderer::open(Arc::from(data)).ok()?;
        let (width, height) = renderer.size(0).ok()?;
        // Точек хватает для печати, а большой чертёж не займёт всю память.
        let scale = (DENSITY / 72.0).min(MAX_SIDE / width.max(height).max(1.0));
        let image = renderer.page(0, scale).ok()?;
        let points = |own: f32| f64::from(own) * 72.27 / 72.0;
        Some(DrawnPage {
            data: crate::picture::png(&image).ok()?,
            width: points(width),
            height: points(height),
        })
    }
}

/// Собирает проект, к которому относится документ.
pub fn typeset(source: &Source, language: Language) -> Result<Typeset, ExportError> {
    let OpenDocument::Latex(opened) = &source.document else {
        return Err(ExportError::Empty);
    };
    let text = opened.session.model().text();
    let papers = &source.papers;
    let mut open = papers.open.clone();
    if let Some(path) = &source.path {
        open.insert(path.clone(), text.to_owned());
    }
    let own = |path: &Path| source.path.as_deref() == Some(path);
    let allows = |path: &Path| own(path) || papers.allows.as_ref().is_some_and(|own| own(path));
    let desk = Desk {
        open: &open,
        allows: &allows,
    };
    let main = match &source.path {
        Some(path) => load(path, &desk).map_err(ExportError::Papers)?.main,
        None => PathBuf::from("document.tex"),
    };
    let name = main.file_name().unwrap_or_default().to_string_lossy();
    let shop = Shop {
        folder: source.path.as_ref().map(|_| Folder::new(&main, &desk)),
        own: (&name, text),
    };
    let options = Options {
        today: today(papers.offset_minutes),
    };
    let composed = compose(&name, &shop, &options).map_err(ExportError::Papers)?;
    let files = composed.files.iter().map(|path| place(&main, path));
    let files: Vec<PathBuf> = files.map(Option::unwrap_or_default).collect();
    let remarks = remarks(&composed, &shop, language);
    let bytes = ro_manuscript_docx::write(&composed.manuscript, &Default::default());
    let bytes = bytes.map_err(ExportError::Package)?;
    let document = OpenDocument::open(bytes, &OpenOptions::default());
    let mut document = document.map_err(ExportError::Document)?;
    let offset = papers.offset_minutes;
    // Пока номера страниц не нужны: вёрстка дороже всего остального.
    surround(&mut document, &source.title, language, offset);
    let origins = finish(&mut document, &composed)?;
    Ok(Typeset {
        document,
        remarks,
        files,
        origins,
    })
}

fn today(offset_minutes: i32) -> (i32, u8, u8) {
    let stamp = zoned_stamp(offset_minutes);
    let mut parts = stamp.get(..10).unwrap_or_default().split('-');
    let year = parts.next().and_then(|own| own.parse().ok());
    let mut part = || parts.next().and_then(|own| own.parse().ok()).unwrap_or(1);
    (year.unwrap_or(2000), part(), part())
}

fn remarks(composed: &Composed, shop: &Shop<'_>, language: Language) -> Vec<Remark> {
    let mut texts: HashMap<usize, String> = HashMap::new();
    let notices = composed.notices.iter().map(|notice| {
        let origin = origin(notice.place);
        let text = texts.entry(origin.file).or_insert_with(|| {
            let path = composed.files.get(origin.file);
            path.and_then(|path| shop.read(path).ok())
                .unwrap_or_default()
        });
        let before = text.as_bytes().iter().take(origin.at);
        let line = before.filter(|byte| **byte == b'\n').count() + 1;
        Remark {
            text: notice.kind.localize(language),
            origin,
            line,
        }
    });
    notices.collect()
}

fn origin(place: ro_latex_manuscript::Place) -> Origin {
    Origin {
        file: usize::try_from(place.file).unwrap_or(usize::MAX),
        at: usize::try_from(place.at).unwrap_or(usize::MAX),
    }
}

/// Ставит оглавления, считает поля и находит, откуда взят каждый абзац.
fn finish(
    document: &mut OpenDocument,
    composed: &Composed,
) -> Result<Vec<(ParagraphId, Origin)>, ExportError> {
    let OpenDocument::Writer(opened) = document else {
        return Ok(Vec::new());
    };
    let session = &mut opened.session;
    let mut all = Vec::new();
    // С какого абзаца начинается каждый блок документа.
    let mut starts = Vec::new();
    for block in &composed.manuscript.blocks {
        starts.push(all.len());
        collect(std::slice::from_ref(block), &mut all);
    }
    let pairs = pairs(&all, session.model());
    let mut origins = Vec::new();
    for (index, id) in pairs.iter().enumerate() {
        let place = all[index].origin.and_then(|own| {
            let own = usize::try_from(own).ok()?;
            composed.places.get(own)
        });
        if let (Some(id), Some(place)) = (id, place) {
            origins.push((*id, origin(*place)));
        }
    }
    let pages = session.model().surroundings.pages;
    session.brief(|document| document.surroundings.pages = None);
    for (block, kind) in &composed.contents {
        let id = starts.get(*block).and_then(|start| pairs.get(*start));
        let Some(Some(id)) = id else { continue };
        let caret = Selection::caret(Position {
            paragraph: *id,
            offset: 0,
        });
        let kind = match kind {
            Contents::Headings(level) => ContentsKind::Headings(*level),
            Contents::Captions(label) => ContentsKind::Captions(label.clone()),
        };
        let edit = session.model().insert_contents_lines(&caret, &kind);
        let done = edit.and_then(|edit| session.commit(edit));
        done.map_err(ExportError::Writer)?;
    }
    session.brief(|document| document.surroundings.pages = pages);
    if session.model().has_fields() {
        let edit = session.model().refresh_fields();
        let edit = edit.map_err(ExportError::Writer)?;
        session.commit(edit).map_err(ExportError::Writer)?;
    }
    Ok(origins)
}

fn collect<'a>(blocks: &'a [Block], output: &mut Vec<&'a ro_manuscript::Paragraph>) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => output.push(paragraph),
            Block::Table(table) => {
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    collect(&cell.blocks, output);
                }
            }
        }
    }
}

/// Абзацы готового документа для абзацев сборки: тексты у них одинаковы, но в
/// файле между ними бывают и другие.
fn pairs(all: &[&ro_manuscript::Paragraph], document: &Document) -> Vec<Option<ParagraphId>> {
    let clean = |text: &str| -> String {
        let known = |symbol: &char| *symbol != ro_writer::OBJECT && !symbol.is_whitespace();
        text.chars().filter(known).collect()
    };
    let own: Vec<(ParagraphId, String)> = document
        .paragraphs()
        .iter()
        .map(|paragraph| (paragraph.id, clean(paragraph.text())))
        .collect();
    let mut next = 0;
    let mut output = Vec::with_capacity(all.len());
    for paragraph in all {
        let mut text = String::new();
        letters(&paragraph.pieces, &mut text);
        let text = clean(&text);
        let mut near = own.iter().enumerate().skip(next).take(NEAR);
        let found = near.find(|(_, (_, known))| *known == text);
        output.push(found.map(|(index, (id, _))| {
            next = index + 1;
            *id
        }));
    }
    output
}

/// Буквы, которые в документе Writer тоже останутся текстом, а не объектом.
fn letters(pieces: &[Piece], output: &mut String) {
    for piece in pieces {
        match piece {
            Piece::Text(text, _) => output.push_str(text),
            Piece::Link(_, inner) => letters(inner, output),
            _ => {}
        }
    }
}

/// Готовые файлы: документ собирается один раз, дальше работает обычный
/// экспорт Writer.
pub(crate) fn files(
    source: Source,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Outcome, ExportError> {
    cancel.check()?;
    let typeset = typeset(&source, order.language)?;
    let name = |origin: &Origin| {
        let path = typeset.files.get(origin.file);
        let name = path.and_then(|path| path.file_name()).unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let remarks = typeset.remarks.iter().map(|remark| {
        let (file, line, text) = (name(&remark.origin), remark.line, &remark.text);
        tr!(
            order.language,
            "{file}, строка {line}. {text}",
            "{file}, line {line}. {text}"
        )
    });
    let remarks: Vec<String> = remarks.collect();
    cancel.check()?;
    let source = Source {
        document: typeset.document,
        ..source
    };
    let mut outcome = match order.format {
        Format::Docx => Outcome {
            files: vec![Exported {
                page: None,
                bytes: source.document.write()?,
            }],
            ..Outcome::default()
        },
        _ => export(source, order, cancel, progress)?,
    };
    outcome.remarks = remarks;
    Ok(outcome)
}
