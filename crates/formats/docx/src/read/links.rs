//! Отношения части документа и диаграммы со схемами, на которые она ссылается.

use std::collections::HashMap;

use ro_drawing::{Palette, chart, diagram};
use ro_opc::{Package, Relationship};
use ro_writer::{EmbeddedChart, Theme};

use crate::DocxError;

pub(crate) struct Links {
    pub relationships: Vec<Relationship>,
    /// Прочитанные диаграммы по номеру отношения.
    charts: HashMap<String, EmbeddedChart>,
    pub diagrams: diagram::Store,
}

impl Links {
    pub fn read(package: &Package, part: &str, theme: &Theme) -> Result<Self, DocxError> {
        let relationships = package.relationships(part)?;
        let mut charts = HashMap::new();
        let mut sources = chart::Sources::new(package);
        let palette = Palette::of(theme);
        for known in &relationships {
            if known.is_external() || !known.is_kind("chart") {
                continue;
            }
            // Нечитаемая диаграмма остаётся защищённым объектом.
            let look = package.xml(&known.target).ok();
            let look = look.and_then(|tree| chart::read(&tree, &palette));
            if let Some(mut look) = look {
                let source = sources.get(&known.target);
                if let Some(source) = source.as_deref() {
                    chart::apply_appearance(&mut look, source, &palette, package.limits());
                }
                charts.insert(known.id.clone(), EmbeddedChart { look, source });
            }
        }
        let diagrams = diagram::Store::new(package, &relationships);
        Ok(Self {
            diagrams,
            relationships,
            charts,
        })
    }

    /// Цель внутреннего отношения.
    pub fn target(&self, id: &str) -> Option<&str> {
        let mut known = self.relationships.iter();
        let known = known.find(|known| known.id == id && !known.is_external())?;
        Some(&known.target)
    }

    pub fn chart(&self, id: &str) -> Option<&EmbeddedChart> {
        self.charts.get(id)
    }
}
