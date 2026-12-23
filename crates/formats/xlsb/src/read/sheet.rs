//! Лист с ячейками.

use ro_codecs::bytes::Bytes;

use crate::context::Context;
use crate::font::Font;
use crate::lost::{Loss, Lost};
use crate::read::cells::Cells;
use crate::record::{Fields, Records};
use crate::rules;
use crate::xml::{Tag, close, root};
use crate::{XlsbError, filter, ids, page, protection, validation, view};

/// Всё, что нужно листу от книги.
pub struct Source<'a> {
    pub context: &'a Context,
    pub fonts: &'a [Font],
    pub dynamic: &'a [bool],
    /// Номер листа в книге.
    pub index: usize,
    /// Связи, цели которых остались в файле.
    pub relations: &'a [String],
}

impl Source<'_> {
    pub fn keeps(&self, id: &str) -> bool {
        self.relations.iter().any(|own| own == id)
    }

    /// Тег со связью, если её цель перенесена.
    pub fn link(&self, name: &'static str, mut input: Bytes) -> String {
        let id = input.string().unwrap_or_default();
        let mut output = String::new();
        if self.keeps(&id) {
            Tag::new(name).text("r:id", &id).empty(&mut output);
        }
        output
    }
}

/// Куски листа. В разметке их порядок задан схемой, поэтому они собираются
/// отдельно.
#[derive(Default)]
struct Pieces {
    properties: String,
    dimension: String,
    views: String,
    defaults: String,
    columns: String,
    calculation: String,
    protection: String,
    ranges: String,
    filter: String,
    merges: String,
    rules: String,
    validations: String,
    links: String,
    options: String,
    margins: String,
    setup: String,
    header: String,
    row_breaks: String,
    column_breaks: String,
    drawing: String,
    legacy: String,
    legacy_header: String,
    background: String,
    tables: String,
}

/// Счётчики списков листа.
#[derive(Default)]
struct Counts {
    merges: u32,
    validations: u32,
    tables: u32,
    /// Разрывы строк и столбцов: все и поставленные вручную.
    breaks: [(u32, u32); 2],
}

pub fn read(
    part: &str,
    data: &[u8],
    source: &Source,
    lost: &mut Lost,
) -> Result<String, XlsbError> {
    let context = source.context;
    let mut cells = Cells::new(context, source.fonts, source.dynamic, source.index);
    let mut pieces = Pieces::default();
    let mut counts = Counts::default();
    let mut rules = rules::Reader::default();
    let mut is_column_break = false;
    // Отпечаток пароля и длинный перечень записаны перед тем, к чему
    // относятся.
    let (mut hash, mut list) = (None, None);
    for record in Records::open(part, data)? {
        if cells.record(record, lost)
            || rules.record(record, context, lost, &mut pieces.rules)
            || filter::read(record, &mut pieces.filter)
        {
            continue;
        }
        let mut input = record.data;
        match record.id {
            ids::SHEET_PROPERTIES => {
                pieces.properties = view::read_properties(input).unwrap_or_default();
            }
            ids::DIMENSION => {
                if let Some(range) = input.range() {
                    Tag::new("dimension")
                        .with("ref", range)
                        .empty(&mut pieces.dimension);
                }
            }
            ids::BEGIN_VIEW => {
                let tag = view::read_view(input);
                let tag = tag.unwrap_or_else(|| Tag::new("sheetView").with("workbookViewId", 0));
                tag.open(&mut pieces.views);
            }
            ids::END_VIEW => close("sheetView", &mut pieces.views),
            ids::PANE => {
                view::read_pane(input, &mut pieces.views);
            }
            ids::SELECTION => {
                view::read_selection(input, &mut pieces.views);
            }
            ids::SHEET_DEFAULTS => {
                view::read_defaults(input, &mut pieces.defaults);
            }
            ids::COLUMN => {
                view::read_column(input, &mut pieces.columns);
            }
            ids::SHEET_CALCULATION => {
                if input.u8().is_some_and(|flags| flags & 1 != 0) {
                    pieces.calculation = "<sheetCalcPr fullCalcOnLoad=\"1\"/>".to_owned();
                }
            }
            ids::SHEET_PROTECTION_ISO => hash = protection::read_sheet_hash(input),
            ids::SHEET_PROTECTION => {
                pieces.protection = protection::read_sheet(input, hash.take()).unwrap_or_default();
            }
            ids::RANGE_PROTECTION_ISO => hash = protection::read_range_hash(input),
            ids::RANGE_PROTECTION => {
                protection::read_range(input, hash.take(), &mut pieces.ranges);
            }
            ids::MERGE => {
                if let Some(range) = input.range() {
                    Tag::new("mergeCell")
                        .with("ref", range)
                        .empty(&mut pieces.merges);
                    counts.merges += 1;
                }
            }
            ids::VALIDATION_LIST => list = input.string(),
            ids::VALIDATION | ids::VALIDATION_14 => {
                let output = &mut pieces.validations;
                let done = if record.id == ids::VALIDATION {
                    validation::read(input, list.take(), context, output)
                } else {
                    validation::read_future(input, context, output)
                };
                match done {
                    Some(()) => counts.validations += 1,
                    None => lost.add(Loss::Validation),
                }
            }
            ids::HYPERLINK => {
                hyperlink(input, source, &mut pieces.links);
            }
            ids::PRINT_OPTIONS => {
                pieces.options = page::read_options(input).unwrap_or_default();
            }
            ids::MARGINS => pieces.margins = page::read_margins(input).unwrap_or_default(),
            ids::PAGE_SETUP => {
                let setup = page::read_setup(input, |id| source.keeps(id));
                pieces.setup = setup.unwrap_or_default();
            }
            ids::BEGIN_HEADER => pieces.header = page::read_header(input).unwrap_or_default(),
            ids::BEGIN_ROW_BREAKS => is_column_break = false,
            ids::BEGIN_COLUMN_BREAKS => is_column_break = true,
            ids::BREAK => {
                let output = if is_column_break {
                    &mut pieces.column_breaks
                } else {
                    &mut pieces.row_breaks
                };
                if let Some(is_manual) = page::read_break(input, output) {
                    let (all, manual) = &mut counts.breaks[usize::from(is_column_break)];
                    *all += 1;
                    *manual += u32::from(is_manual);
                }
            }
            ids::DRAWING => pieces.drawing = source.link("drawing", input),
            ids::LEGACY_DRAWING => pieces.legacy = source.link("legacyDrawing", input),
            ids::LEGACY_HEADER_DRAWING => {
                pieces.legacy_header = source.link("legacyDrawingHF", input);
            }
            ids::BACKGROUND => pieces.background = source.link("picture", input),
            ids::TABLE_PART => {
                let table = source.link("tablePart", input);
                counts.tables += u32::from(!table.is_empty());
                pieces.tables.push_str(&table);
            }
            ids::BEGIN_OBJECTS | ids::BEGIN_CONTROLS => lost.add(Loss::Control),
            ids::BEGIN_SCENARIOS => lost.add(Loss::Scenario),
            ids::BEGIN_CUSTOM_VIEWS => lost.add(Loss::CustomView),
            ids::BEGIN_SPARKLINES => lost.add(Loss::Sparkline),
            ids::RULE_14 => lost.add(Loss::RuleDetail),
            _ => {}
        }
    }
    let cells = cells.finish(lost);
    Ok(assemble(pieces, &counts, &cells))
}

