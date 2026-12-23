//! Книга XLSB целиком в виде XLSX.

use std::collections::HashMap;

use ro_opc::{Package, ns};

use crate::context::Context;
use crate::lost::{Loss, Lost};
use crate::parts::{Role, Survey};
use crate::read::sheet::Source;
use crate::read::{chart, sheet};
use crate::record::Records;
use crate::styles::Styles;
use crate::xml::HEADER;
use crate::{XlsbError, comments, metadata, outer, strings, table, workbook};

const WITH_MACROS: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";

pub fn convert(package: &Package, lost: &mut Lost) -> Result<Vec<u8>, XlsbError> {
    let main = package.main_part()?;
    let mut survey = Survey::of(package, lost)?;
    let context = context(package, &survey, &main)?;
    let styles = match survey.first(Role::Styles) {
        Some(part) => Some(Styles::read(part, package.part(part)?)?),
        None => None,
    };
    let fonts = styles.as_ref().map_or(&[][..], |styles| &styles.fonts);
    let dynamic = match survey.first(Role::Metadata) {
        Some(part) => metadata::read(part, package.part(part)?)?,
        None => Vec::new(),
    };
    let places: HashMap<String, usize> = workbook::sheets(&main, package.part(&main)?)?
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let part = survey.target(&main, &entry.relation)?;
            Some((part.to_owned(), index))
        })
        .collect();
    let mut output = HashMap::new();
    for role in [Role::Sheet, Role::Chart] {
        for part in survey.all(role) {
            let relations = survey.relations(part);
            let source = Source {
                context: &context,
                fonts,
                dynamic: &dynamic,
                index: places.get(part).copied().unwrap_or(usize::MAX),
                relations: &relations,
            };
            let data = package.part(part)?;
            let text = if role == Role::Sheet {
                sheet::read(part, data, &source, lost)?
            } else {
                chart::read(part, data, &source, lost)?
            };
            output.insert(part.to_owned(), text);
        }
    }
    for part in survey.all(Role::Macro) {
        lost.add(Loss::MacroSheet);
        let empty = format!(
            "{HEADER}<worksheet xmlns=\"{}\"><sheetData/></worksheet>",
            ns::SHEET
        );
        output.insert(part.to_owned(), empty);
    }
    for part in survey.all(Role::Strings) {
        let text = strings::read(part, package.part(part)?, fonts)?;
        output.insert(part.to_owned(), text);
    }
    for part in survey.all(Role::Comments) {
        let text = comments::read(part, package.part(part)?, fonts)?;
        output.insert(part.to_owned(), text);
    }
    for part in survey.all(Role::Table) {
        let text = table::read(part, package.part(part)?, &context, lost)?;
        output.insert(part.to_owned(), text);
    }
    for (relation, own) in &context.outer {
        if let Some(part) = survey.target(&main, relation) {
            let text = outer::read(part, package.part(part)?, own, lost)?;
            output.insert(part.to_owned(), text);
        }
    }
    if let Some((part, styles)) = survey.first(Role::Styles).zip(styles) {
        output.insert(part.to_owned(), styles.write());
    }
    let book = workbook::read(&main, package.part(&main)?, &context, lost, |relation| {
        survey.target(&main, relation).is_some()
    })?;
    output.insert(main, book);
    if let Some(part) = survey.first(Role::Metadata).map(str::to_owned) {
        if dynamic.contains(&true) {
            output.insert(part, metadata::write());
        } else {
            survey.forget(&part);
        }
    }
    // Внешняя книга, которую не назвала главная часть.
    let unused: Vec<String> = survey
        .all(Role::Outer)
        .filter(|part| !output.contains_key(*part))
        .map(str::to_owned)
        .collect();
    for part in unused {
        survey.forget(&part);
    }
    let has_macros = package.traits()?.has_macros;
    let output = output
        .into_iter()
        .map(|(name, text)| (name, text.into_bytes()));
    survey.build(output.collect(), "xml", |role| match role {
        Role::Book if has_macros => Some(WITH_MACROS),
        role => role.markup(),
    })
}

/// Всё, что нужно формулам: листы, имена, таблицы и внешние книги.
fn context(package: &Package, survey: &Survey, main: &str) -> Result<Context, XlsbError> {
    let mut context = Context::default();
    for record in Records::open(main, package.part(main)?)? {
        context.record(record);
    }
    for (relation, own) in &mut context.outer {
        if let Some(part) = survey.target(main, relation) {
            *own = outer::names(part, package.part(part)?)?;
        }
    }
    for part in survey.all(Role::Table) {
        if let Some((id, names)) = table::names(part, package.part(part)?)? {
            context.tables.insert(id, names);
        }
    }
    Ok(context)
}
