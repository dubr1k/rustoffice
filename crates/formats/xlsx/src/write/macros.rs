//! Проект VBA книги.

use ro_codecs::Patch;
use ro_opc::{Package, ns};
use ro_sheets::Workbook;

use super::after;
use crate::{XlsxError, XlsxFile};

/// Записывает проект. Книга и её модуль связаны именем в настройках: без него
/// Excel завёл бы для книги ещё один модуль.
pub fn write(file: &XlsxFile, workbook: &Workbook, package: &mut Package) -> Result<(), XlsxError> {
    let project = workbook.macros.as_deref();
    ro_vba::to_package(package, &file.main, project)?;
    let layouts = workbook.layouts.iter();
    let sheets: Vec<&str> = layouts.filter_map(|own| own.code_name.as_deref()).collect();
    let Some(name) = project.and_then(|own| ro_vba::own_module(own, &sheets)) else {
        return Ok(());
    };
    let tree = package.xml(&file.main)?;
    let mut patch = Patch::new();
    match tree.child(tree.root(), ns::SHEET, "workbookPr") {
        Some(node) if tree.attribute(node, "codeName").is_some() => return Ok(()),
        Some(node) => patch.set_attribute(&tree, node, "codeName", Some(name)),
        None => {
            let at = after(&tree, &["fileVersion", "fileSharing"]);
            let prefix = tree.prefix(tree.root());
            let name = ro_codecs::xml::escape_attribute(name);
            patch.insert(at, format!("<{prefix}workbookPr codeName=\"{name}\"/>"));
        }
    }
    package.patch(&file.main, patch)?;
    Ok(())
}
