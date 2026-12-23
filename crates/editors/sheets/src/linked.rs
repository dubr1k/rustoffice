//! Диаграммы, рисунки, фигуры, условное форматирование, проверка данных, гиперссылки и
//! примечания: то, что ссылается на ячейки вне самих ячеек и меняется вместе со
//! структурой книги.

use ro_calc::SheetId;

use crate::sheet_list::rewrite_chart;
use crate::{
    ChartObject, ConditionalRule, Hyperlink, PivotSource, PivotTable, Scenario, SheetComment,
    SheetFigure, SheetLayout, SheetPicture, Slicer, StructureChange, Validation, Workbook,
};

/// Состояние до правки, которое обратная правка вернёт целиком.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Linked {
    sheets: Vec<Saved>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Saved {
    sheet: SheetId,
    charts: Vec<ChartObject>,
    rules: Vec<ConditionalRule>,
    validations: Vec<Validation>,
    links: Vec<Hyperlink>,
    comments: Vec<SheetComment>,
    pictures: Vec<SheetPicture>,
    figures: Vec<SheetFigure>,
    pivots: Vec<PivotTable>,
    slicers: Vec<Slicer>,
    scenarios: Vec<Scenario>,
}

impl Workbook {
    pub(crate) fn linked(&self) -> Linked {
        let is_empty = |layout: &SheetLayout| {
            layout.charts.is_empty()
                && layout.rules.is_empty()
                && layout.validations.is_empty()
                && layout.links.is_empty()
                && layout.comments.is_empty()
                && layout.pictures.is_empty()
                && layout.figures.is_empty()
                && layout.pivots.is_empty()
                && layout.slicers.is_empty()
                && layout.scenarios.is_empty()
        };
        let layouts = self.layouts.iter();
        Linked {
            sheets: layouts
                .filter(|layout| !is_empty(layout))
                .map(|layout| Saved {
                    sheet: layout.id,
                    charts: layout.charts.clone(),
                    rules: layout.rules.clone(),
                    validations: layout.validations.clone(),
                    links: layout.links.clone(),
                    comments: layout.comments.clone(),
                    pictures: layout.pictures.clone(),
                    figures: layout.figures.clone(),
                    pivots: layout.pivots.clone(),
                    slicers: layout.slicers.clone(),
                    scenarios: layout.scenarios.clone(),
                })
                .collect(),
        }
    }

    pub(crate) fn restore_linked(&mut self, linked: &Linked) {
        for saved in &linked.sheets {
            if let Some(layout) = self.layout_mut(saved.sheet) {
                layout.charts.clone_from(&saved.charts);
                layout.rules.clone_from(&saved.rules);
                layout.validations.clone_from(&saved.validations);
                layout.links.clone_from(&saved.links);
                layout.comments.clone_from(&saved.comments);
                layout.pictures.clone_from(&saved.pictures);
                layout.figures.clone_from(&saved.figures);
                layout.pivots.clone_from(&saved.pivots);
                layout.slicers.clone_from(&saved.slicers);
                layout.scenarios.clone_from(&saved.scenarios);
            }
        }
    }

    pub(crate) fn rewrite_linked(&mut self, change: &StructureChange) {
        let Self { book, layouts, .. } = self;
        if let StructureChange::Delete { sheet, .. } = change {
            let left = layouts.iter().filter(|layout| layout.id != *sheet);
            let left: Vec<_> = left.flat_map(|own| &own.pivots).map(|own| own.id).collect();
            let charts = layouts.iter_mut().flat_map(|layout| &mut layout.charts);
            let is_lost = |own: &&mut ChartObject| own.pivot.is_some_and(|id| !left.contains(&id));
            charts.filter(is_lost).for_each(ChartObject::unlink);
            for layout in &mut *layouts {
                crate::slicer::release(&mut layout.slicers, &|id| left.contains(&id));
            }
        }
        for layout in layouts {
            let home = book.sheet(layout.id).map(|sheet| sheet.name.clone());
            follow_layout(layout, &home.unwrap_or_default(), change);
        }
    }
}

/// Объекты одного листа с именем `home` после правки структуры.
pub(crate) fn follow_layout(layout: &mut SheetLayout, home: &str, change: &StructureChange) {
    for object in &mut layout.charts {
        rewrite_chart(object, (layout.id, home), change);
    }
    follow_rules(layout, home, change);
    let links = std::mem::take(&mut layout.links).into_iter();
    let links = links.filter_map(|link| link.follow((layout.id, home), change));
    layout.links = links.collect();
    let StructureChange::Cells { sheet, edit, .. } = change else {
        return;
    };
    for pivot in &mut layout.pivots {
        follow_source(&mut pivot.source, *sheet, *edit);
    }
    if *sheet == layout.id {
        crate::comment::shift(&mut layout.comments, *edit);
        crate::scenario::shift(&mut layout.scenarios, *edit);
        for own in &mut layout.pictures {
            crate::anchors::move_anchor(&mut own.anchor, own.placement, *edit);
        }
        for own in &mut layout.slicers {
            crate::anchors::move_anchor(&mut own.anchor, own.placement, *edit);
        }
        for own in &mut layout.figures {
            crate::anchors::move_anchor(&mut own.anchor, own.placement, *edit);
        }
    }
}

/// Источник сводной сдвигается вместе с данными. Удалённый целиком остаётся
/// без адреса: обновление сообщит об этом.
fn follow_source(source: &mut PivotSource, sheet: SheetId, edit: ro_calc::syntax::StructureEdit) {
    if let PivotSource::Cells { sheet: home, range } = source
        && *home == sheet
    {
        match edit.range(*range) {
            Some(moved) => *range = moved,
            None => *source = PivotSource::Outside,
        }
    }
}

/// Правила листа с именем `home` после правки структуры.
pub(crate) fn follow_rules(layout: &mut SheetLayout, home: &str, change: &StructureChange) {
    let home = (layout.id, home);
    let rules = std::mem::take(&mut layout.rules).into_iter();
    layout.rules = rules.filter_map(|rule| rule.follow(home, change)).collect();
    let known = std::mem::take(&mut layout.validations).into_iter();
    layout.validations = known.filter_map(|own| own.follow(home, change)).collect();
}
