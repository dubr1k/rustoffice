//! Разбор частей книги.

pub(crate) mod cells;
pub(crate) mod comments;
pub(crate) mod conditional;
pub(crate) mod drawing;
pub(crate) mod figures;
pub(crate) mod filter;
pub(crate) mod filter_rule;
pub(crate) mod links;
pub(crate) mod metadata;
pub(crate) mod pictures;
mod pivot_copy;
mod pivot_cube;
pub(crate) mod pivots;
pub(crate) mod print;
mod rich;
pub(crate) mod sheet;
pub(crate) mod slicers;
pub(crate) mod strings;
pub(crate) mod styles;
pub(crate) mod tables;
pub(crate) mod validation;
pub(crate) mod workbook;

use std::collections::HashMap;
use std::sync::Arc;

use ro_calc::{Cell, CellKey, Environment, Formula, SheetId};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::{Language, Phrase};
use ro_opc::{Package, ns};
use ro_sheets::{ConditionalRule, SheetLayout, SheetVisibility, Workbook};

use crate::XlsxError;
use crate::structure::Inspector;
use metadata::Metadata;
use strings::Strings;

/// Лист и его место в пакете.
#[derive(Debug, Clone)]
pub(crate) struct SheetPart {
    pub id: SheetId,
    pub name: String,
    pub part: String,
    /// Обычный лист с ячейками, а не лист диаграммы или макросов.
    pub is_worksheet: bool,
    pub filter: Option<ro_sheets::RowFilter>,
    /// Условное форматирование в исходном файле.
    pub rules: Vec<ConditionalRule>,
    pub validations: Vec<ro_sheets::Validation>,
    pub links: Vec<ro_sheets::Hyperlink>,
    pub comments: Vec<ro_sheets::SheetComment>,
    pub pictures: Vec<ro_sheets::SheetPicture>,
    pub figures: Vec<ro_sheets::SheetFigure>,
    pub charts: Vec<ro_sheets::ChartObject>,
    pub tables: Vec<ro_sheets::SheetTable>,
    pub pivots: Vec<ro_sheets::PivotTable>,
    pub slicers: Vec<ro_sheets::Slicer>,
    pub print: ro_sheets::PrintSetup,
    pub protection: Option<ro_sheets::SheetProtection>,
    pub scenarios: Vec<ro_sheets::Scenario>,
    /// После сдвига строк прежний фильтр мог перестать совпадать с их видимостью.
    pub rewrite_filter: bool,
}

/// Формулы в том виде, в каком они загружены. Сравнение указателей показывает,
/// менялась ли формула.
pub(crate) type LoadedFormulas = HashMap<CellKey, Arc<Formula>>;

pub(crate) struct Opened {
    pub workbook: Workbook,
    pub sheets: Vec<SheetPart>,
    pub formulas: LoadedFormulas,
    pub notices: Vec<Phrase>,
}

pub(crate) fn number<T: std::str::FromStr>(tree: &XmlTree, node: NodeId, name: &str) -> Option<T> {
    tree.attribute(node, name)?.trim().parse().ok()
}

pub(crate) fn flag(tree: &XmlTree, node: NodeId, name: &str) -> Option<bool> {
    let value = tree.attribute(node, name)?;
    Some(matches!(value.as_ref(), "1" | "true" | "on"))
}

/// Читает часть, если она есть и на неё указывает отношение.
pub(crate) fn related(
    package: &Package,
    source: &str,
    kind: &str,
) -> Result<Option<XmlTree>, XlsxError> {
    Ok(match package.related(source, kind)? {
        Some(name) if package.contains(&name) => Some(package.xml(&name)?),
        _ => None,
    })
}