fn hyperlink(mut input: Bytes, source: &Source, output: &mut String) -> Option<()> {
    let range = input.range()?;
    let relation = input.string()?;
    let (location, tip, display) = (input.string()?, input.string()?, input.string()?);
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let is_kept = source.keeps(&relation);
    if !is_kept && location.is_empty() {
        return None;
    }
    Tag::new("hyperlink")
        .with("ref", range)
        .maybe_text("r:id", is_kept.then_some(relation.as_str()))
        .maybe_text("location", known(&location).as_deref())
        .maybe_text("tooltip", known(&tip).as_deref())
        .maybe_text("display", known(&display).as_deref())
        .empty(output);
    Some(())
}

fn assemble(pieces: Pieces, counts: &Counts, cells: &str) -> String {
    let mut output = root("worksheet");
    let list = |name: &'static str, content: &str, count: Option<u32>, output: &mut String| {
        if !content.is_empty() {
            Tag::new(name).maybe("count", count).around(content, output);
        }
    };
    output.push_str(&pieces.properties);
    output.push_str(&pieces.dimension);
    list("sheetViews", &pieces.views, None, &mut output);
    output.push_str(&pieces.defaults);
    list("cols", &pieces.columns, None, &mut output);
    output.push_str(cells);
    output.push_str(&pieces.calculation);
    output.push_str(&pieces.protection);
    list("protectedRanges", &pieces.ranges, None, &mut output);
    output.push_str(&pieces.filter);
    list(
        "mergeCells",
        &pieces.merges,
        Some(counts.merges),
        &mut output,
    );
    output.push_str(&pieces.rules);
    output.push_str(&validation::wrap(&pieces.validations, counts.validations));
    list("hyperlinks", &pieces.links, None, &mut output);
    output.push_str(&pieces.options);
    output.push_str(&pieces.margins);
    output.push_str(&pieces.setup);
    output.push_str(&pieces.header);
    for (name, content, counts) in [
        ("rowBreaks", &pieces.row_breaks, counts.breaks[0]),
        ("colBreaks", &pieces.column_breaks, counts.breaks[1]),
    ] {
        output.push_str(&page::write_breaks(name, content, counts));
    }
    output.push_str(&pieces.drawing);
    output.push_str(&pieces.legacy);
    output.push_str(&pieces.legacy_header);
    output.push_str(&pieces.background);
    list(
        "tableParts",
        &pieces.tables,
        Some(counts.tables),
        &mut output,
    );
    close("worksheet", &mut output);
    output
}
