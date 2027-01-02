//! Перенос изменений книги в исходные части.

mod cell;
mod charts;
mod columns;
mod comments;
mod conditional;
mod differential;
mod drawing;
mod figures;
mod filter;
mod links;
mod macros;
mod merges;
mod metadata;
mod names;
mod panes;
mod parts;
mod pictures;
mod pivot_cache;
mod pivots;
mod print;
mod settings;
mod sheet;
mod slicers;
mod styles;
mod tables;
mod validation;
mod verify;

use std::collections::HashSet;

use ro_calc::CellKey;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_sheets::{SheetVisibility, Workbook};

use crate::read::metadata::Metadata;
use crate::read::related;
use crate::read::strings::Strings;
use crate::{XlsxError, XlsxFile};

pub(crate) use verify::verify;

/// Сведения, которые накапливаются при обходе листов.
#[derive(Default)]
struct Changes {
    cells: HashSet<CellKey>,
    /// Появились или исчезли формулы: порядок расчёта в файле устарел.
    formulas: bool,
    /// Изменились вычисленные значения.
    computed: bool,
}

pub(crate) fn save(file: &XlsxFile, workbook: &Workbook) -> Result<Vec<u8>, XlsxError> {
    let mut package = file.package.clone();
    let strings = match related(&file.package, &file.main, "sharedStrings")? {
        Some(tree) => Strings::read(&tree),
        None => Strings::default(),
    };
    let metadata = match related(&file.package, &file.main, "sheetMetadata")? {
        Some(tree) => Metadata::read(&tree),
        None => Metadata::default(),
    };
    let wanted = differential::wanted(file, workbook);
    let formats = styles::write(file, workbook, wanted, &mut package)?;
    let mut dynamic = metadata.dynamic_index();
    if dynamic.is_none() && sheet::needs_dynamic(file, workbook) {
        dynamic = Some(metadata::declare(file, &mut package)?);
    }
    let theme = ro_drawing::Theme::read(&file.package, &file.main)?;
    let palette = ro_drawing::Palette::new(theme, None);
    let mut changes = Changes::default();
    let mut moved = Vec::new();
    for sheet in file.sheets.iter().filter(|sheet| sheet.is_worksheet) {
        let tree = file.package.xml(&sheet.part)?;
        let mut patch = sheet::changes(
            file,
            workbook,
            sheet,
            &tree,
            &strings,
            dynamic,
            &mut changes,
        )?;
        if let Some(layout) = workbook.layout(sheet.id)
            && layout.rules != sheet.rules
        {
            let known = differential::known(file, &tree)?;
            conditional::write(&tree, &known, &layout.rules, &formats, &mut patch)?;
        }
        if let Some(layout) = workbook.layout(sheet.id)
            && layout.validations != sheet.validations
        {
            let known = crate::read::validation::read(&tree);
            validation::write(&tree, &known, &layout.validations, &mut patch)?;
        }
        if let Some(layout) = workbook.layout(sheet.id)
            && layout.links != sheet.links
        {
            let known = file.package.relationships(&sheet.part)?;
            let known = crate::read::links::read(&tree, &known);
            links::write(
                &mut package,
                &sheet.part,
                &tree,
                &known,
                &layout.links,
                &mut patch,
            )?;
        }
        if let Some(layout) = workbook.layout(sheet.id)
            && layout.print != sheet.print
        {
            print::write(&tree, &sheet.print, &layout.print, &mut patch);
        }
        if let Some(layout) = workbook.layout(sheet.id)
            && layout.protection != sheet.protection
        {
            crate::protection::write_sheet(&tree, layout.protection.as_ref(), &mut patch);
        }
        if let Some(layout) = workbook.layout(sheet.id)
            && layout.scenarios != sheet.scenarios
        {
            crate::scenarios::write(&tree, &layout.scenarios, &mut patch);
        }
        if let Some(layout) = workbook.layout(sheet.id) {
            // Объекты ищутся по номеру привязки, а повторное чтение раздаёт
            // их собственные номера заново.
            let objects = drawing::Objects {
                pictures: [&sheet.pictures, &layout.pictures],
                charts: [&sheet.charts, &layout.charts],
                figures: [&sheet.figures, &layout.figures],
                slicers: [&sheet.slicers, &layout.slicers],
                layout,
                workbook,
            };
            if !objects.is_same() {
                let own = (sheet.part.as_str(), &tree);
                drawing::write(&mut package, own, &objects, &palette, &mut patch)?;
            }
        }
        if let Some(layout) = workbook.layout(sheet.id)
            && !comments::is_same(&layout.comments, &sheet.comments)
        {
            comments::write(
                &mut package,
                &file.main,
                &sheet.part,
                &tree,
                &layout.comments,
                workbook.book.environment.language,
                &mut patch,
            )?;
        }
        let own = tables::Sheet {
            part: &sheet.part,
            tree: &tree,
            known: &sheet.tables,
        };
        let wanted = workbook.tables(sheet.id);
        moved.extend(own.write(&mut package, workbook, &wanted, &changes.cells, &mut patch)?);
        package.patch(&sheet.part, patch)?;
        if let Some(layout) = workbook.layout(sheet.id) {
            slicers::write(&mut package, &sheet.part, [&sheet.slicers, &layout.slicers])?;
        }
    }
    tables::follow(&mut package, workbook, &moved)?;
    charts::write(file, workbook, &changes.cells, &mut package)?;
    if changes.formulas {
        forget_order(file, &mut package)?;
    }
    write_workbook(file, workbook, &changes, &mut package)?;
    slicers::write_caches(file, workbook, &mut package)?;
    ro_properties_format::write(&mut package, &workbook.properties)?;
    macros::write(file, workbook, &mut package)?;
    crate::external::mashup::write(&mut package, &file.main, &workbook.sources.queries)?;
    crate::external::analysis::write(&mut package, &file.main, &workbook.sources)?;
    crate::external::links::attach(&mut package, &file.main, &workbook.sources)?;
    Ok(package.to_bytes()?)
}