pub(crate) fn read(
    package: &Package,
    main: &str,
    environment: Environment,
    ids: &[SheetId],
) -> Result<Opened, XlsxError> {
    let tree = package.xml(main)?;
    let mut workbook = Workbook::default();
    let mut notices = Vec::new();
    // Формулы файла записаны по-английски при любом языке программы.
    workbook.book.environment = Environment {
        language: Language::English,
        ..environment
    };
    workbook.book.settings = workbook::settings(&tree);
    let strings = match related(package, main, "sharedStrings")? {
        Some(tree) => Strings::read(&tree),
        None => Strings::default(),
    };
    let palette = ro_drawing::Palette::new(ro_drawing::Theme::read(package, main)?, None);
    workbook.theme = tables::colors(&palette.theme);
    let shapes = ro_drawing::Styles::read(package, main, None)?;
    workbook.scheme = Arc::new(shapes.theme.clone());
    let mut differential = Vec::new();
    if let Some(tree) = related(package, main, "styles")? {
        workbook.formats = styles::read(&tree, &palette.theme);
        differential = styles::read_differential(&tree, &palette.theme);
    }
    let tree_of_metadata = related(package, main, "sheetMetadata")?;
    let metadata = tree_of_metadata.as_ref().map(Metadata::read);
    let metadata = metadata.unwrap_or_default();
    let rich = rich::RichValues::read(package, main, tree_of_metadata.as_ref())?;
    let mut sheets = add_sheets(package, main, &tree, ids, &mut workbook, &mut notices)?;
    let links = crate::external::books::read(package, main, &tree)?;
    workbook.book.load_links(links);
    workbook.sources = Arc::new(crate::external::sources(package, main, &tree)?);
    workbook::names(&tree, &sheets, &mut workbook, &mut notices);
    let sliced = tables::sliced(package)?;
    let mut loaded = Vec::new();
    let mut trees = Vec::new();
    for (index, sheet) in sheets
        .iter()
        .enumerate()
        .filter(|(_, sheet)| sheet.is_worksheet)
    {
        let tree = package.xml(&sheet.part)?;
        loaded.push((index, tables::load(package, sheet, &sliced, &mut workbook)?));
        trees.push((index, sheet, tree));
    }
    pivots::load(package, main, &sheets, &mut workbook)?;
    let people = comments::people(package, main)?;
    let mut comment = 0;
    let mut formulas = LoadedFormulas::new();
    let mut inspector = Inspector::new(package, &sheets);
    let main_tree = &tree;
    let digit = digit(&workbook);
    for (index, sheet, tree) in trees {
        if let Some(layout) = workbook
            .layouts
            .iter_mut()
            .find(|layout| layout.id == sheet.id)
        {
            sheet::read_layout(&tree, layout, digit);
            layout.print = print::read(main_tree, &tree, index);
            layout.protection = crate::protection::sheet(&tree);
            layout.scenarios = crate::scenarios::read(&tree);
            let known = conditional::read(&tree, &palette.theme, &differential);
            conditional::notices(&tree, &known, &mut notices);
            layout.rules = known.into_iter().map(|known| known.rule).collect();
            let known = validation::read(&tree);
            validation::notices(&known, &mut notices);
            let known = known.into_iter().map(|known| known.validation);
            layout.validations = known.collect();
            let known = links::read(&tree, &package.relationships(&sheet.part)?).into_iter();
            layout.links = known.map(|known| known.link).collect();
            layout.comments = comments::read(package, &sheet.part, &people, &mut comment)?;
        }
        let mut loader = cells::Loader {
            workbook: &mut workbook,
            strings: &strings,
            metadata: &metadata,
            rich: &rich,
            formulas: &mut formulas,
        };
        loader.load(&tree, sheet.id)?;
        sheet::read_hidden_rows(&tree, sheet.id, &mut workbook);
        filter::load(main_tree, &tree, index, &mut workbook);
        drawing::read(
            package,
            &sheet.part,
            sheet.id,
            (&palette, &shapes),
            &mut workbook,
            &mut notices,
        )?;
        let known = workbook.layout(sheet.id);
        let linked = known.map_or((0, 0), |known| {
            let charts = known.charts.iter().filter(|own| own.pivot.is_some());
            (known.pivots.len(), charts.count())
        });
        inspector.sheet(sheet, &tree, linked)?;
    }
    let found = inspector.finish(main, &tree)?;
    for (part, layout) in sheets.iter_mut().zip(&workbook.layouts) {
        part.filter.clone_from(&layout.filter);
        part.rules.clone_from(&layout.rules);
        part.validations.clone_from(&layout.validations);
        part.print.clone_from(&layout.print);
        part.protection.clone_from(&layout.protection);
        part.scenarios.clone_from(&layout.scenarios);
        part.links.clone_from(&layout.links);
        part.comments.clone_from(&layout.comments);
        part.pictures.clone_from(&layout.pictures);
        part.figures.clone_from(&layout.figures);
        part.charts.clone_from(&layout.charts);
        part.pivots.clone_from(&layout.pivots);
        part.slicers.clone_from(&layout.slicers);
    }
    // Своих частей в файле у этих сводных нет, поэтому в состав листа они не
    // входят.
    crate::external::analysis::attach(package, main, &mut workbook)?;
    for (index, tables) in loaded {
        sheets[index].tables = tables;
    }
    workbook.book.trust_links();
    workbook.locks = found.locks;
    workbook.protection = crate::protection::book(&tree);
    workbook.properties = ro_properties_format::read(package);
    workbook.macros = ro_vba::from_package(package, main);
    workbook.barriers.extend(found.barriers);
    workbook.book.environment.language = environment.language;
    notices.dedup();
    Ok(Opened {
        workbook,
        sheets,
        formulas,
        notices,
    })
}

