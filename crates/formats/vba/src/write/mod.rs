//! Запись проекта. Исходный файл проекта правится, а не строится заново:
//! ссылки, формы и настройки, которых модель не хранит, остаются прежними.
//!
//! Скомпилированный код не записывается. Office соберёт его сам из текста,
//! поэтому выполняться будет то, что видно в редакторе.

mod blank;
mod listing;
mod names;
mod settings;

use ro_codecs::charset::Charset;
use ro_codecs::{CodecError, Limits};
use ro_compound::Storage;
use ro_i18n::Phrase;
use ro_macros::{Module, Project};

use crate::dir::charset;
use crate::place::{from_bytes, from_storage};
use crate::{CODE, compression};

/// Поток без скомпилированного кода: MS-OVBA 2.3.4.1.
const NO_CACHE: [u8; 7] = [0xCC, 0x61, 0xFF, 0xFF, 0, 0, 0];
const LISTING: &str = "VBA/dir";
const CACHE: &str = "VBA/_VBA_PROJECT";
const SETTINGS: &str = "PROJECT";
const NAMES: &str = "PROJECTwm";
/// Кодовые страницы нового проекта: берётся первая, где есть все буквы кода.
const PAGES: [u16; 8] = [1252, 1251, 1250, 1253, 1254, 1257, 932, 936];

/// Составной файл проекта. Нетронутый проект возвращается прежними байтами.
pub fn to_bytes(project: &Project, limits: &Limits) -> Result<Vec<u8>, CodecError> {
    if is_original(project, limits) {
        return Ok(project.source.to_vec());
    }
    ro_compound::write(&assembled(project, limits)?, limits)
}

/// Папка проекта для DOC и XLS.
pub fn to_storage(project: &Project, limits: &Limits) -> Result<Storage, CodecError> {
    match is_original(project, limits) {
        true => ro_compound::open(&project.source, limits),
        false => assembled(project, limits),
    }
}

fn is_original(project: &Project, limits: &Limits) -> bool {
    !project.source.is_empty() && from_bytes(&project.source, limits) == *project
}

/// Знак, которого нет в кодовой странице проекта, и модуль с ним. Редактор VBA
/// хранит код не в Юникоде, такой знак превратился бы в вопросительный.
pub fn unwritable(project: &Project) -> Option<(String, char)> {
    let charset = match project.source.is_empty() {
        true => charset(page(project)),
        false => charset(project.code_page),
    };
    let mut modules = project.modules.iter();
    modules.find_map(|module| {
        let texts = [&module.name, &module.code];
        let is_lost = texts.iter().any(|own| !charset.encode(own).1);
        let mut letters = texts.iter().flat_map(|own| own.chars());
        let lost = is_lost.then(|| letters.find(|own| !charset.encode(&own.to_string()).1));
        Some((module.name.clone(), lost??))
    })
}

fn page(project: &Project) -> u16 {
    let lost = |page: &u16| {
        let charset = charset(*page);
        let texts = project.modules.iter();
        let texts = texts.flat_map(|own| [&own.name, &own.code]);
        let texts = texts.filter(|own| !charset.encode(own).1);
        let letters = texts.flat_map(|own| own.chars());
        letters
            .filter(|own| !charset.encode(&own.to_string()).1)
            .count()
    };
    // Если подходящей нет, сообщение назовёт действительно чужой знак.
    PAGES.into_iter().min_by_key(lost).unwrap_or(1252)
}

fn assembled(project: &Project, limits: &Limits) -> Result<Storage, CodecError> {
    if project.is_damaged || project.modules.iter().any(|own| own.is_damaged) {
        return Err(refused(Phrase::new(
            "запись повреждённого проекта VBA",
            "writing a damaged VBA project",
        )));
    }
    let (mut root, code_page) = match project.source.is_empty() {
        true => {
            let page = page(project);
            (blank::storage(project, page), page)
        }
        false => (
            ro_compound::open(&project.source, limits)?,
            project.code_page,
        ),
    };
    let charset = charset(code_page);
    if unwritable(project).is_some() {
        return Err(refused(Phrase::new(
            "код VBA со знаками, которых нет в кодировке проекта,",
            "VBA code with characters the project encoding lacks",
        )));
    }
    let before = from_storage(&root, limits);
    let plan = Plan::new(&before, project);
    modules(&mut root, &before, &plan, charset);
    listing::write(&mut root, &plan, charset)?;
    settings::write(&mut root, &before, &plan, charset);
    names::write(&mut root, project, charset);
    root.set_stream(CACHE, NO_CACHE.to_vec());
    let again = from_storage(&root, limits);
    match again.says_same(project) {
        true => Ok(root),
        false => Err(CodecError::malformed(
            "vbaProject",
            "written modules differ",
        )),
    }
}

