//! Журнал установленной сборки доступен без сети. Текст нового выпуска
//! показываем до установки, отдельно от таблицы загрузок GitHub.
use super::release::{Package, VERSION, number};
use ro_i18n::Language;
use ro_markdown::{Block, BlockKind};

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
    latest: Option<(String, String)>,
    cached: Option<Journal>,
}

pub(super) struct Journal {
    language: Language,
    pub version: String,
    pub blocks: Vec<Block>,
    pub history: Vec<(String, String)>,
}

impl Notes {
    pub fn set_latest(&mut self, package: Option<&Package>) {
        self.latest = package.map(|p| (p.version.clone(), p.body.clone()));
        self.cached = None;
    }

    pub fn journal(&mut self, l: Language) -> &Journal {
        if self.cached.as_ref().is_some_and(|j| j.language != l) {
            self.cached = None;
        }
        self.cached.get_or_insert_with(|| {
            let installed = l.pick(
                include_str!("../../../../CHANGELOG.md"),
                include_str!("../../../../CHANGELOG.en.md"),
            );
            let mut journal = Journal {
                language: l,
                version: VERSION.into(),
                blocks: Vec::new(),
                history: Vec::new(),
            };
            if let Some((version, body)) = &self.latest {
                journal.version.clone_from(version);
                journal.add(localized(body, l), Some(version));
            }
            journal.add(installed, None);
            journal
        })
    }
}

fn heading(block: &Block) -> Option<String> {
    if block.kind != BlockKind::Heading(2) {
        return None;
    }
    let version = block.text();
    number(&version).ok().map(|_| version)
}

impl Journal {
    fn add(&mut self, markdown: &str, remote: Option<&str>) {
        let blocks = ro_markdown::preview(markdown);
        // Только встроенный журнал задаёт перечень прошлых выпусков.
        // В ответе GitHub берём раздел запрошенной версии либо текст без номера.
        let mut sections = blocks.split(|b| heading(b).is_some());
        let intro = sections.next().unwrap_or_default();
        let mut releases = blocks.iter().filter_map(heading).zip(sections);
        if let Some(version) = remote {
            let section = releases
                .find(|(v, _)| v == version)
                .map_or(intro, |(_, section)| section);
            self.section(version, section);
        } else {
            for (version, section) in releases {
                self.section(&version, section);
            }
        }
    }

    fn section(&mut self, version: &str, section: &[Block]) {
        let summary = section
            .first()
            .filter(|b| b.kind == BlockKind::Html)
            .map(Block::text)
            .unwrap_or_default();
        let mut caption = summary
            .trim()
            .strip_prefix("<!-- summary:")
            .and_then(|s| s.strip_suffix("-->"))
            .unwrap_or("")
            .trim()
            .to_owned();
        if self.version == version {
            self.blocks = section.to_vec();
            clean(&mut self.blocks);
            if caption.is_empty() {
                caption = self.blocks.iter().find_map(first_line).unwrap_or_default();
            }
        }
        if caption.is_empty() {
            caption = self.language.pick("Без описания", "No description").into();
        }
        if let Some((end, _)) = caption.char_indices().nth(80) {
            caption.truncate(end);
            caption.push('…');
        }
        self.history.push((version.into(), caption));
    }
}

fn first_line(block: &Block) -> Option<String> {
    if matches!(block.kind, BlockKind::Paragraph | BlockKind::Item(_)) {
        let text = block.text();
        if let Some(line) = text.lines().next().filter(|s| !s.trim().is_empty()) {
            return Some(line.trim().into());
        }
    }
    block.children.iter().find_map(first_line)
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
