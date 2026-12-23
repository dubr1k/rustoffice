//! Гиперссылки текста и фигур, которых в этом месте файла ещё не было.

use ro_opc::ns;
use ro_slides::{Link, TextParagraph};

use super::slide::SlideWriter;
use crate::PptxError;

/// Готовые записи ссылок. Отношения слайда создаются до записи текста.
#[derive(Default)]
pub(super) struct LinkTable(Vec<(Link, String)>);

impl LinkTable {
    /// Свойства участка вместе со ссылкой. `properties` — элемент `name` или
    /// пустая строка.
    pub fn add(&self, link: Option<&Link>, properties: String, p: &str, name: &str) -> String {
        let known = self.0.iter().find(|(known, _)| Some(known) == link);
        let Some((_, xml)) = known else {
            return properties;
        };
        let end = format!("</{p}{name}>");
        if properties.is_empty() {
            return format!("<{p}{name}>{xml}{end}");
        }
        // Ссылка стоит после шрифтов, других элементов новая запись не содержит.
        match properties.strip_suffix(&end) {
            Some(open) => format!("{open}{xml}{end}"),
            None => {
                let open = properties.trim_end_matches("/>");
                format!("{open}>{xml}{end}")
            }
        }
    }
}

impl SlideWriter<'_, '_> {
    /// Ссылки участков, у которых нет исходного XML.
    pub(super) fn links(
        &mut self,
        text: &[TextParagraph],
        p: &str,
    ) -> Result<LinkTable, PptxError> {
        let mut table = LinkTable::default();
        for run in text.iter().flat_map(|line| &line.runs) {
            let Some(link) = run.link.as_ref().filter(|_| run.origin.is_none()) else {
                continue;
            };
            if !table.0.iter().any(|(known, _)| known == link) {
                let xml = self.link_xml(link, p)?;
                table.0.push((link.clone(), xml));
            }
        }
        table.0.retain(|(_, xml)| !xml.is_empty());
        Ok(table)
    }

    /// Элемент `hlinkClick`. Пустая строка — ссылку записать нечем.
    pub(super) fn link_xml(&mut self, link: &Link, p: &str) -> Result<String, PptxError> {
        let part = self.part.clone();
        let jump = |name: &str| {
            (
                String::new(),
                format!("ppaction://hlinkshowjump?jump={name}"),
            )
        };
        let (id, action) = match link {
            Link::Address(address) => {
                let id = self.parts.relate_external(&part, "hyperlink", address)?;
                (id, String::new())
            }
            Link::Slide(slide) => {
                let index = self.sources.index(*slide);
                let Some(index) = index.filter(|_| !slide.is_page()) else {
                    return Ok(String::new());
                };
                let target = self.sources.part(index);
                let id = self.parts.relate(&part, "slide", target)?;
                (id, "ppaction://hlinksldjump".to_owned())
            }
            Link::Next => jump("nextslide"),
            Link::Previous => jump("previousslide"),
            Link::First => jump("firstslide"),
            Link::Last => jump("lastslide"),
            Link::End => jump("endshow"),
            Link::Show(id, returns) => {
                let back = if *returns { "&amp;return=true" } else { "" };
                (
                    String::new(),
                    format!("ppaction://customshow?id={id}{back}"),
                )
            }
            Link::Blocked => return Ok(String::new()),
        };
        let action = match action.as_str() {
            "" => String::new(),
            action => format!(" action=\"{action}\""),
        };
        let rel = ns::REL;
        Ok(format!(
            "<{p}hlinkClick xmlns:r=\"{rel}\" r:id=\"{id}\"{action}/>"
        ))
    }
}
