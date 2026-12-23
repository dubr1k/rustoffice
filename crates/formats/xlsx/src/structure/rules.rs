//! Правила с областью действия: условное форматирование, проверка данных,
//! разрешённые диапазоны и расширения листа, в том числе спарклайны.

use ro_calc::SheetId;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_sheets::SheetRule;

use super::context::{Context, LOST, join, moved, ranges, set, set_text};
use crate::XlsxError;

/// Где записана область правила.
#[derive(Clone, Copy)]
enum Area {
    Attribute,
    Element(NodeId),
}

/// Где записана формула правила.
#[derive(Clone, Copy)]
enum Slot {
    Text(NodeId),
    Value(NodeId),
}

pub(super) struct RuleWriter<'a> {
    pub context: &'a Context<'a>,
    pub sheet: SheetId,
    pub tree: &'a XmlTree,
}

impl RuleWriter<'_> {
    /// Обновляет правила внутри элемента. `true` означает, что вместе со своей
    /// областью исчез и сам элемент: удаляет его тот, кто вызвал.
    pub fn write(&self, node: NodeId, patch: &mut Patch) -> Result<bool, XlsxError> {
        let tree = self.tree;
        if let Some(area) = self.area(node) {
            return self.rule(node, area, patch);
        }
        if tree.local_name(node) == "f" {
            self.context.text(tree, node, Some(self.sheet), patch)?;
            return Ok(false);
        }
        let mut own = Patch::new();
        let (mut total, mut gone) = (0, 0);
        for child in tree.elements(node) {
            total += 1;
            if self.write(child, &mut own)? {
                gone += 1;
                own.delete(tree.span(child));
            }
        }
        // Группа спарклайнов без самих спарклайнов хранит одни настройки.
        let is_empty = gone == total || tree.local_name(node) == "sparklineGroup";
        if gone > 0 && is_empty {
            return Ok(true);
        }
        if gone > 0 && tree.attribute(node, "count").is_some() {
            set(tree, node, "count", &(total - gone).to_string(), &mut own);
        }
        patch.append(own);
        Ok(false)
    }

    fn area(&self, node: NodeId) -> Option<Area> {
        if self.tree.attribute(node, "sqref").is_some() {
            return Some(Area::Attribute);
        }
        let mut children = self.tree.elements(node);
        children
            .find(|child| self.tree.local_name(*child) == "sqref")
            .map(Area::Element)
    }

    fn rule(&self, node: NodeId, area: Area, patch: &mut Patch) -> Result<bool, XlsxError> {
        let tree = self.tree;
        let text = match area {
            Area::Attribute => tree
                .attribute(node, "sqref")
                .unwrap_or_default()
                .into_owned(),
            Area::Element(node) => tree.text(node),
        };
        let slots: Vec<Slot> = tree
            .descendants(node)
            .filter_map(|node| match tree.local_name(node) {
                "formula" | "formula1" | "formula2" if tree.elements(node).next().is_none() => {
                    Some(Slot::Text(node))
                }
                "f" => Some(Slot::Text(node)),
                "cfvo" if tree.attribute(node, "val").is_some() => Some(Slot::Value(node)),
                _ => None,
            })
            .collect();
        // Спарклайн читает ряд данных, его ссылка не зависит от места рисунка.
        if tree.local_name(node) == "sparkline" {
            let track = self.context.track(self.sheet);
            let Some(area_text) = moved(&text, &track)? else {
                return Ok(true);
            };
            self.set_area(node, area, &area_text, patch);
            for slot in slots {
                if let Slot::Text(node) = slot {
                    self.context.text(tree, node, Some(self.sheet), patch)?;
                }
            }
            return Ok(false);
        }
        // Ячейки правила удалили ещё до этого: оно ничего не проверяет.
        if text.trim() == LOST {
            return Ok(false);
        }
        let known = SheetRule {
            ranges: ranges(&text)?,
            formulas: slots.iter().map(|slot| self.formula(*slot)).collect(),
        };
        let updated = self.context.rule(&known, self.sheet)?;
        if updated.ranges.is_empty() {
            return Ok(!known.ranges.is_empty());
        }
        if updated.ranges != known.ranges {
            self.set_area(node, area, &join(&updated.ranges), patch);
        }
        for (slot, formula) in slots.into_iter().zip(&updated.formulas) {
            match slot {
                Slot::Text(node) => set_text(tree, node, formula, patch),
                Slot::Value(node) => set(tree, node, "val", formula, patch),
            }
        }
        Ok(false)
    }

    fn formula(&self, slot: Slot) -> String {
        match slot {
            Slot::Text(node) => self.tree.text(node),
            Slot::Value(node) => {
                let value = self.tree.attribute(node, "val");
                value.unwrap_or_default().into_owned()
            }
        }
    }

    fn set_area(&self, node: NodeId, area: Area, text: &str, patch: &mut Patch) {
        match area {
            Area::Attribute => set(self.tree, node, "sqref", text, patch),
            Area::Element(node) => set_text(self.tree, node, text, patch),
        }
    }
}
