//! Проект LaTeX в панели: главный файл, части и замечания.

use egui::{Label, RichText, Ui};
use ro_i18n::{Localize, tr};
use ro_latex_files::Tree;
use ro_view_kit::Kit;

use super::heading;
use crate::papers::count_label;
use crate::request::Request;
use crate::typesetting::Known;

/// Больше строк одного списка панель не показывает.
const ROWS: usize = 200;

pub fn show(ui: &mut Ui, kit: &Kit, tree: Option<&Tree>, output: &mut Vec<Request>) {
    let language = kit.language;
    let Some(tree) = tree else {
        return;
    };
    let project = &tree.project;
    if project.files.len() > 1 {
        heading(ui, language.pick("Проект", "Project"));
        for (index, file) in project.files.iter().enumerate().take(ROWS) {
            let mut text = RichText::new(&file.path);
            if index == 0 {
                text = text.strong();
            }
            let is_current = index == tree.current;
            let row = ui.selectable_label(is_current, text);
            let hint = match (index, file.problems.len()) {
                (0, 0) => language.pick("Главный файл", "Main file").to_owned(),
                (_, 0) => language.pick("Открыть файл", "Open the file").to_owned(),
                (_, count) => count_label(count, language),
            };
            if row.on_hover_text(hint).clicked() && !is_current {
                output.push(Request::ShowPaper(index, 0));
            }
        }
        ui.add_space(6.0);
    }
    heading(ui, language.pick("Замечания", "Problems"));
    let count = project.problems().count();
    if count == 0 {
        ui.weak(language.pick("Замечаний нет", "No problems"));
        return;
    }
    // Сначала то, из-за чего документ не соберётся.
    let mut problems: Vec<_> = project.problems().collect();
    problems.sort_by_key(|(_, problem)| !problem.kind.is_error());
    for (file, problem) in problems.into_iter().take(ROWS) {
        let own = &project.files[file];
        let line = own.line(problem.range.start);
        let place = match file == tree.current {
            true => tr!(language, "Строка {line}", "Line {line}"),
            false => tr!(
                language,
                "{path}, строка {line}",
                "{path}, line {line}",
                path = own.path
            ),
        };
        let color = match problem.kind.is_error() {
            true => kit.colors.error,
            false => kit.colors.warning,
        };
        if ui.link(RichText::new(place).color(color)).clicked() {
            output.push(Request::ShowPaper(file, problem.range.start));
        }
        let text = crate::dialogs::sentence(&problem.kind.localize(language));
        ui.add(Label::new(text).wrap());
        ui.add_space(4.0);
    }
    if count > ROWS {
        let rest = count - ROWS;
        ui.weak(tr!(language, "Ещё {rest}", "{rest} more"));
    }
}

/// Что при сборке страниц осталось без внимания.
pub fn built(ui: &mut Ui, kit: &Kit, known: Option<&Known>, output: &mut Vec<Request>) {
    let language = kit.language;
    let Some(known) = known else {
        return;
    };
    ui.add_space(6.0);
    heading(ui, language.pick("Сборка страниц", "Typesetting"));
    if let Some(error) = &known.error {
        let text = RichText::new(crate::dialogs::sentence(error)).color(kit.colors.error);
        ui.add(Label::new(text).wrap());
        return;
    }
    if known.remarks.is_empty() {
        ui.weak(language.pick("Собрано без замечаний", "Typeset with no remarks"));
        return;
    }
    for remark in known.remarks.iter().take(ROWS) {
        let (line, origin) = (remark.line, &remark.origin);
        let path = known.files.get(origin.file);
        let name = path.and_then(|path| path.file_name()).unwrap_or_default();
        let place = match name.is_empty() {
            true => tr!(language, "Строка {line}", "Line {line}"),
            false => tr!(
                language,
                "{name}, строка {line}",
                "{name}, line {line}",
                name = name.to_string_lossy()
            ),
        };
        if ui.link(place).clicked() {
            output.push(Request::FollowPage(origin.file, origin.at));
        }
        ui.add(Label::new(crate::dialogs::sentence(&remark.text)).wrap());
        ui.add_space(4.0);
    }
    if known.remarks.len() > ROWS {
        let rest = known.remarks.len() - ROWS;
        ui.weak(tr!(language, "Ещё {rest}", "{rest} more"));
    }
}
