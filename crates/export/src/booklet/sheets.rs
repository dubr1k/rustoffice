//! Листы книги, разложенные по страницам.

use std::path::Path;

use ro_calc::SheetId;
use ro_codecs::Moment;
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_paper::{Heading, Spot};
use ro_sheets::SheetVisibility;
use ro_sheets_view::{SheetNames, SheetPages};

use super::{Sewn, Shop, address};
use crate::{ExportError, Source};

pub(super) fn sew(shop: &mut Shop<'_>, source: Source) -> Result<Sewn, ExportError> {
    let OpenDocument::Sheets(opened) = source.document else {
        return Ok(Sewn::default());
    };
    let (file, mut session) = (opened.file, opened.session);
    let book = session.model();
    let is_visible = |sheet: &SheetId| {
        let layout = book.layout(*sheet);
        layout.is_some_and(|layout| layout.visibility == SheetVisibility::Visible)
    };
    let sheets = book.book.sheets().iter();
    let sheets: Vec<(SheetId, String)> = sheets
        .map(|sheet| (sheet.id, sheet.name.to_string()))
        .filter(|(sheet, _)| is_visible(sheet))
        .collect();
    let path = source.path.as_deref();
    let part = |part: Option<&std::ffi::OsStr>| {
        part.map_or(String::new(), |own| own.to_string_lossy().into_owned())
    };
    let (date, time) = stamp(book.book.environment.now, shop.order.language);
    let mut names = SheetNames {
        file: path.map_or(source.title.clone(), |path| part(path.file_name())),
        folder: part(path.and_then(Path::parent).map(Path::as_os_str)),
        date,
        time,
        ..SheetNames::default()
    };
    // Страницы нумеруются подряд через всю книгу.
    let mut parts = Vec::new();
    let mut total = 0;
    for (sheet, name) in sheets {
        let mut pages = SheetPages::default();
        let size = SheetPages::size(session.model(), sheet);
        let kit = &mut shop.kit;
        shop.press.prepare(size, |ui| {
            pages.arrange(ui, kit, &mut session, sheet);
        })?;
        let first = total;
        total += pages.count();
        parts.push((sheet, name, pages, first));
    }
    let chosen = shop.chosen(total)?;
    names.pages = total;
    let resource = |name: &str| file.resource(name);
    let mut sewn = Sewn::default();
    for (sheet, name, mut pages, first) in parts {
        let size = SheetPages::size(session.model(), sheet);
        let own = first..first + pages.count();
        let numbers = chosen.iter().filter(|page| own.contains(page));
        for (index, page) in numbers.enumerate() {
            shop.step(sewn.leaves.len(), chosen.len())?;
            names.page = page + 1;
            let page = page - first;
            let kit = &mut shop.kit;
            let mut leaf = shop.press.leaf(size, |ui| {
                pages.draw(ui, kit, (&mut session, sheet), page, &names, &resource);
            })?;
            let links = pages.links(session.model(), sheet, page).into_iter();
            leaf.links = links
                .filter_map(|(rect, target)| address(rect, &target))
                .collect();
            if index == 0 {
                sewn.outline.push(Heading {
                    level: 0,
                    text: name.clone(),
                    spot: Spot {
                        leaf: sewn.leaves.len(),
                        top: 0.0,
                    },
                });
            }
            sewn.leaves.push(leaf);
        }
    }
    sewn.numbers = chosen;
    Ok(sewn)
}

/// Дата и время для колонтитулов. `now` — счёт дней электронных таблиц.
fn stamp(now: f64, language: Language) -> (String, String) {
    /// Дней от начала системы 1900 до 1 января 1970 года.
    const UNIX_START: f64 = 25_569.0;
    let short = Moment(((now - UNIX_START) * 86_400.0).round() as i64).to_short();
    let (date, time) = short.split_once(' ').unwrap_or((&short, ""));
    let mut parts = date.split('-');
    let date = match (language, parts.next(), parts.next(), parts.next()) {
        (Language::Russian, Some(year), Some(month), Some(day)) => {
            format!("{day}.{month}.{year}")
        }
        _ => date.to_owned(),
    };
    (date, time.to_owned())
}
