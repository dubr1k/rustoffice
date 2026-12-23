//! Набранный код, который ещё не вошёл в документ.
//!
//! Код отдаётся документу, когда в наборе наступает пауза или поле теряет ввод.
//! Правки одного подхода сливаются в один шаг отмены. Если документ код не
//! принял, набранное остаётся здесь.

use egui::Id;
use ro_commands::Edit;
use ro_session::MergeKey;
use ro_shell::TabId;

use super::CodeEdit;

/// Столько секунд без набора — и код уходит в документ.
const PAUSE: f64 = 1.0;
/// Ключи слияния в стороне от ключей редакторов.
const KEYS: u64 = 1 << 60;

struct Draft {
    tab: TabId,
    module: String,
    field: Id,
    text: String,
    /// Время последней правки.
    since: f64,
    key: MergeKey,
    /// Документ этот текст не принял.
    is_refused: bool,
}

#[derive(Default)]
pub(super) struct Drafts {
    all: Vec<Draft>,
    /// Номер подхода: новый ввод в поле начинает новый шаг отмены.
    turn: u64,
}

impl Drafts {
    /// Текст модуля вместе с набранным.
    pub fn text(&self, tab: TabId, module: &str) -> Option<&str> {
        let mut all = self.all.iter();
        let own = all.find(|own| own.tab == tab && own.module == module);
        own.map(|own| own.text.as_str())
    }

    /// Поле получило ввод.
    pub fn begin(&mut self) {
        self.turn += 1;
    }

    pub fn put(&mut self, (tab, module): (TabId, &str), field: Id, text: String, now: f64) {
        self.drop_module(tab, module);
        self.all.push(Draft {
            tab,
            module: module.to_owned(),
            field,
            text,
            since: now,
            key: MergeKey(KEYS | self.turn),
            is_refused: false,
        });
    }

    /// Код, которому пора в документ. `focused` — поле, где сейчас набирают.
    pub fn ready(&self, focused: Option<Id>, now: f64) -> Vec<CodeEdit> {
        let waiting = self.all.iter().filter(|own| !own.is_refused);
        let ready = waiting.filter(|own| focused != Some(own.field) || now - own.since >= PAUSE);
        let edits = ready.map(|own| CodeEdit {
            tab: own.tab,
            edit: Edit::SetMacro {
                module: own.module.clone(),
                code: own.text.clone(),
                lines: None,
                kind: None,
            },
            key: Some(own.key),
        });
        edits.collect()
    }

    /// Через сколько секунд проверить снова.
    pub fn wait(&self, now: f64) -> Option<f64> {
        let waiting = self.all.iter().filter(|own| !own.is_refused);
        let left = waiting.map(|own| (own.since + PAUSE - now).max(0.01));
        left.min_by(f64::total_cmp)
    }

    /// Код вошёл в документ.
    pub fn drop_module(&mut self, tab: TabId, module: &str) {
        self.all
            .retain(|own| own.tab != tab || own.module != module);
    }

    pub fn rename(&mut self, tab: TabId, module: &str, name: &str) {
        let own = self.all.iter_mut();
        for own in own.filter(|own| own.tab == tab && own.module == module) {
            own.module = name.to_owned();
        }
    }

    pub fn refuse(&mut self, tab: TabId, module: &str) {
        for own in &mut self.all {
            if own.tab == tab && own.module == module {
                own.is_refused = true;
            }
        }
    }

    /// Модули, код которых документ не принял.
    pub fn has_refused(&self, tab: TabId) -> bool {
        self.all.iter().any(|own| own.tab == tab && own.is_refused)
    }

    pub fn forget(&mut self, tab: TabId) {
        self.all.retain(|own| own.tab != tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> TabId {
        let mut window = ro_shell::Window::new(ro_i18n::Language::Russian);
        let document = ro_documents::OpenDocument::blank(
            ro_documents::DocumentKind::Writer,
            &ro_documents::OpenOptions::default(),
        );
        window.open("a", None, document.unwrap())
    }

    #[test]
    fn code_leaves_after_a_pause_or_with_the_focus() {
        let (tab, field) = (tab(), Id::unique("field"));
        let mut drafts = Drafts::default();
        drafts.begin();
        drafts.put((tab, "A"), field, "x = 1".into(), 10.0);
        assert!(drafts.ready(Some(field), 10.5).is_empty());
        assert_eq!(drafts.ready(Some(field), 11.0).len(), 1);
        assert_eq!(drafts.ready(None, 10.0).len(), 1);
        assert_eq!(drafts.text(tab, "A"), Some("x = 1"));
        // Отвергнутый код остаётся и сам больше не просится.
        drafts.refuse(tab, "A");
        assert!(drafts.ready(None, 20.0).is_empty() && drafts.has_refused(tab));
        drafts.put((tab, "A"), field, "x = 2".into(), 21.0);
        assert!(!drafts.has_refused(tab));
        drafts.drop_module(tab, "A");
        assert_eq!(drafts.text(tab, "A"), None);
    }
}
