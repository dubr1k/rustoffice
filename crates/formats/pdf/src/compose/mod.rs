//! Новый файл PDF из готовых страниц. Текст остаётся текстом: в файл попадают
//! использованные буквы шрифтов, поэтому его ищут, выделяют и копируют.

mod paint;
mod resource;
mod standard;

use krilla::Document;
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target as KrillaTarget};
use krilla::destination::{Destination, XyzDestination};
use krilla::geom::{Point, Rect};
use krilla::metadata::Metadata;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_paper::{Area, Booklet, Drawing, Heading, Leaf, Link, Spot, Target};

use crate::file::guarded;
use crate::{PdfError, PdfFile};
use resource::Resources;
pub use standard::Standard;

/// Больше Acrobat не открывает, это 200 дюймов.
const LARGEST: f32 = 14_400.0;
const PRODUCER: &str = "RustOffice by dubr1k";

/// Собирает файл и читает его обратно, прежде чем отдать.
pub fn compose(booklet: &Booklet, standard: Standard) -> Result<Vec<u8>, PdfError> {
    if booklet.leaves.is_empty() {
        return Err(unsupported(
            "документ без страниц",
            "a document without pages",
        ));
    }
    let bytes = guarded(|| write(booklet, standard))?;
    verify(booklet, &bytes)?;
    Ok(bytes)
}

fn whole(leaf: &Leaf) -> Area {
    Area {
        left: 0.0,
        top: 0.0,
        right: leaf.width,
        bottom: leaf.height,
    }
}

fn unsupported(russian: &'static str, english: &'static str) -> PdfError {
    PdfError::Unsupported(Phrase::new(russian, english))
}

fn write(booklet: &Booklet, standard: Standard) -> Result<Vec<u8>, PdfError> {
    let mut document = Document::new_with(standard.settings()?);
    let mut resources = Resources::default();
    for leaf in &booklet.leaves {
        let is_valid = |side: f32| (1.0..=LARGEST).contains(&side);
        let size = PageSettings::from_wh(leaf.width, leaf.height)
            .filter(|_| is_valid(leaf.width) && is_valid(leaf.height))
            .ok_or_else(|| {
                unsupported(
                    "страница меньше 1 или больше 14 400 пт",
                    "a page smaller than 1 or larger than 14,400 pt",
                )
            })?;
        let mut page = document.start_page_with(size);
        let mut surface = page.surface();
        let whole = whole(leaf);
        for item in &leaf.items {
            paint::item(&mut surface, &mut resources, item, whole);
        }
        surface.finish();
        for link in &leaf.links {
            if let Some(link) = annotation(booklet, link) {
                page.add_annotation(link);
            }
        }
        page.finish();
    }
    document.set_outline(outline(booklet));
    let mut metadata = metadata(booklet);
    if let Some(created) = standard.created() {
        metadata = metadata.creation_date(created);
    }
    document.set_metadata(metadata);
    let bytes = document.finish();
    bytes.map_err(|error| match error {
        krilla::error::KrillaError::Font(..) => unsupported(
            "шрифт документа не встраивается",
            "a font of the document cannot be embedded",
        ),
        krilla::error::KrillaError::Validation(all) if !all.is_empty() => {
            PdfError::Unsupported(standard::obstacle(&all[0].0))
        }
        _ => unsupported("содержимое страницы", "the page content"),
    })
}

fn metadata(booklet: &Booklet) -> Metadata {
    let mut metadata = Metadata::new()
        .creator(PRODUCER.to_owned())
        .producer(PRODUCER.to_owned());
    if let Some(title) = &booklet.title {
        metadata = metadata.title(title.clone());
    }
    if let Some(author) = &booklet.author {
        metadata = metadata.authors(vec![author.clone()]);
    }
    if let Some(language) = &booklet.language {
        metadata = metadata.language(language.clone());
    }
    metadata
}

fn destination(booklet: &Booklet, spot: Spot) -> Option<XyzDestination> {
    let leaf = booklet.leaves.get(spot.leaf)?;
    // Строка остаётся видна целиком, а не прижата к краю окна.
    let top = (spot.top - 6.0).clamp(0.0, leaf.height);
    Some(XyzDestination::new(spot.leaf, Point::from_xy(0.0, top)))
}

fn annotation(booklet: &Booklet, link: &Link) -> Option<Annotation> {
    let area = link.area;
    let rect = Rect::from_ltrb(area.left, area.top, area.right, area.bottom);
    let rect = rect.filter(|_| !area.is_empty())?;
    let target = match &link.target {
        Target::Address(address) => {
            KrillaTarget::Action(Action::Link(LinkAction::new(address.clone())))
        }
        Target::Spot(spot) => {
            KrillaTarget::Destination(Destination::Xyz(destination(booklet, *spot)?))
        }
    };
    Some(Annotation::new_link(
        LinkAnnotation::new(rect, target),
        None,
    ))
}

/// Оглавление с вложенностью по уровням. Пропущенные уровни не создаются.
fn outline(booklet: &Booklet) -> Outline {
    let mut headings = booklet.outline.as_slice();
    let mut outline = Outline::new();
    while let Some((node, rest)) = branch(booklet, headings) {
        if let Some(node) = node {
            outline.push_child(node);
        }
        headings = rest;
    }
    outline
}

type Branch<'a> = (Option<OutlineNode>, &'a [Heading]);

/// Первый заголовок со всеми вложенными и то, что стоит после них.
fn branch<'a>(booklet: &Booklet, headings: &'a [Heading]) -> Option<Branch<'a>> {
    let (first, mut rest) = headings.split_first()?;
    let place = destination(booklet, first.spot);
    let mut node = place.map(|place| OutlineNode::new(first.text.clone(), place));
    while rest.first().is_some_and(|next| next.level > first.level) {
        let Some((child, after)) = branch(booklet, rest) else {
            break;
        };
        if let (Some(node), Some(child)) = (&mut node, child) {
            node.push_child(child);
        }
        rest = after;
    }
    Some((node, rest))
}

/// Число и размер страниц прочитаны верно, страница с видимым текстом не
/// пуста.
fn verify(booklet: &Booklet, bytes: &[u8]) -> Result<(), PdfError> {
    let (_, document) = PdfFile::open(bytes, Limits::default())?;
    let is_same = |leaf: &Leaf, page: &ro_pdf::Page| {
        let is_near = |one: f32, other: f32| (one - other).abs() < 0.1;
        let is_sized = is_near(leaf.width, page.width) && is_near(leaf.height, page.height);
        let whole = whole(leaf);
        let mut seen = leaf.items.iter().filter(|item| item.is_on(whole));
        let has_text = seen.any(|item| match &item.drawing {
            // Шрифт без разрешения на встраивание записан контурами.
            Drawing::Line(line) => {
                line.face.may_embed && line.text.chars().any(char::is_alphanumeric)
            }
            _ => false,
        });
        is_sized && (!has_text || !page.text.is_empty())
    };
    let mut pages = document.pages.iter();
    for (page, leaf) in booklet.leaves.iter().enumerate() {
        if !pages.next().is_some_and(|own| is_same(leaf, own)) {
            return Err(PdfError::Verification { page });
        }
    }
    match pages.next() {
        None => Ok(()),
        Some(_) => Err(PdfError::Verification {
            page: booklet.leaves.len(),
        }),
    }
}
