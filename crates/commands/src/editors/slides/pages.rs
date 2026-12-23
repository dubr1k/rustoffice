//! Образцы и макеты: `master1`, `layout3`, список по адресу `layouts`.

use ro_i18n::{Language, tr};
use ro_slides::{HolderKind, LayoutId, PageKind, Presentation, SlideId};

use super::address::slide;
use super::objects::{Deck, added, step};
use crate::editors::look;
use crate::{Change, CommandError, Edit, ErrorCode, Item};

/// Имена заполнителей в запросах.
const HOLDERS: [(&str, HolderKind); 10] = [
    ("title", HolderKind::Title),
    ("content", HolderKind::Content),
    ("text", HolderKind::Text),
    ("picture", HolderKind::Picture),
    ("chart", HolderKind::Chart),
    ("table", HolderKind::Table),
    ("media", HolderKind::Media),
    ("date", HolderKind::Date),
    ("footer", HolderKind::Footer),
    ("slide_number", HolderKind::SlideNumber),
];

/// Образец или макет без его фигур.
pub(super) fn describe(deck: &Presentation, page: SlideId) -> Item {
    let count = |layout: LayoutId| {
        let slides = deck.slides.iter();
        slides.filter(|slide| slide.layout == layout).count()
    };
    let shapes = deck.slide(page).map_or(0, |page| page.shapes.len());
    match page.kind() {
        PageKind::Layout(at) => {
            let layout = deck.layouts.get(at.0 as usize);
            let name = layout.map_or("", |layout| layout.name.as_str());
            let master = layout.map(|layout| SlideId::of_master(layout.master).to_string());
            Item::new(page.to_string(), "layout", name.to_owned())
                .maybe("type", layout.map(|layout| layout.kind.clone()))
                .maybe("master", master)
                .with("slides", count(at))
                .with("shapes", shapes)
        }
        PageKind::Master(at) => {
            let theme = deck.masters.get(at);
            let theme = theme.map_or("", |master| master.theme.name.as_str());
            Item::new(page.to_string(), "master", theme.to_owned()).with("shapes", shapes)
        }
        PageKind::Slide => Item::new(page.to_string(), "slide", String::new()),
    }
}

/// Выполняет правку состава макетов. `None` — операция не о них.
pub(super) fn edit(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Option<Vec<Change>>, CommandError> {
    let changes = match edit {
        Edit::AddLayout { at, name } => {
            let page = slide(scratch.model(), at)?;
            let edit = scratch.model().add_layout(page, name);
            named(scratch, edit)
        }
        Edit::RenameLayout { at, name } => {
            let page = slide(scratch.model(), at)?;
            step(
                scratch,
                at,
                |deck| layout_name(deck, page),
                |deck| deck.rename_layout(page, name),
            )
        }
        Edit::AddPlaceholder { at, holder, rect } => {
            let page = slide(scratch.model(), at)?;
            let known = HOLDERS.iter().find(|(name, _)| name == holder);
            let (_, kind) = known.ok_or_else(|| unknown_holder(holder))?;
            let frame = rect.map(look::frame);
            let edit = scratch.model().add_holder(page, *kind, frame, language);
            added(scratch, edit)
        }
        Edit::Duplicate { at } if is_page(scratch.model(), at) => {
            let page = slide(scratch.model(), at)?;
            let edit = scratch.model().duplicate_layout(page);
            named(scratch, edit)
        }
        Edit::Delete { at } if is_page(scratch.model(), at) => {
            let page = slide(scratch.model(), at)?;
            let before = layout_name(scratch.model(), page);
            let edit = scratch.model().remove_layout(page);
            scratch.commit(edit.map_err(|error| super::message(&error))?)?;
            Ok(vec![Change {
                at: at.clone(),
                before,
                after: language.pick("удалено", "deleted").to_owned(),
                ..Change::default()
            }])
        }
        _ => return Ok(None),
    };
    changes.map(Some)
}

/// Адрес самого образца или макета, а не фигуры на нём.
fn is_page(deck: &Presentation, at: &str) -> bool {
    slide(deck, at).is_ok_and(SlideId::is_page)
}

fn layout_name(deck: &Presentation, page: SlideId) -> String {
    let page = deck.slide(page);
    page.map_or(String::new(), |page| deck.layout_name(page).to_owned())
}

/// Записывает новый макет и сообщает его адрес и название.
fn named(
    scratch: &mut Deck,
    edit: Result<ro_slides::SlidesTransaction, ro_slides::EditError>,
) -> Result<Vec<Change>, CommandError> {
    let page = edit.as_ref().ok().and_then(|edit| edit.selection.clone());
    let mut changes = added(scratch, edit)?;
    if let Some(page) = page {
        changes[0].after = layout_name(scratch.model(), page.slide);
    }
    Ok(changes)
}

fn unknown_holder(name: &str) -> CommandError {
    CommandError::with(ErrorCode::InvalidRequest, |language| {
        let names = HOLDERS.map(|(name, _)| name).join(", ");
        tr!(
            language,
            "нет заполнителя «{name}». Доступны: {names}",
            "there is no placeholder \"{name}\". Available: {names}"
        )
    })
}
