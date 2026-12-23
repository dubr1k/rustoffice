//! Страницы, колонки и колонтитулы.

use ro_codecs::xml::NodeId;
use ro_manuscript::{Bands, Block, PageSetup, Section, Start};
use ro_odf::Style;
use ro_odf::units::twips;

use super::{Place, Reader};

impl Reader<'_> {
    /// Первая страница, если первый абзац не назвал свою.
    pub(super) fn first_page(&mut self, place: Place<'_>, body: NodeId) {
        let first = place.part.elements(body).find(|node| {
            place.part.is(*node, "text:p")
                || place.part.is(*node, "text:h")
                || place.part.is(*node, "table:table")
        });
        let named = first.and_then(|node| {
            let is_table = place.part.is(node, "table:table");
            self.asked(place, node, if is_table { "table" } else { "paragraph" })
        });
        let name = named.map_or_else(|| "Standard".to_owned(), |(name, _)| name);
        self.section = self.master(&name);
        self.master = name;
    }

    /// Образец страницы и номер, с которых начинается абзац или таблица.
    fn asked(
        &self,
        place: Place<'_>,
        node: NodeId,
        family: &'static str,
    ) -> Option<(String, Option<u32>)> {
        let attribute = match family {
            "table" => "table:style-name",
            _ => "text:style-name",
        };
        let name = place.part.attribute(node, attribute)?;
        let sheet = &self.file.styles;
        let mut lineage = sheet.lineage(place.scope, family, &name);
        let master = lineage.find_map(|style| style.own("style:master-page-name"))?;
        if master.is_empty() {
            return None;
        }
        let number = sheet
            .lineage(place.scope, family, &name)
            .find_map(|style| style.get(family, "style:page-number"));
        let number = number.and_then(|number| number.parse().ok());
        Some((master.to_owned(), number.filter(|number| *number > 0)))
    }

    /// Начинает раздел, если абзац просит другую страницу.
    pub(super) fn turn_for(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        family: &'static str,
        at: usize,
    ) {
        let Some((name, number)) = self.asked(place, node, family) else {
            return;
        };
        if at > 0 {
            let next = self.master(&name);
            self.turn(at, next);
            self.master = name;
        }
        self.section.number_from = number;
    }

    fn turn(&mut self, at: usize, next: Section) {
        let start = self.output.sections.last().map_or(0, |last| last.end);
        let mut done = std::mem::replace(&mut self.section, next);
        if at > start {
            done.end = at;
            self.output.sections.push(done);
        } else if self.section.start == Start::Continuous {
            // Пустой раздел перед колонками отдаёт им начало страницы.
            self.section.start = done.start;
            self.section.number_from = done.number_from;
        }
    }

    /// Раздел с колонками внутри страницы.
    pub(super) fn columns(&mut self, place: Place<'_>, node: NodeId, blocks: &mut Vec<Block>) {
        let name = place.part.attribute(node, "text:style-name");
        let sheet = &self.file.styles;
        let style = name.and_then(|name| sheet.find(place.scope, "section", &name));
        let (count, gap) = style.map_or((0, 0), |style| {
            self.column_count(style, "style:section-properties")
        });
        let hidden = place.part.attribute(node, "text:display");
        if hidden.as_deref() == Some("none") {
            self.notice(ro_i18n::Phrase::new(
                "Скрытые разделы показаны",
                "Hidden sections are shown",
            ));
        }
        if !place.is_top || count < 2 {
            return self.flow(place, node, blocks);
        }
        // Колонтитулы остаются от страницы: `None` значит «как раньше».
        let page = Section {
            headers: Bands::default(),
            footers: Bands::default(),
            number_from: None,
            start: Start::Continuous,
            ..self.section.clone()
        };
        let own = Section {
            columns: count,
            gap,
            ..page.clone()
        };
        let is_first = blocks.is_empty();
        let bands = (self.section.headers.clone(), self.section.footers.clone());
        self.turn(blocks.len(), own);
        if is_first {
            (self.section.headers, self.section.footers) = bands;
        }
        self.flow(place, node, blocks);
        self.turn(blocks.len(), page);
    }

    fn column_count(&self, style: &Style, group: &str) -> (u32, i32) {
        let part = self.file.styles.part(style.scope);
        let columns = part
            .child(style.node, group)
            .and_then(|node| part.child(node, "style:columns"));
        let Some(columns) = columns else {
            return (0, 0);
        };
        let count = part.number(columns, "fo:column-count").unwrap_or_default();
        let gap = part.attribute(columns, "fo:column-gap");
        // Старые файлы задают промежуток полями самих колонок.
        let edge = |name: &str| {
            let mut own = part.children(columns, "style:column");
            let size = own.find_map(|node| twips(&part.attribute(node, name)?))?;
            Some(size.saturating_mul(2))
        };
        let gap = gap.as_deref().and_then(twips).filter(|gap| *gap > 0);
        let gap = gap.or_else(|| edge("fo:end-indent"));
        (count.clamp(0, 45) as u32, gap.unwrap_or_default())
    }

    /// Раздел по образцу страницы.
    fn master(&mut self, name: &str) -> Section {
        let sheet = &self.file.styles;
        let scope = sheet.common_scope();
        let part = sheet.part(scope);
        let mut section = Section::default();
        let masters = part.child(part.root(), "office:master-styles");
        let find = |name: &str| {
            let mut nodes = part.children(masters?, "style:master-page");
            nodes.find(|node| part.attribute(*node, "style:name").as_deref() == Some(name))
        };
        let Some(node) = find(name) else {
            return section;
        };
        let layout = part.attribute(node, "style:page-layout-name");
        let layout = layout.and_then(|name| sheet.find(scope, "page-layout", &name));
        if let Some(layout) = layout {
            section.page = self.page(layout);
            (section.columns, section.gap) =
                self.column_count(layout, "style:page-layout-properties");
            section.start = match layout.own("style:page-usage") {
                Some("left") => Start::EvenPage,
                Some("right") => Start::OddPage,
                _ => Start::NextPage,
            };
        }
        // Образец «первой страницы» передаёт очередь другому образцу.
        let next = part.attribute(node, "style:next-style-name");
        let next = next.filter(|next| next != name && !next.is_empty());
        let rest = next.as_deref().and_then(find);
        let place = Place {
            part,
            scope,
            is_top: false,
            depth: 1,
        };
        for (kind, is_header) in [("header", true), ("footer", false)] {
            let usual = self.band(place, rest.unwrap_or(node), &format!("style:{kind}"));
            let even = self.band(place, rest.unwrap_or(node), &format!("style:{kind}-left"));
            let mut first = self.band(place, node, &format!("style:{kind}-first"));
            if first.is_none() {
                first = self.band(place, node, &format!("loext:{kind}-first"));
            }
            if rest.is_some() {
                first = Some(
                    self.band(place, node, &format!("style:{kind}"))
                        .unwrap_or_default(),
                );
            }
            section.has_first |= first.is_some();
            self.output.has_even |= even.is_some();
            let bands = Bands {
                // Пустой колонтитул отменяет колонтитул прошлого раздела.
                every: Some(usual.unwrap_or_default()),
                first,
                even,
            };
            match is_header {
                true => section.headers = bands,
                false => section.footers = bands,
            }
        }
        section
    }

    fn band(&mut self, place: Place<'_>, master: NodeId, name: &str) -> Option<Vec<Block>> {
        let node = place.part.child(master, name)?;
        if place.part.attribute(node, "style:display").as_deref() == Some("false") {
            return None;
        }
        let mut blocks = Vec::new();
        // Исправления и начатый разрыв основного текста сюда не относятся.
        let outer = (self.revision.take(), std::mem::take(&mut self.breaks_after));
        self.flow(place, node, &mut blocks);
        (self.revision, self.breaks_after) = outer;
        Some(blocks)
    }

    fn page(&self, layout: &Style) -> PageSetup {
        let mut page = PageSetup::default();
        let get = |name: &str| layout.get("page-layout", name);
        let length = |name: &str| get(name).and_then(twips);
        let whole = length("fo:margin").unwrap_or_default();
        page.width = length("fo:page-width").unwrap_or(page.width);
        page.height = length("fo:page-height").unwrap_or(page.height);
        page.is_landscape = get("style:print-orientation") == Some("landscape");
        page.top = length("fo:margin-top").unwrap_or(whole);
        page.bottom = length("fo:margin-bottom").unwrap_or(whole);
        page.left = length("fo:margin-left").unwrap_or(whole);
        page.right = length("fo:margin-right").unwrap_or(whole);
        page.header = page.top;
        page.footer = page.bottom;
        // Колонтитул стоит внутри полей, а у Word поле считается до текста.
        for (name, gap, is_header) in [
            ("style:header-style", "fo:margin-bottom", true),
            ("style:footer-style", "fo:margin-top", false),
        ] {
            let part = self.file.styles.part(layout.scope);
            let properties = part
                .child(layout.node, name)
                .and_then(|node| part.child(node, "style:header-footer-properties"));
            let Some(properties) = properties else {
                continue;
            };
            let length = |name: &str| twips(&part.attribute(properties, name)?);
            let height = length("svg:height").or_else(|| length("fo:min-height"));
            let size = height.unwrap_or_default() + length(gap).unwrap_or_default();
            match is_header {
                true => page.top = page.top.saturating_add(size),
                false => page.bottom = page.bottom.saturating_add(size),
            }
        }
        page
    }
}
