//! Проект в пакете OOXML: своя часть и свой тип главной части.

use ro_macros::{ModuleKind, Project};
use ro_opc::{OpcError, Package};

use crate::place::from_bytes;
use crate::write::to_bytes;

const KIND: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
const TYPE: &str = "application/vnd.ms-office.vbaProject";

/// Тип главной части без макросов и с ними. Без второго Office не откроет файл
/// с проектом, а с ним — файл под обычным расширением.
const TYPES: [(&str, &str); 7] = [
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        "application/vnd.ms-word.document.macroEnabled.main+xml",
    ),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
        "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        "application/vnd.ms-excel.template.macroEnabled.main+xml",
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
        "application/vnd.ms-powerpoint.template.macroEnabled.main+xml",
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
        "application/vnd.ms-powerpoint.slideshow.macroEnabled.main+xml",
    ),
];

/// Тип главной части для файла с макросами или без них.
pub fn kind_for(kind: &str, has_macros: bool) -> Option<&'static str> {
    let mut types = TYPES.into_iter();
    let (plain, active) = types.find(|(plain, active)| {
        plain.eq_ignore_ascii_case(kind) || active.eq_ignore_ascii_case(kind)
    })?;
    Some(if has_macros { active } else { plain })
}

/// Приводит проект в пакете к проекту документа: добавляет, меняет или
/// убирает. Нетронутый остаётся байт в байт.
pub fn to_package(
    package: &mut Package,
    main: &str,
    project: Option<&Project>,
) -> Result<(), OpcError> {
    let known = package.related(main, "vbaProject")?;
    let known = known.filter(|part| package.contains(part));
    let limits = *package.limits();
    match (known, project) {
        (None, None) => return Ok(()),
        (Some(part), Some(project)) => {
            if from_bytes(package.part(&part)?, &limits) == *project {
                return Ok(());
            }
            let bytes = to_bytes(project, &limits)?;
            package.replace(&part, bytes)?;
            unsign(package, &part)?;
        }
        (Some(part), None) => {
            let before = package.reachable()?;
            package.remove_part(main, &part)?;
            package.sweep(&before)?;
        }
        (None, Some(project)) => {
            let bytes = to_bytes(project, &limits)?;
            let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
            let start = match folder.is_empty() {
                true => "vbaProject".to_owned(),
                false => format!("{folder}/vbaProject"),
            };
            let part = match package.contains(&format!("{start}.bin")) {
                true => package.free_name(&start, "bin"),
                false => format!("{start}.bin"),
            };
            package.add_part(&part, TYPE, bytes)?;
            package.add_relationship(main, KIND, &part)?;
        }
    }
    let kind = package.content_type(main)?.unwrap_or_default();
    match kind_for(&kind, project.is_some()) {
        Some(wanted) if wanted != kind => package.set_content_type(main, wanted),
        _ => Ok(()),
    }
}

/// Подпись проекта относится к прежнему коду. Office показал бы её как
/// испорченную, поэтому она уходит вместе с ним.
fn unsign(package: &mut Package, part: &str) -> Result<(), OpcError> {
    let relations = package.relationships(part)?;
    let signatures = relations.into_iter().filter(|own| {
        let kind = own.kind.to_ascii_lowercase();
        kind.contains("vbaprojectsignature")
    });
    let signatures: Vec<String> = signatures.map(|own| own.target).collect();
    for signature in signatures {
        if package.contains(&signature) {
            package.remove_part(part, &signature)?;
        }
    }
    Ok(())
}

/// Имя модуля книги или документа. Книга называет его в своих настройках.
pub fn own_module<'a>(project: &'a Project, taken: &[&str]) -> Option<&'a str> {
    let mut modules = project.modules.iter();
    let own = modules.find(|own| {
        own.kind == ModuleKind::Document
            && !taken
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&own.name))
    });
    own.map(|own| own.name.as_str())
}
