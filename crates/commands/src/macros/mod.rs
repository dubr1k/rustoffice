//! Код VBA в адресах общего слоя: `vba:Модуль1`, `vba:Модуль1:10:20`,
//! `vba:*`, и операции с модулями. Код здесь не запускается.

mod edit;

use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase, tr};
use ro_macros::{Form, Module, Project, Reference};
use serde_json::{Map, Value};

use crate::editors::parse_span;
use crate::{CommandError, ErrorCode, Item};

pub(crate) use edit::edit;
pub use edit::edit_macros;

const PREFIX: &str = "vba:";

/// Остаток адреса, если он ведёт в код. В имени листа двоеточия не бывает,
/// поэтому с другими адресами он не путается.
pub(crate) fn address(at: &str) -> Option<&str> {
    at.strip_prefix(PREFIX)
}

/// Перечень для обзора: проект, модули с процедурами и ссылки, без кода.
pub fn macros(document: &OpenDocument) -> Vec<Item> {
    let Some(project) = document.macros() else {
        return Vec::new();
    };
    let mut output = vec![summary(project)];
    let modules = project.modules.iter();
    output.extend(modules.map(|module| {
        let procedures = ro_basic::procedures(&module.code).into_iter();
        let names: Vec<Value> = procedures.map(|own| own.name.into()).collect();
        let item = describe(module);
        if names.is_empty() {
            return item;
        }
        item.with("procedures", names)
    }));
    output.extend(project.references.iter().map(reference));
    output
}

fn summary(project: &Project) -> Item {
    let mut item = Item::new("vba:*", "macro_project", &project.name)
        .with("locked", project.protection.is_closed())
        .with("damaged", project.is_damaged);
    if !project.description.is_empty() {
        item = item.with("description", &*project.description);
    }
    item
}

fn describe(module: &Module) -> Item {
    let mut item = Item::new(format!("{PREFIX}{}", module.name), "macro_module", "")
        .with("module_type", module.kind.id())
        .with("lines", module.lines());
    if module.is_damaged {
        item = item.with("damaged", true);
    }
    if !module.description.is_empty() {
        item = item.with("description", &*module.description);
    }
    item
}

fn reference(reference: &Reference) -> Item {
    let title = match reference.title.is_empty() {
        true => &reference.name,
        false => &reference.title,
    };
    let mut item = Item::new("vba:*", "macro_reference", title)
        .with("reference_type", reference.kind.id())
        .with("name", &*reference.name);
    if !reference.version.is_empty() {
        item = item.with("version", &*reference.version);
    }
    item
}

/// Элементы формы плоским списком: имя, вид и надпись.
fn controls(form: &Form) -> Vec<Value> {
    let mut output = Vec::new();
    form.walk(&mut |control| {
        let mut own = Map::new();
        own.insert("name".into(), (*control.name).into());
        own.insert("type".into(), control.kind.id().into());
        for (key, text) in [
            ("caption", &control.caption),
            ("value", &control.value),
            ("source", &control.source),
        ] {
            // Набранный в поле пароль наружу не выходит.
            if !text.is_empty() && (key != "value" || control.password.is_none()) {
                own.insert(key.into(), text.as_str().into());
            }
        }
        output.push(own.into());
    });
    output
}

fn whole(module: &Module) -> Item {
    let mut item = describe(module);
    item.text.clone_from(&module.code);
    if let Some(form) = &module.form {
        item = item
            .with("caption", &*form.caption)
            .with("controls", controls(form));
    }
    item
}

/// Отдаёт код по остатку адреса после `vba:`.
pub(crate) fn select(
    document: &OpenDocument,
    at: &str,
    sink: &mut dyn FnMut(Item) -> bool,
) -> Result<(), CommandError> {
    let project = document.macros().ok_or_else(|| {
        let text = Phrase::new("в документе нет макросов", "the document has no macros");
        CommandError::new(ErrorCode::NotFound, &text)
    })?;
    if matches!(at, "" | "*") {
        for module in &project.modules {
            if !sink(whole(module)) {
                break;
            }
        }
        return Ok(());
    }
    let (name, span) = at
        .split_once(':')
        .map_or((at, None), |(name, span)| (name, Some(span)));
    let module = project.module(name).ok_or_else(|| {
        let name = name.to_owned();
        CommandError::with(ErrorCode::NotFound, |language: Language| {
            tr!(
                language,
                "модуля «{name}» нет, перечень модулей показывает inspect",
                "there is no module “{name}”, inspect lists the modules"
            )
        })
    })?;
    let Some(span) = span else {
        sink(whole(module));
        return Ok(());
    };
    let count = module.lines();
    let known = parse_span(span).filter(|(first, last)| *first >= 1 && *last <= count);
    let (first, last) = known.ok_or_else(|| {
        CommandError::with(ErrorCode::InvalidRequest, |language: Language| {
            tr!(
                language,
                "строк в модуле {count}, адрес выглядит как vba:Module1:10:20",
                "the module has {count} lines, the address looks like vba:Module1:10:20"
            )
        })
    })?;
    let lines = module.code.lines().skip(first - 1).take(last + 1 - first);
    let mut item = describe(module);
    item.at = format!("{PREFIX}{}:{first}:{last}", module.name);
    item.text = lines.collect::<Vec<_>>().join("\n");
    sink(item);
    Ok(())
}
