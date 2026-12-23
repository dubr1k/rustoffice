//! Повтор изменений структуры в исходных частях книги.
//!
//! Модель уже сдвинула ячейки и ссылки. Здесь то же происходит с файлом:
//! строками, столбцами, объектами и формулами вне ячеек. Формулы ячеек не
//! трогаются: их сверит и заменит обычная запись листа.

mod barriers;
mod book;
mod context;
mod drawings;
mod layout;
mod links;
mod list;
mod locks;
mod notes;
mod rows;
mod rules;
mod sheet;
mod tables;
mod threads;
mod track;

pub(crate) use locks::Inspector;

use ro_codecs::Patch;
use ro_opc::{Package, ns};
use ro_sheets::StructureChange;

use crate::XlsxError;
use crate::read::SheetPart;
use context::Context;

/// Замены по частям пакета.
type Patches = Vec<(String, Patch)>;

/// Пакет, каким он стал бы, если бы изменения выполнили сразу в файле, и его
/// листы. Журнал повторяется по шагам: правки ячеек и имён подряд — за один
/// проход, а каждая правка состава книги отдельно.
pub(crate) fn transform(
    source: &Package,
    main: &str,
    sheets: &[SheetPart],
    changes: &[StructureChange],
) -> Result<(Package, Vec<SheetPart>), XlsxError> {
    let mut package = source.clone();
    let mut sheets = sheets.to_vec();
    for run in changes.chunk_by(|a, b| !list::is_list(a) && !list::is_list(b)) {
        // Удаление листа сначала обновляет ссылки во всех частях.
        if !matches!(
            run,
            [StructureChange::Add { .. }
                | StructureChange::Copy { .. }
                | StructureChange::Move { .. }]
        ) {
            match run.iter().all(is_sort) {
                true => carry(&mut package, &sheets, run)?,
                false => follow(&mut package, main, &sheets, run)?,
            }
            let context = Context::new(run, &sheets);
            let names: Vec<String> = sheets
                .iter()
                .map(|part| context.new_name(part.id).to_owned())
                .collect();
            for (part, name) in sheets.iter_mut().zip(names) {
                part.name = name;
            }
        }
        if let [change] = run
            && list::is_list(change)
        {
            list::apply(&mut package, main, &mut sheets, change)?;
        }
    }
    // Порядок расчёта описывает прежние адреса, Excel строит его заново.
    if let Some(order) = package.related(main, "calcChain")?
        && package.contains(&order)
    {
        package.remove_part(main, &order)?;
    }
    Ok((package, sheets))
}

fn is_sort(change: &StructureChange) -> bool {
    matches!(change, StructureChange::Sort { .. })
}

/// Нужно ли повторять журнал в исходных частях. Ячейки после сортировки
/// найдёт обычное сравнение, а примечания и гиперссылки модель не хранит.
pub(crate) fn is_needed(
    source: &Package,
    sheets: &[SheetPart],
    changes: &[StructureChange],
) -> Result<bool, XlsxError> {
    if !changes.iter().all(is_sort) {
        return Ok(true);
    }
    for part in sheets {
        let is_sorted = |change: &StructureChange| matches!(change, StructureChange::Sort { sheet, .. } if *sheet == part.id);
        if !part.is_worksheet || !changes.iter().any(is_sorted) {
            continue;
        }
        let relationships = source.relationships(&part.part)?;
        if relationships.iter().any(notes::is_attached) {
            return Ok(true);
        }
        let tree = source.xml(&part.part)?;
        if tree.child(tree.root(), ns::SHEET, "hyperlinks").is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Переставляет вслед за строками то, что привязано к ячейкам. Остальные части
/// сортировка не меняет, даже если в них есть непонятные формулы.
fn carry(
    package: &mut Package,
    sheets: &[SheetPart],
    changes: &[StructureChange],
) -> Result<(), XlsxError> {
    let source = &*package;
    let context = Context::new(changes, sheets);
    let mut patches = Patches::new();
    for part in sheets.iter().filter(|part| part.is_worksheet) {
        if context.track(part.id).is_still() || !source.contains(&part.part) {
            continue;
        }
        let tree = source.xml(&part.part)?;
        patches.push((part.part.clone(), sheet::carry(&context, part.id, &tree)?));
        patches.extend(notes::patches(&context, source, part)?);
    }
    for (part, patch) in patches {
        package.patch(&part, patch)?;
    }
    Ok(())
}

/// Обновляет адреса и имена листов во всех частях книги.
fn follow(
    package: &mut Package,
    main: &str,
    sheets: &[SheetPart],
    changes: &[StructureChange],
) -> Result<(), XlsxError> {
    let source = &*package;
    let context = Context::new(changes, sheets);
    let mut patches = book::patches(&context, source, main, &source.xml(main)?)?;
    for part in sheets.iter().filter(|part| source.contains(&part.part)) {
        if part.is_worksheet {
            let tree = source.xml(&part.part)?;
            patches.push((part.part.clone(), sheet::patch(&context, part.id, &tree)?));
            patches.extend(tables::patches(&context, source, part)?);
            patches.extend(notes::patches(&context, source, part)?);
        }
        patches.extend(drawings::patches(&context, source, part)?);
    }
    for (part, patch) in patches {
        package.patch(&part, patch)?;
    }
    Ok(())
}
