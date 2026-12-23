//! Что не даёт менять структуру книги. Причины ищутся при открытии, чтобы
//! отказ появился до правки, а не при сохранении.

use ro_codecs::xml::XmlTree;
use ro_i18n::Phrase;
use ro_opc::{Package, Relationship};
use ro_sheets::{LockScope, SortBarrier, StructureLock};

use super::context::Context;
use super::{barriers, book, drawings, sheet, tables};
use crate::XlsxError;
use crate::read::SheetPart;

pub(super) const DAMAGED: Phrase = Phrase::new(
    "часть книги, которую не удалось прочитать",
    "a part of the workbook that could not be read",
);
pub(super) const CONTROLS: Phrase = Phrase::new(
    "элементы управления или вставленные объекты, связанные с ячейками",
    "form controls or embedded objects linked to cells",
);
pub(super) const PIVOT: Phrase =
    Phrase::new("сводная таблица на листе", "a pivot table on the sheet");
const PIVOT_CHART: Phrase = Phrase::new(
    "сводная диаграмма, которая помнит имя листа",
    "a pivot chart that remembers the sheet name",
);
const COPIED: Phrase = Phrase::new(
    "объект листа, который RustOffice не умеет копировать",
    "a sheet object that RustOffice cannot copy",
);
const CHART_SHEET: Phrase = Phrase::new("лист диаграммы или макросов", "a chart or macro sheet");
const SHARED: Phrase = Phrase::new(
    "журнал исправлений общей книги",
    "the change log of a shared workbook",
);
const LIVE_DATA: Phrase = Phrase::new("данные реального времени (RTD)", "real-time data (RTD)");
pub(super) const SPECIAL: Phrase = Phrase::new(
    "личные представления или привязки XML на листе",
    "custom views or XML mappings on the sheet",
);

/// Помехи для правки структуры и для сортировки.
pub(crate) struct Found {
    pub locks: Vec<StructureLock>,
    pub barriers: Vec<SortBarrier>,
}

/// Проверяет части по мере чтения книги.
pub(crate) struct Inspector<'a> {
    source: &'a Package,
    context: Context<'a>,
    locks: Vec<StructureLock>,
    barriers: Vec<SortBarrier>,
}

impl<'a> Inspector<'a> {
    pub fn new(source: &'a Package, sheets: &'a [SheetPart]) -> Self {
        Self {
            source,
            context: Context::new(&[], sheets),
            locks: Vec::new(),
            barriers: Vec::new(),
        }
    }

    fn add(&mut self, sheet: Option<&SheetPart>, scope: LockScope, reason: Phrase) {
        let lock = StructureLock {
            sheet: sheet.map(|sheet| sheet.id),
            scope,
            reason,
        };
        if !self.locks.contains(&lock) {
            self.locks.push(lock);
        }
    }

    /// Ссылки элементов управления не обновляются. Новый лист и перестановка их
    /// не задевают: лист в них назван по имени.
    fn controls(&mut self) {
        for scope in [
            LockScope::Cells,
            LockScope::Names,
            LockScope::Copy,
            LockScope::Remove,
        ] {
            self.add(None, scope, CONTROLS);
        }
    }

    /// Прогон без изменений находит формулы и области, которые не обновить.
    fn rehearse<T>(&mut self, result: Result<T, XlsxError>) {
        match result {
            Ok(_) => {}
            Err(XlsxError::Unsupported(reason)) => self.add(None, LockScope::Everything, reason),
            Err(_) => self.add(None, LockScope::Everything, DAMAGED),
        }
    }

