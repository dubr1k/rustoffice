//! Списки.

use ro_codecs::xml::NodeId;
use ro_manuscript::{Block, Level, List, MAX_DEPTH, Marker, TextLook};
use ro_odf::units::twips;
use ro_odf::{Part, Scope};

use super::{Place, Reader, look};

/// Место абзаца в списке.
#[derive(Debug, Clone, Copy)]
pub(super) struct Item {
    pub list: usize,
    pub level: u8,
    /// Первый абзац пункта стоит с номером, остальные без него.
    pub has_marker: bool,
}

/// Список, внутри которого лежит вложенный.
#[derive(Clone)]
pub(super) struct Outer {
    style: String,
    list: usize,
    level: u8,
}

impl Reader<'_> {
    pub(super) fn list(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        outer: Option<Outer>,
        blocks: &mut Vec<Block>,
    ) {
        if place.depth > MAX_DEPTH {
            return;
        }
        let part = place.part;
        let own = part.attribute(node, "text:style-name");
        let level = outer
            .as_ref()
            .map_or(0, |outer| (outer.level + 1).min(List::LEVELS - 1));
        let style = own
            .or_else(|| outer.as_ref().map(|outer| outer.style.clone()))
            .or_else(|| self.style_of_items(place, node))
            .unwrap_or_default();
        let continued = part.attribute(node, "text:continue-list");
        let continued = continued.and_then(|name| self.lists.get(&name).copied());
        let same = part.flag(node, "text:continue-numbering");
        let same = same.then(|| self.last_lists.get(&style).copied()).flatten();
        let nested = outer.filter(|outer| outer.style == style);
        let mut list = match nested.map(|outer| outer.list).or(continued).or(same) {
            Some(list) => list,
            None => self.new_list(place.scope, &style),
        };
        if let Some(id) = part.attribute(node, "xml:id") {
            self.lists.insert(id, list);
        }
        let mut is_fresh = true;
        for child in part.elements(node) {
            let is_header = part.is(child, "text:list-header");
            if !is_header && !part.is(child, "text:list-item") {
                continue;
            }
            if let Some(start) = part.number(child, "text:start-value") {
                list = self.restart(list, level, start, is_fresh);
            }
            is_fresh &= is_header;
            let mut has_marker = !is_header;
            for inner in part.elements(child) {
                let item = Item {
                    list,
                    level,
                    has_marker,
                };
                match part.name(inner) {
                    ("text", "p" | "h") => {
                        self.paragraph(place, inner, Some(item), blocks);
                        has_marker = false;
                    }
                    ("text", "list") => {
                        let outer = Outer {
                            style: style.clone(),
                            list,
                            level,
                        };
                        self.list(
                            Place {
                                depth: place.depth + 1,
                                ..place
                            },
                            inner,
                            Some(outer),
                            blocks,
                        );
                    }
                    ("table", "table") => self.table(place.inside(), inner, blocks),
                    _ => {}
                }
            }
        }
        self.last_lists.insert(style, list);
    }

    /// Стиль списка может стоять в стиле абзаца первого пункта.
    fn style_of_items(&self, place: Place<'_>, node: NodeId) -> Option<String> {
        let part = place.part;
        let item = part.elements(node).next()?;
        let paragraph = part.child(item, "text:p");
        let paragraph = paragraph.or_else(|| part.child(item, "text:h"))?;
        let name = part.attribute(paragraph, "text:style-name")?;
        let sheet = &self.file.styles;
        let mut lineage = sheet.lineage(place.scope, "paragraph", &name);
        let own = lineage.find_map(|style| style.own("style:list-style-name"))?;
        (!own.is_empty()).then(|| own.to_owned())
    }

    fn new_list(&mut self, scope: Scope, style: &str) -> usize {
        let sheet = &self.file.styles;
        let found = sheet.find(scope, "list-style", style);
        let list = found.map(|found| self.levels(sheet.part(found.scope), found.scope, found.node));
        self.output
            .lists
            .push(list.unwrap_or_else(|| List::simple(false)));
        self.output.lists.len() - 1
    }

    /// Нумерация заголовков.
    pub(super) fn outline(&mut self) {
        let sheet = &self.file.styles;
        let scope = sheet.common_scope();
        let part = sheet.part(scope);
        let sections = part.children(part.root(), "office:styles");
        let mut nodes = sections.flat_map(|node| part.children(node, "text:outline-style"));
        let Some(node) = nodes.next() else {
            return;
        };
        let list = self.levels(part, scope, node);
        if list.levels.iter().any(|level| level.marker != Marker::None) {
            self.output.lists.push(list);
            self.outline = Some(self.output.lists.len() - 1);
        }
    }

    fn levels(&self, part: &Part, scope: Scope, node: NodeId) -> List {
        let blank = Level {
            marker: Marker::None,
            start: 1,
            ..Level::default()
        };
        let mut list = List {
            levels: vec![blank; usize::from(List::LEVELS)],
        };
        for child in part.elements(node) {
            let ("text", kind) = part.name(child) else {
                continue;
            };
            let number = part.number(child, "text:level").unwrap_or(1);
            let place = usize::try_from(number - 1).unwrap_or(usize::MAX);
            if let Some(level) = list.levels.get_mut(place) {
                *level = self.level(part, scope, child, kind, place);
            }
        }
        list
    }

    fn level(&self, part: &Part, scope: Scope, node: NodeId, kind: &str, place: usize) -> Level {
        let get = |name: &str| part.attribute(node, name);
        let mut level = Level {
            marker: Marker::None,
            start: get("text:start-value")
                .and_then(|start| start.parse().ok())
                .unwrap_or(1),
            ..Level::default()
        };
        let (before, after) = (get("style:num-prefix"), get("style:num-suffix"));
        match kind {
            "list-level-style-number" | "outline-level-style" => {
                let format = get("style:num-format").unwrap_or_default();
                level.marker = marker(&format);
                let shown = part.number(node, "text:display-levels").unwrap_or(1);
                let shown = usize::try_from(shown).unwrap_or(1).clamp(1, place + 1);
                let numbers = (place + 2 - shown..=place + 1).map(|number| format!("%{number}"));
                level.text = match level.marker {
                    Marker::None => String::new(),
                    _ => numbers.collect::<Vec<_>>().join("."),
                };
            }
            // Вместо рисунка маркера ставится обычная точка.
            _ => {
                level.marker = Marker::Bullet;
                let own = get("text:bullet-char").filter(|text| !text.is_empty());
                level.text = own.unwrap_or_else(|| "•".to_owned());
            }
        }
        level.text = [
            before.unwrap_or_default(),
            level.text,
            after.unwrap_or_default(),
        ]
        .concat();
        if let Some(properties) = part.child(node, "style:list-level-properties") {
            let own = |name: &str| part.attribute(properties, name);
            let label = part.child(properties, "style:list-level-label-alignment");
            let length = |value: Option<String>| value.as_deref().and_then(twips);
            match label {
                Some(label) => {
                    let length = |name: &str| length(part.attribute(label, name));
                    level.start_indent = length("fo:margin-left").unwrap_or_default();
                    level.first_indent = length("fo:text-indent").unwrap_or_default();
                }
                None => {
                    let width = length(own("text:min-label-width")).unwrap_or_default();
                    level.start_indent =
                        length(own("text:space-before")).unwrap_or_default() + width;
                    level.first_indent = -width;
                }
            }
        }
        let sheet = &self.file.styles;
        if let Some(name) = get("text:style-name")
            && let Some(style) = sheet.find(scope, "text", &name)
        {
            level.look = TextLook {
                style: None,
                ..look::text(sheet, style)
            };
        }
        level
    }

    /// Номер, с которого пункт начинается заново.
    fn restart(&mut self, list: usize, level: u8, start: i64, is_fresh: bool) -> usize {
        let start = u32::try_from(start).unwrap_or(1);
        let mut copy = self.output.lists[list].clone();
        if let Some(own) = copy.levels.get_mut(usize::from(level)) {
            if own.start == start && is_fresh {
                return list;
            }
            own.start = start;
        }
        self.output.lists.push(copy);
        self.output.lists.len() - 1
    }
}

fn marker(format: &str) -> Marker {
    match format {
        "1" => Marker::Decimal,
        "a" => Marker::LowerLetter,
        "A" => Marker::UpperLetter,
        "i" => Marker::LowerRoman,
        "I" => Marker::UpperRoman,
        "" => Marker::None,
        _ if format.starts_with("01") => Marker::PaddedDecimal,
        _ if format.starts_with('а') => Marker::RussianLower,
        _ if format.starts_with('А') => Marker::RussianUpper,
        _ => Marker::Decimal,
    }
}
