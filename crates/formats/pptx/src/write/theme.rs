//! Цвета и шрифты темы.

use ro_codecs::Patch;
use ro_opc::ns;
use ro_slides::shapes::Theme;

use super::parts::Parts;
use crate::PptxError;
use crate::read::related;

pub(super) fn write(
    parts: &mut Parts<'_>,
    master: &str,
    old: &Theme,
    new: &Theme,
) -> Result<(), PptxError> {
    let Some(part) = related(&parts.package, master, "theme")? else {
        return Err(PptxError::MissingMedia);
    };
    let tree = parts.package.xml(&part)?;
    let root = tree.root();
    let mut patch = Patch::new();
    if new.name != old.name {
        patch.set_attribute(&tree, root, "name", Some(&new.name));
    }
    let scheme = tree
        .descendants_named(root, ns::DRAWING, "clrScheme")
        .next();
    if let Some(scheme) = scheme {
        if new.colors != old.colors {
            patch.set_attribute(&tree, scheme, "name", Some(&new.name));
        }
        for node in tree.elements(scheme) {
            let Some(index) = Theme::index(tree.local_name(node)) else {
                continue;
            };
            let [r, g, b] = new.colors[usize::from(index)];
            if new.colors[usize::from(index)] != old.colors[usize::from(index)]
                && let Some(inner) = tree.inner(node)
            {
                let p = tree.prefix(node);
                let xml = format!("<{p}srgbClr val=\"{r:02X}{g:02X}{b:02X}\"/>");
                patch.replace(inner, xml);
            }
        }
    }
    let fonts = [
        ("majorFont", &old.major, &new.major),
        ("minorFont", &old.minor, &new.minor),
    ];
    for (group, before, after) in fonts {
        let node = tree.descendants_named(root, ns::DRAWING, group).next();
        let latin = node.and_then(|node| tree.child(node, ns::DRAWING, "latin"));
        if before != after
            && let Some(latin) = latin
        {
            patch.set_attribute(&tree, latin, "typeface", Some(after));
            // Сведения о прежнем шрифте новому не подходят.
            patch.set_attribute(&tree, latin, "panose", None);
        }
    }
    parts.package.patch(&part, patch)?;
    Ok(())
}
