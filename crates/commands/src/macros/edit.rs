//! Правка кода VBA. Здесь код только меняется: запускает его один человек, и
//! только из окна.

use std::sync::Arc;

use ro_documents::OpenDocument;
use ro_i18n::{Localize, Phrase, tr};
use ro_macros::{ModuleKind, Project};
use ro_session::{MergeKey, Session, Transaction};

use crate::editors::parse_span;
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, ErrorCode};

pub(crate) const LABEL: Phrase = Phrase::new("Код VBA", "VBA code");

/// Знаков кода в описании изменения.
const MAX_SHOWN: usize = 2_000;

/// Готовый шаг отмены с новым проектом.
fn step<M: Surface>(model: &M, project: Option<Project>) -> Transaction<M> {
    let operation = model.set_project(project.map(Arc::new));
    Transaction::new(LABEL, operation.into_iter().collect())
}

pub(crate) fn edit<M: Surface>(
    scratch: &mut Scratch<M>,
    edit: &Edit,
) -> Result<Vec<Change>, CommandError>
where
    M::Error: Localize,
{
    let (next, change) = next(scratch.model(), edit)?;
    let step = step(scratch.model(), next);
    scratch.commit(step)?;
    Ok(vec![change])
}

/// Правка кода прямо в открытом документе одним шагом отмены. Шаги с одним
/// ключом сливаются: так входит в документ набор в редакторе кода.
pub fn edit_macros(
    document: &mut OpenDocument,
    edit: &Edit,
    key: Option<MergeKey>,
) -> Result<(), CommandError> {
    match document {
        OpenDocument::Writer(own) => apply(&mut own.session, edit, key),
        OpenDocument::Sheets(own) => apply(&mut own.session, edit, key),
        OpenDocument::Slides(own) => apply(&mut own.session, edit, key),
        OpenDocument::Markdown(own) | OpenDocument::Latex(own) => {
            apply(&mut own.session, edit, key)
        }
        OpenDocument::Pdf(own) => apply(&mut own.session, edit, key),
    }
}

fn apply<M: Surface>(
    session: &mut Session<M>,
    edit: &Edit,
    key: Option<MergeKey>,
) -> Result<(), CommandError>
where
    M::Error: Localize,
{
    let (next, _) = next(session.model(), edit)?;
    let step = step(session.model(), next);
    let done = match key {
        Some(key) => session.commit_merging(step, key),
        None => session.commit(step),
    };
    done.map_err(|error| CommandError::invalid(&error))
}

/// Проект после правки и её описание. `None` — макросов больше нет.
fn next<M: Surface>(model: &M, edit: &Edit) -> Result<(Option<Project>, Change), CommandError> {
    let Some(program) = model.program() else {
        return Err(CommandError::new(
            ErrorCode::Unsupported,
            &Phrase::new(
                "в документах этого вида нет макросов",
                "documents of this kind have no macros",
            ),
        ));
    };
    let known = model.project().cloned();
    let blank = || Arc::new(Project::blank(program));
    let project = known.clone().unwrap_or_else(blank);
    let missing = || {
        let text = Phrase::new("в документе нет макросов", "the document has no macros");
        CommandError::new(ErrorCode::NotFound, &text)
    };
    let refused = |error| CommandError::invalid(&error);
    let mut change = Change::default();
    let next = match edit {
        Edit::SetMacro {
            module,
            code,
            lines,
            kind,
        } => {
            let before = project.module(module);
            change.before = before.map(|own| shown(&own.code)).unwrap_or_default();
            change.after = shown(code);
            change.at = format!("{}{module}", super::PREFIX);
            let next = match (before, lines) {
                (Some(_), Some(lines)) => {
                    let span = parse_span(lines).ok_or_else(|| {
                        CommandError::with(ErrorCode::InvalidRequest, |language| {
                            tr!(
                                language,
                                "строки задаются как 10:20, а не {lines:?}",
                                "lines look like 10:20, not {lines:?}"
                            )
                        })
                    })?;
                    project.with_lines(module, span, code)
                }
                (Some(_), None) => project.with_code(module, code),
                (None, _) => {
                    let kind = match kind.as_deref() {
                        None | Some("module") => ModuleKind::Procedural,
                        Some("class") => ModuleKind::Class,
                        Some(_) => {
                            return Err(CommandError::new(
                                ErrorCode::InvalidRequest,
                                &Phrase::new(
                                    "вид нового модуля — module или class",
                                    "a new module is module or class",
                                ),
                            ));
                        }
                    };
                    project.with_module(module, kind, code)
                }
            };
            Some(next.map_err(refused)?)
        }
        Edit::RenameMacro { module, name } => {
            known.ok_or_else(missing)?;
            change.at = format!("{}{name}", super::PREFIX);
            change.before.clone_from(module);
            change.after.clone_from(name);
            Some(project.renamed(module, name).map_err(refused)?)
        }
        Edit::DeleteMacro { module } => {
            known.ok_or_else(missing)?;
            change.at = format!("{}{module}", super::PREFIX);
            let names = project.modules.iter().map(|own| own.name.as_str());
            change.before = match module.as_str() {
                "*" => names.collect::<Vec<_>>().join(", "),
                _ => module.clone(),
            };
            match module.as_str() {
                "*" => None,
                _ => Some(project.without(module).map_err(refused)?),
            }
        }
        _ => project_of(known),
    };
    if let Some((module, letter)) = next.as_ref().and_then(ro_documents::unwritable_code) {
        return Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "знака «{letter}» из модуля {module} нет в кодировке проекта VBA, замените его на ChrW({code})",
                "the character “{letter}” in module {module} is not in the VBA project encoding, replace it with ChrW({code})",
                code = u32::from(letter)
            )
        }));
    }
    Ok((next, change))
}

fn project_of(known: Option<Arc<Project>>) -> Option<Project> {
    known.map(Arc::unwrap_or_clone)
}

fn shown(code: &str) -> String {
    match code.char_indices().nth(MAX_SHOWN) {
        Some((end, _)) => format!("{}…", &code[..end]),
        None => code.to_owned(),
    }
}