/// Удаляет `calcChain`. Excel строит его заново, а ссылка на исчезнувшую
/// формулу привела бы к сообщению о повреждении.
fn forget_order(file: &XlsxFile, package: &mut Package) -> Result<(), XlsxError> {
    if let Some(name) = file.package.related(&file.main, "calcChain")?
        && package.contains(&name)
    {
        package.remove_part(&file.main, &name)?;
    }
    Ok(())
}

fn write_workbook(
    file: &XlsxFile,
    workbook: &Workbook,
    changes: &Changes,
    package: &mut Package,
) -> Result<(), XlsxError> {
    let tree = file.package.xml(&file.main)?;
    let mut patch = Patch::new();
    visibility(file, workbook, &tree, &mut patch);
    crate::external::update::write(file, workbook, package, &tree, &mut patch)?;
    names::write(file, workbook, &tree, &mut patch);
    settings::write(&tree, &mut patch, workbook.book.settings, changes.computed)?;
    crate::protection::write_book(&tree, workbook.protection.as_ref(), &mut patch);
    pivots::write(file, workbook, package, &tree, &mut patch)?;
    package.patch(&file.main, patch)?;
    Ok(())
}

/// Скрытые и показанные листы. Открытой вкладкой остаётся видимый лист.
fn visibility(file: &XlsxFile, workbook: &Workbook, tree: &XmlTree, patch: &mut Patch) {
    let root = tree.root();
    let Some(list) = tree.child(root, ns::SHEET, "sheets") else {
        return;
    };
    let mut visible = Vec::new();
    let nodes = tree.children_named(list, ns::SHEET, "sheet");
    for (node, sheet) in nodes.zip(&file.sheets) {
        let known = tree.attribute(node, "state");
        let known = known.as_deref().unwrap_or("visible");
        let layout = workbook.layout(sheet.id).filter(|_| sheet.is_worksheet);
        let state = layout.map_or(known, |layout| match layout.visibility {
            SheetVisibility::Visible => "visible",
            SheetVisibility::Hidden => "hidden",
            SheetVisibility::VeryHidden => "veryHidden",
        });
        visible.push(state == "visible");
        if state != known {
            let value = (state != "visible").then_some(state);
            patch.set_attribute(tree, node, "state", value);
        }
    }
    let Some(first) = visible.iter().position(|shown| *shown) else {
        return;
    };
    let views = tree.child(root, ns::SHEET, "bookViews");
    for node in views
        .into_iter()
        .flat_map(|views| tree.children_named(views, ns::SHEET, "workbookView"))
    {
        let active = crate::read::number::<usize>(tree, node, "activeTab").unwrap_or(0);
        if visible.get(active) != Some(&true) {
            patch.set_attribute(tree, node, "activeTab", Some(&first.to_string()));
        }
    }
}

/// Элементы листа, которые по схеме стоят до ссылки на рисунки.
pub(crate) const UP_TO_DRAWING: &[&str] = &[
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
];

/// Конец последнего из названных элементов корня. Порядок задан схемой.
pub(crate) fn after(tree: &XmlTree, names: &[&str]) -> usize {
    let root = tree.root();
    names
        .iter()
        .flat_map(|name| tree.children_named(root, ns::SHEET, name))
        .map(|node: NodeId| tree.span(node).end)
        .max()
        .unwrap_or_else(|| tree.open_tag(root).end)
}
