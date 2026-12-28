//! Журнал установленной сборки доступен без сети. Текст нового выпуска
//! показываем до установки, отдельно от таблицы загрузок GitHub.
use egui::{Frame, RichText, Ui};
use ro_i18n::Language;
use ro_markdown::{Block, BlockKind};
use ro_view_kit::Kit;

use super::Updates;

fn localized(body: &str, l: Language) -> &str {
    let (ru, en) = body.split_once("<details>").unwrap_or((body, ""));
    let en = en
        .split_once("</summary>")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let en = en.split("</details>").next().unwrap_or("").trim();
    let chosen = if l == Language::English && !en.is_empty() {
        en
    } else {
        ru
    };
    let section = chosen
        .split_once("<!-- changes -->")
        .map_or(chosen, |(_, s)| s);
    section
        .split("<!-- /changes -->")
        .next()
        .unwrap_or("")
        .trim()
}

fn clean(blocks: &mut Vec<Block>) {
    blocks.retain(|b| !matches!(b.kind, BlockKind::Html | BlockKind::Metadata));
    for block in blocks {
        if let BlockKind::Code(language) = &mut block.kind {
            language.clear();
        }
        for inline in &mut block.inlines {
            if inline.style.html {
                inline.text.clear();
            }
            if inline.is_image
                || inline
                    .target
                    .as_ref()
                    .is_some_and(|url| !url.starts_with("https://github.com/dubr1k/rustoffice/"))
            {
                inline.target = None;
                inline.is_image = false;
                inline.link = None;
            }
        }
        clean(&mut block.children);
    }
}

#[derive(Default)]
pub(super) struct Notes {
    pub latest: Option<(String, String)>,
    cached: Option<(Language, String, Vec<Block>)>,
}

impl Updates {
    pub(super) fn changelog(&mut self, ui: &mut Ui, kit: &mut Kit) {
        let l = kit.language;
        let notes = &mut self.notes;
        let installed = l.pick(
            include_str!("../../../../CHANGELOG.md"),
            include_str!("../../../../CHANGELOG.en.md"),
        );
        let latest = notes
            .latest
            .as_ref()
            .map(|(v, body)| (v, localized(body, l)))
            .filter(|(_, s)| !s.is_empty());
        let (version, markdown) = latest.map_or(("", installed), |(v, s)| (v.as_str(), s));
        if notes
            .cached
            .as_ref()
            .is_none_or(|(lang, key, _)| *lang != l || key != markdown)
        {
            let mut blocks = ro_markdown::preview(markdown);
            clean(&mut blocks);
            notes.cached = Some((l, markdown.into(), blocks));
        }
        let colors = kit.colors;
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(l.pick("Что нового", "What’s new"))
                    .size(17.)
                    .strong(),
            );
            if !version.is_empty() {
                ui.label(RichText::new(version).color(colors.accent).strong());
            }
        });
        Frame::NONE
            .fill(colors.surface)
            .stroke((1., colors.border))
            .corner_radius(10.)
            .inner_margin(16.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some((_, _, blocks)) = &notes.cached
                    && let Some(url) = ro_markdown_view::read_only(ui, kit, blocks)
                    && url.starts_with("https://github.com/dubr1k/rustoffice/")
                {
                    let _ = ro_host::open_link(&url);
                }
            });
    }
}

#[test]
fn bilingual_changes_skip_downloads_html_and_external_links() {
    let body = "<!-- changes -->**Правка**<!-- /changes -->\n### Скачать\n<details><summary>English</summary>\n<!-- changes -->**Fix**<!-- /changes -->\n### Downloads\n</details>";
    assert_eq!(localized(body, Language::Russian), "**Правка**");
    assert_eq!(localized(body, Language::English), "**Fix**");
    let mut blocks = ro_markdown::preview(
        "**Fix** [link](file:///tmp/bad) ![alt](https://example.org)\n\n<script>bad</script>",
    );
    clean(&mut blocks);
    assert_eq!(blocks.len(), 1);
    assert!(blocks[0].inlines[0].style.bold);
    assert!(
        blocks[0]
            .inlines
            .iter()
            .all(|i| i.target.is_none() && !i.is_image)
    );
}