    /// `pivots` и `charts` — сколько сводных и сводных диаграмм листа прочитано.
    /// За ними следит сама модель.
    pub fn sheet(
        &mut self,
        part: &SheetPart,
        tree: &XmlTree,
        (pivots, charts): (usize, usize),
    ) -> Result<(), XlsxError> {
        let relationships = self.source.relationships(&part.part)?;
        let all = relationships.iter().filter(|own| own.is_kind("pivotTable"));
        let has_unknown = all.count() > pivots;
        self.rehearse(sheet::patch(&self.context, part.id, tree));
        self.rehearse(tables::patches(&self.context, self.source, part));
        self.objects(part, charts)?;
        self.barriers
            .extend(barriers::barriers(self.source, part, tree, has_unknown)?);
        for node in tree.elements(tree.root()) {
            match tree.local_name(node) {
                "controls" | "oleObjects" => self.controls(),
                "customSheetViews" | "webPublishItems" | "smartTags" => {
                    self.add(Some(part), LockScope::Cells, SPECIAL);
                    self.add(Some(part), LockScope::Copy, SPECIAL);
                }
                _ => {}
            }
        }
        for relationship in relationships {
            if relationship.is_kind("pivotTable") && !has_unknown {
                continue;
            }
            self.contents(part, &relationship);
            if relationship.is_kind("pivotTable") {
                self.add(Some(part), LockScope::Cells, PIVOT);
            } else if relationship.is_kind("tableSingleCells") {
                self.add(Some(part), LockScope::Cells, SPECIAL);
            } else if relationship.is_kind("ctrlProp") || relationship.is_kind("control") {
                self.controls();
            } else if relationship.is_kind("vmlDrawing") {
                match self.source.xml(&relationship.target) {
                    Ok(tree) if has_controls(&tree) => {
                        self.controls();
                    }
                    Ok(_) => {}
                    Err(_) => self.add(Some(part), LockScope::Cells, DAMAGED),
                }
            }
        }
        Ok(())
    }

    /// Можно ли скопировать или удалить лист вместе с этой частью.
    fn contents(&mut self, part: &SheetPart, relationship: &Relationship) {
        let is_any = |kinds: &[&str]| kinds.iter().any(|kind| relationship.is_kind(kind));
        // На эти части ссылается и сама книга.
        let is_bound = is_any(&["pivotTable", "slicer", "timeline", "queryTable"]);
        if is_bound {
            let reason = match relationship.is_kind("pivotTable") {
                true => PIVOT,
                false => SPECIAL,
            };
            self.add(Some(part), LockScope::Remove, reason);
            self.add(Some(part), LockScope::Copy, reason);
        } else if !is_any(&[
            "drawing",
            "comments",
            "threadedComment",
            "vmlDrawing",
            "table",
            "image",
            "hyperlink",
            "printerSettings",
        ]) {
            self.add(Some(part), LockScope::Copy, COPIED);
        }
        if relationship.is_kind("table") {
            let linked = self.source.relationships(&relationship.target);
            if linked.is_ok_and(|known| !known.is_empty()) {
                self.add(Some(part), LockScope::Remove, SPECIAL);
                self.add(Some(part), LockScope::Copy, SPECIAL);
            }
        }
    }

    fn objects(&mut self, part: &SheetPart, charts: usize) -> Result<(), XlsxError> {
        self.rehearse(drawings::patches(&self.context, self.source, part));
        let Some(drawing) = self.source.related(&part.part, "drawing")? else {
            return Ok(());
        };
        let relationships = self.source.relationships(&drawing)?;
        let is_linked = |known: &&Relationship| {
            let tree = self.source.xml(&known.target);
            known.is_kind("chart")
                && tree.is_ok_and(|tree| ro_drawing::chart::pivot_source(&tree).is_some())
        };
        if relationships.iter().filter(is_linked).count() > charts {
            self.add(None, LockScope::Names, PIVOT_CHART);
        }
        Ok(())
    }

    /// Части книги и листы без ячеек.
    pub fn finish(mut self, main: &str, tree: &XmlTree) -> Result<Found, XlsxError> {
        let sheets = self.context.sheets();
        for part in sheets.iter().filter(|part| !part.is_worksheet) {
            // Окно такой лист не показывает.
            self.add(Some(part), LockScope::Sheets, CHART_SHEET);
            self.add(Some(part), LockScope::Copy, CHART_SHEET);
            if self.source.contains(&part.part) {
                self.objects(part, 0)?;
            }
        }
        self.rehearse(book::patches(&self.context, self.source, main, tree));
        for relationship in self.source.relationships(main)? {
            if relationship.is_kind("revisionHeaders") {
                self.add(None, LockScope::Everything, SHARED);
            } else if relationship.is_kind("volatileDependencies") {
                self.add(None, LockScope::Everything, LIVE_DATA);
            }
        }
        Ok(Found {
            locks: self.locks,
            barriers: self.barriers,
        })
    }
}

/// Есть ли в VML что-нибудь кроме примечаний.
fn has_controls(tree: &XmlTree) -> bool {
    tree.descendants(tree.root()).any(|node| {
        tree.local_name(node) == "ClientData"
            && tree.attribute(node, "ObjectType").as_deref() != Some("Note")
    })
}
