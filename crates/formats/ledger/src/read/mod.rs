//! Книга из файла XLSX программы.

mod sheet;
mod styles;

use ro_codecs::Limits;
use ro_opc::{OpcError, Package, ns};
use ro_xlsx::XlsxError;

use crate::{Extras, Ledger, Name};

/// Читает записанный файл и дополняет его тем, что уже разобрал редактор.
pub fn read(
    bytes: Vec<u8>,
    limits: &Limits,
    environment: ro_calc::Environment,
) -> Result<Ledger, XlsxError> {
    let package = Package::open(bytes.clone(), *limits)?;
    // Заново прочитанная книга нумерует оформление так же, как файл.
    let (file, mut workbook) = ro_xlsx::XlsxFile::open(bytes, *limits, environment)?;
    // Таблиц Excel в других форматах нет: они становятся диапазонами, а ссылки
    // на их столбцы — обычными адресами.
    let tables: Vec<String> = workbook
        .book
        .tables()
        .iter()
        .map(|own| own.name.clone())
        .collect();
    for name in &tables {
        // Таблица только что нашлась в книге, поэтому отказа здесь не бывает, а
        // непереведённую ссылку формат отбросит сам.
        let _ = workbook.book.change_table(Some(name), None);
    }
    let main = package.main_part()?;
    let theme = ro_drawing::Theme::read(&package, &main)?;
    let part = |kind: &str| -> Result<Option<_>, OpcError> {
        match package.related(&main, kind)? {
            Some(name) if package.contains(&name) => Ok(Some(package.xml(&name)?)),
            _ => Ok(None),
        }
    };
    let mut ledger = Ledger {
        protection: workbook.protection.clone(),
        is_1904: workbook.book.settings.date_1904,
        iteration: Some(workbook.book.settings)
            .filter(|own| own.iterate)
            .map(|own| (own.max_iterations, own.max_change)),
        properties: workbook.properties.clone(),
        scheme: workbook.scheme.clone(),
        ..Ledger::default()
    };
    if let Some(tree) = part("styles")? {
        ledger.looks = styles::looks(&tree, &theme);
    }
    let strings = part("sharedStrings")?;
    let strings = strings.map(|tree| styles::rich_strings(&tree, &theme));
    let strings = strings.unwrap_or_default();
    let tree = package.xml(&main)?;
    let relations = package.relationships(&main)?;
    let list = tree.child(tree.root(), ns::SHEET, "sheets");
    let nodes = list.map(|list| tree.children_named(list, ns::SHEET, "sheet").collect());
    let nodes: Vec<_> = nodes.unwrap_or_default();
    let mut places = Vec::new();
    for (node, layout) in nodes.into_iter().zip(&workbook.layouts) {
        let id = tree.attribute_ns(node, ns::REL, "id");
        let relation = relations
            .iter()
            .find(|known| Some(&*known.id) == id.as_deref());
        // Листы диаграмм и макросов чужим форматам не передаются.
        let Some(relation) = relation.filter(|relation| relation.is_kind("worksheet")) else {
            continue;
        };
        let mut sheet = sheet::sheet(
            &package.xml(&relation.target)?,
            &workbook,
            layout,
            &strings,
            &theme,
        );
        let mut pictures = layout.pictures.clone();
        for picture in &mut pictures {
            if picture.data.is_none() {
                let data = file.resource(&picture.resource);
                picture.data = data.map(|data| ro_sheets::PictureData(data.into()));
            }
        }
        sheet.extras = Extras {
            protection: layout.protection.clone(),
            scenarios: layout.scenarios.clone(),
            rules: layout.rules.clone(),
            validations: layout.validations.clone(),
            links: layout.links.clone(),
            comments: layout.comments.clone(),
            pictures,
            figures: layout.figures.clone(),
            charts: layout.charts.clone(),
            filter: layout.filter.clone(),
            print: layout.print.clone(),
        };
        ledger.sheets.push(sheet);
        places.push(layout.id);
    }
    for name in workbook.book.names() {
        let sheet = name
            .scope
            .map(|id| places.iter().position(|own| *own == id));
        // Имя пропущенного листа не переносится.
        if sheet == Some(None) {
            continue;
        }
        let formula = ro_calc::Formula::from_expr((*name.expr).clone(), Default::default());
        ledger.names.push(Name {
            name: name.name.to_string(),
            sheet: sheet.flatten(),
            formula: formula.into(),
            is_hidden: false,
        });
    }
    ledger.has_tables = !tables.is_empty();
    let view = tree.child(tree.root(), ns::SHEET, "bookViews");
    let view = view.and_then(|views| tree.elements(views).next());
    let active = view.and_then(|view| styles::number::<usize>(&tree, view, "activeTab"));
    let active = active.and_then(|index| Some(workbook.layouts.get(index)?.id));
    let active = active.or_else(|| workbook.first_sheet());
    let active = places.iter().position(|own| Some(*own) == active);
    ledger.active = active.unwrap_or(0);
    Ok(ledger)
}
