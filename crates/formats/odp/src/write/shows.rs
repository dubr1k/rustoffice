//! Настройки показа. Имена страниц совпадают с именами в draw:page.

use std::collections::HashMap;

use ro_i18n::Phrase;
use ro_odf::{OdfError, attribute};

use super::Writer;

impl Writer<'_> {
    pub(super) fn settings(&mut self) -> Result<String, OdfError> {
        let options = self.deck.show_options;
        if !options.plays_voice {
            self.notice(Phrase::new(
                "ODP не сохранит отключение закадрового голоса при показе",
                "The setting to mute narration during the slide show will not be saved in ODP",
            ));
        }
        let mut output =
            String::from(r#"<presentation:settings presentation:mouse-visible="false""#);
        if options.loops {
            output += r#" presentation:endless="true" presentation:pause="PT0S""#;
        }
        if !options.uses_timings {
            output += r#" presentation:force-manual="true""#;
        }
        if let Some(id) = options.custom {
            let show = self.deck.custom_show(id).ok_or(OdfError::Unverified)?;
            output += &attribute("presentation:show", &show.name);
        }
        if self.deck.custom_shows.is_empty() {
            return Ok(output + "/>");
        }
        output.push('>');
        let numbers: HashMap<_, _> = self
            .deck
            .slides
            .iter()
            .enumerate()
            .map(|(index, slide)| (slide.id, format!("page{}", index + 1)))
            .collect();
        for show in self.deck.custom_shows.iter() {
            let mut pages = String::new();
            for id in &show.slides {
                if !pages.is_empty() {
                    pages.push(',');
                }
                pages += numbers.get(id).ok_or(OdfError::Unverified)?;
            }
            output += &format!(
                "<presentation:show{}{}/>",
                attribute("presentation:name", &show.name),
                attribute("presentation:pages", &pages)
            );
        }
        Ok(output + "</presentation:settings>")
    }
}