fn add_sheets(
    package: &Package,
    main: &str,
    tree: &XmlTree,
    ids: &[SheetId],
    workbook: &mut Workbook,
    notices: &mut Vec<Phrase>,
) -> Result<Vec<SheetPart>, XlsxError> {
    let relationships = package.relationships(main)?;
    let list = tree
        .child(tree.root(), ns::SHEET, "sheets")
        .ok_or_else(|| XlsxError::NotWorkbook(tree.qualified_name(tree.root()).to_owned()))?;
    let mut output = Vec::new();
    for node in tree.children_named(list, ns::SHEET, "sheet") {
        let name = tree.attribute(node, "name").unwrap_or_default();
        // Перенос строки в имени Excel записывает как `_x000A_`.
        let name = crate::text::decode(&name);
        // У открытой книги номера листов не зависят от их порядка.
        let id = match ids.get(output.len()) {
            Some(id) => {
                workbook.book.add_sheet_as(*id, &name)?;
                *id
            }
            None => workbook.book.add_sheet(&name)?,
        };
        let relationship = tree
            .attribute_ns(node, ns::REL, "id")
            .and_then(|id| relationships.iter().find(|known| known.id == id));
        let is_worksheet = relationship.is_some_and(|known| known.is_kind("worksheet"));
        let mut layout = SheetLayout::new(id);
        layout.visibility = match tree.attribute(node, "state").as_deref() {
            Some("hidden") => SheetVisibility::Hidden,
            Some("veryHidden") => SheetVisibility::VeryHidden,
            _ => SheetVisibility::Visible,
        };
        if !is_worksheet {
            layout.visibility = SheetVisibility::VeryHidden;
            notices.push(Phrase::new(
                "Листы диаграмм и макросов сохраняются, но не показываются",
                "Chart sheets and macro sheets are preserved but not shown",
            ));
        }
        workbook.layouts.push(layout);
        output.push(SheetPart {
            id,
            name: name.into_owned(),
            part: relationship
                .map(|known| known.target.clone())
                .unwrap_or_default(),
            is_worksheet,
            filter: None,
            rules: Vec::new(),
            validations: Vec::new(),
            print: Default::default(),
            protection: None,
            scenarios: Vec::new(),
            links: Vec::new(),
            comments: Vec::new(),
            pictures: Vec::new(),
            figures: Vec::new(),
            charts: Vec::new(),
            tables: Vec::new(),
            pivots: Vec::new(),
            slicers: Vec::new(),
            rewrite_filter: false,
        });
    }
    Ok(output)
}

/// Адрес ячейки по атрибуту `r` или по порядку, если атрибута нет.
pub(crate) fn position(reference: Option<&str>, row: u32, next_column: u32) -> Cell {
    reference
        .and_then(Cell::parse)
        .unwrap_or(Cell::new(row, next_column))
}

/// Ширина цифры шрифта, которым набран первый формат книги.
pub fn digit(workbook: &Workbook) -> f64 {
    let usual = workbook.formats.first().cloned().unwrap_or_default();
    crate::units::digit(&usual.font, usual.size)
}
