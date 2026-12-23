//! Книга XLSX целиком в виде XLSB.

use std::collections::HashMap;

use ro_opc::{Package, ns};

use crate::lost::{Loss, Lost};
use crate::parts::{Role, Survey};
use crate::registry::Links;
use crate::styles::Styles;
use crate::write::sheet::Target;
use crate::write::{chart, sheet};
use crate::xml::{Element, HEADER};
use crate::{XlsbError, comments, metadata, outer, rich, strings, table, workbook};

pub fn convert(package: &Package, lost: &mut Lost) -> Result<Vec<u8>, XlsbError> {
    let package = &with_styles(package)?;
    let main = package.main_part()?;
    let mut survey = Survey::of(package, lost)?;
    let book = package.xml(&main)?;
    let mut links = Links::default();
    workbook::register(&book, &mut links);
    let list = Element::root(&book).child("externalReferences");
    for node in list
        .into_iter()
        .flat_map(|list| list.all("externalReference"))
    {
        let relation = node.relation().unwrap_or_default();
        let own = match survey.target(&main, &relation) {
            Some(part) => outer::names_of(&package.xml(part)?),
            None => Default::default(),
        };
        links.outer.push((relation, own));
    }
    let styles = survey.first(Role::Styles).map(str::to_owned);
    let styles = styles.ok_or(XlsbError::NotXlsb)?;
    let mut looks = Styles::of(Element::root(&package.xml(&styles)?));
    let mut output = HashMap::new();
    let mut texts = Vec::new();
    if let Some(part) = survey.first(Role::Strings) {
        let tree = package.xml(part)?;
        texts.extend(Element::root(&tree).all("si").map(rich::plain));
        output.insert(part.to_owned(), strings::data(&tree, &mut looks));
    }
    let dynamic = match survey.first(Role::Metadata) {
        Some(part) => metadata::of(&package.xml(part)?),
        None => Vec::new(),
    };
    let sheets = Element::root(&book).child("sheets");
    let sheets: Vec<Option<String>> = sheets
        .into_iter()
        .flat_map(|list| list.all("sheet"))
        .map(|sheet| {
            let part = survey.target(&main, &sheet.relation()?)?;
            Some(part.to_owned())
        })
        .collect();
    // Формулы любого листа могут ссылаться на таблицы всех листов.
    for (index, part) in sheets.iter().enumerate() {
        for own in part
            .iter()
            .flat_map(|part| survey.targets(part, Role::Table))
        {
            table::register(&package.xml(own)?, index, &mut links);
        }
    }
    let mut has_dynamic = false;
    for (index, part) in sheets.iter().enumerate() {
        let Some(part) = part else {
            continue;
        };
        let tree = package.xml(part)?;
        links.sheet = Some(index);
        let data = if survey.all(Role::Chart).any(|own| own == part) {
            chart::data(&tree)
        } else if survey.all(Role::Macro).any(|own| own == part) {
            lost.add(Loss::MacroSheet);
            empty_sheet()
        } else {
            let mut target = Target {
                links: &mut links,
                styles: &mut looks,
                strings: &texts,
                dynamic: &dynamic,
                lost,
                has_dynamic: &mut has_dynamic,
            };
            sheet::data(&tree, index, &mut target)
        };
        output.insert(part.clone(), data);
        links.sheet = Some(index);
        for own in survey.targets(part, Role::Table) {
            let data = table::data(&package.xml(own)?, &mut links, lost);
            output.insert(own.to_owned(), data.ok_or(XlsbError::Unverified)?);
        }
        for own in survey.targets(part, Role::Comments) {
            let data = comments::data(&package.xml(own)?, &mut looks);
            output.insert(own.to_owned(), data);
        }
    }
    for part in survey.all(Role::Outer) {
        output.insert(part.to_owned(), outer::data(&package.xml(part)?, lost));
    }
    let formulas = workbook::formulas(&book, &mut links, lost);
    output.insert(styles, looks.data());
    output.insert(main, workbook::data(&book, &links, &formulas));
    if let Some(part) = survey.first(Role::Metadata).map(str::to_owned) {
        if has_dynamic {
            output.insert(part, metadata::data());
        } else {
            survey.forget(&part);
        }
    }
    // Листы, которых нет в списке книги, перевести нельзя: их никто не откроет.
    let unused: Vec<String> = [
        Role::Sheet,
        Role::Chart,
        Role::Macro,
        Role::Table,
        Role::Comments,
    ]
    .into_iter()
    .flat_map(|role| survey.all(role))
    .filter(|part| !output.contains_key(*part))
    .map(str::to_owned)
    .collect();
    for part in unused {
        survey.forget(&part);
    }
    survey.build(output, "bin", Role::binary)
}

fn empty_sheet() -> Vec<u8> {
    use crate::ids;
    use crate::record::put;
    let mut output = Vec::new();
    for id in [
        ids::BEGIN_SHEET,
        ids::BEGIN_CELLS,
        ids::END_CELLS,
        ids::END_SHEET,
    ] {
        put(&mut output, id, &[]);
    }
    output
}

/// Шрифты оформленных строк записаны в стилях, поэтому стили нужны всегда.
fn with_styles(package: &Package) -> Result<Package, XlsbError> {
    let mut package = package.clone();
    let main = package.main_part()?;
    if package.related(&main, "styles")?.is_none() {
        let part = package.free_name("xl/styles", "xml");
        let kind = Role::Styles.markup().unwrap_or_default();
        let text = format!("{HEADER}<styleSheet xmlns=\"{}\"/>", ns::SHEET);
        package.add_part(&part, kind, text.into_bytes())?;
        package.add_relationship(&main, &format!("{}/styles", ns::REL), &part)?;
    }
    Ok(package)
}