fn refused(what: Phrase) -> CodecError {
    CodecError::unsupported(what, "vbaProject")
}

/// Модули в порядке новой записи и потоки, в которых они лежат.
struct Plan<'a> {
    modules: Vec<Placed<'a>>,
}

struct Placed<'a> {
    module: &'a Module,
    stream: String,
    is_new: bool,
}

impl<'a> Plan<'a> {
    fn new(before: &Project, project: &'a Project) -> Self {
        let mut taken: Vec<String> = before
            .modules
            .iter()
            .map(|own| own.stream.to_lowercase())
            .collect();
        let known = taken.clone();
        let modules = project.modules.iter().map(|module| {
            let own = module.stream.to_lowercase();
            if !own.is_empty() && known.contains(&own) {
                return Placed {
                    module,
                    stream: module.stream.clone(),
                    is_new: false,
                };
            }
            // Место с таким именем ещё занимает удалённый или переименованный.
            let names = (0..).map(|number| match number {
                0 => module.name.clone(),
                _ => format!("{}{number}", module.name),
            });
            let mut free = names.filter(|name| {
                let name = name.to_lowercase();
                !taken.contains(&name) && name != "dir" && name != "_vba_project"
            });
            let stream = free.next().unwrap_or_default();
            taken.push(stream.to_lowercase());
            Placed {
                module,
                stream,
                is_new: true,
            }
        });
        Self {
            modules: modules.collect(),
        }
    }

    fn of_stream(&self, stream: &str) -> Option<&Placed<'a>> {
        let mut known = self.modules.iter().filter(|own| !own.is_new);
        known.find(|own| own.stream.eq_ignore_ascii_case(stream) || own.stream == stream)
    }
}

/// Потоки модулей. У нетронутого модуля текст остаётся прежними байтами.
fn modules(root: &mut Storage, before: &Project, plan: &Plan, charset: Charset) {
    let offsets = listing::offsets(root);
    let mut kept: Vec<(String, Vec<u8>)> = Vec::new();
    for placed in &plan.modules {
        let path = format!("{CODE}/{}", placed.stream);
        let module = placed.module;
        let mut known = before.modules.iter();
        let known = known.find(|own| !placed.is_new && own.stream == placed.stream);
        let is_same =
            known.is_some_and(|own| own.header == module.header && own.code == module.code);
        let offset = offsets.iter().find(|(name, _)| *name == placed.stream);
        let raw = match (is_same, offset) {
            (true, Some((_, offset))) => root.stream(&path).and_then(|own| own.get(*offset..)),
            _ => None,
        };
        let bytes = raw.map(<[u8]>::to_vec).unwrap_or_else(|| {
            let text = format!("{}{}", module.header, module.code).replace('\n', "\r\n");
            compression::pack(&charset.encode(&text).0)
        });
        kept.push((path, bytes));
    }
    for module in &before.modules {
        if plan.of_stream(&module.stream).is_none() {
            root.remove(&format!("{CODE}/{}", module.stream));
        }
    }
    // Сведения для уже собранного кода без него не нужны.
    let entries = root.storage(CODE).into_iter().flat_map(Storage::entries);
    let caches: Vec<String> = entries
        .filter(|(name, _)| name.to_ascii_lowercase().starts_with("__srp_"))
        .map(|(name, _)| format!("{CODE}/{name}"))
        .collect();
    for path in caches {
        root.remove(&path);
    }
    for (path, bytes) in kept {
        root.set_stream(&path, bytes);
    }
}
