//! Проект LaTeX, к которому относится файл.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ro_documents::OpenDocument;
use ro_export::{Papers, Source};
use ro_i18n::{Localize, tr};
use ro_latex_files::{Desk, Tree, load, unsaved};
use serde_json::{Map, Value, json};

use super::export::pictures;
use super::source::View;
use super::{Engine, Scope};

/// Файлов и замечаний в одном ответе.
const FILES: usize = 200;
const PROBLEMS: usize = 100;

/// Замечаний сборки в одном ответе.
const REMARKS: usize = 100;

impl Engine {
    /// Копия документа для экспорта. Проект LaTeX собирается только из файлов
    /// в разрешённых папках.
    pub(super) fn material(&self, view: &View, home: Option<&Path>) -> Source {
        let access = self.settings.access.clone();
        let document = (*view.document).clone();
        let mut source = Source::new(document, home, pictures(access.clone()));
        let allows = move |path: &Path| {
            path.to_str()
                .is_some_and(|path| access.readable(path).is_ok())
        };
        if matches!(source.document, OpenDocument::Latex(_)) {
            // У несохранённой вкладки файлов проекта нет.
            source.path.clone_from(&view.home);
        }
        source.papers = Papers {
            allows: Some(Arc::new(allows)),
            offset_minutes: ro_host::utc_offset_minutes(),
            ..Papers::default()
        };
        source
    }

    /// Главный файл, части и замечания. Файлы вне разрешённых папок не
    /// читаются, в ответе они стоят как недоступные.
    pub(super) fn papers(&self, view: &View, scope: Scope) -> Option<Map<String, Value>> {
        let OpenDocument::Latex(opened) = &*view.document else {
            return None;
        };
        let text = opened.session.model().text();
        let tree = match &view.home {
            Some(home) => {
                let open = HashMap::from([(home.clone(), text.to_owned())]);
                let allows = |path: &Path| {
                    let access = &self.settings.access;
                    path.to_str()
                        .is_some_and(|path| access.readable(path).is_ok())
                };
                let desk = Desk {
                    open: &open,
                    allows: &allows,
                };
                load(home, &desk).ok()?
            }
            None => unsaved(&view.path.to_string_lossy(), text),
        };
        Some(describe(&tree, scope))
    }
}

/// Замечания сборки для ответа. Остаток называется числом.
pub(super) fn remarks(own: Vec<String>, scope: Scope) -> Vec<String> {
    let rest = own.len().saturating_sub(REMARKS);
    let mut output = own;
    output.truncate(REMARKS);
    if rest > 0 {
        output.push(tr!(
            scope.language,
            "Ещё замечаний сборки: {rest}",
            "More typesetting remarks: {rest}"
        ));
    }
    output
}

fn describe(tree: &Tree, scope: Scope) -> Map<String, Value> {
    let project = &tree.project;
    let path = |file: usize| {
        let found: Option<PathBuf> = tree.path(file);
        found.map(|path| path.to_string_lossy().into_owned())
    };
    let files: Vec<Option<String>> = (0..project.files.len().min(FILES)).map(path).collect();
    let problems = project.problems().take(PROBLEMS).map(|(file, problem)| {
        json!({
            "kind": problem.kind.id(),
            "is_error": problem.kind.is_error(),
            "path": path(file),
            "line": project.files[file].line(problem.range.start),
            "message": problem.kind.localize(scope.language),
        })
    });
    let problems: Vec<Value> = problems.collect();
    let is_cut = project.files.len() > FILES || project.problems().count() > PROBLEMS;
    let mut output = Map::new();
    output.insert("main".into(), json!(tree.main.to_string_lossy()));
    output.insert("files".into(), json!(files));
    output.insert("problems".into(), json!(problems));
    output.insert("truncated".into(), json!(is_cut));
    output
}
