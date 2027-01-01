//! У произвольного показа ODP каждая остановка — имя страницы в списке
//! через запятую. Выбор показа при запуске тоже задаётся именем.

use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_odf::Part;
use ro_slides::CustomShow;

use super::Reader;

const INVALID: Phrase = Phrase::new(
    "Часть показов пропущена из-за отсутствующих страниц, неоднозначных имён или превышения размера",
    "Some custom shows were skipped due to missing pages, ambiguous names or size limits",
);
const MAX_STOPS: usize = 100_000;

impl Reader<'_> {
    pub(super) fn shows(&mut self, part: &Part, presentation: NodeId) {
        let Some(settings) = part.child(presentation, "presentation:settings") else {
            return;
        };
        let enabled = |name| {
            matches!(
                part.attribute(settings, name).as_deref(),
                Some("true" | "1")
            )
        };
        self.deck.show_options.loops = enabled("presentation:endless");
        self.deck.show_options.uses_timings = !enabled("presentation:force-manual");
        let mut remaining = MAX_STOPS;
        let entries = part.children(settings, "presentation:show");
        let (shows, skipped) = CustomShow::from_named(entries.map(|node| {
            let name = part
                .attribute(node, "presentation:name")
                .unwrap_or_default();
            let pages = part
                .attribute(node, "presentation:pages")
                .unwrap_or_default();
            let slides: Option<Vec<_>> = pages
                .split(',')
                .map(|page| {
                    remaining = remaining.checked_sub(1)?;
                    self.slides.get(page).copied()
                })
                .collect();
            (name, slides)
        }));
        if skipped {
            self.notice(INVALID);
        }
        if let Some(name) = part.attribute(settings, "presentation:show") {
            match shows.iter().find(|show| show.name == name) {
                Some(show) => self.deck.show_options.custom = Some(show.id),
                None => self.notice(INVALID),
            }
        }
        self.deck.custom_shows = shows;
    }
}
