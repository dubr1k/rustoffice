//! Элементы управления `w:sdt`: настройки, текст и место в файле.

mod binding;
mod place;
mod settings;

use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::Control;

use crate::read::inline::node_text;
use crate::spans::Spans;

pub(crate) use place::{is_same, place};

/// Элементы файла, которые понимает модель. Номер в списке — номер элемента
/// в открытом документе.
#[derive(Default)]
pub(crate) struct Controls {
    items: Vec<Known>,
    spans: Spans<u32>,
}

struct Known {
    node: NodeId,
    control: Arc<Control>,
}

impl Controls {
    pub fn read(tree: &XmlTree) -> Self {
        let mut items = Vec::new();
        let mut ranges = Vec::new();
        for node in tree.descendants_named(tree.root(), ns::WORD, "sdt") {
            let Some(content) = tree.child(node, ns::WORD, "sdtContent") else {
                continue;
            };
            let Some(inner) = tree.inner(content).filter(|_| is_single(tree, content)) else {
                continue;
            };
            let Some(mut control) = settings::read(tree, node) else {
                continue;
            };
            let id = items.len() as u32;
            control.id = id;
            ranges.push((inner, id));
            items.push(Known {
                node,
                control: Arc::new(control),
            });
        }
        Self {
            items,
            spans: Spans::new(ranges),
        }
    }

    /// Элемент, внутри которого начинается участок.
    pub fn covering(&mut self, at: usize) -> Option<Arc<Control>> {
        let id = self.spans.covering(at).pop()?;
        self.items.get(id as usize).map(|own| own.control.clone())
    }
}

/// Весь ли текст элемента лежит в одном абзаце, без вложенных элементов.
fn is_single(tree: &XmlTree, content: NodeId) -> bool {
    let has = |name| tree.descendants_named(content, ns::WORD, name).next();
    if has("sdt").is_some() || has("txbxContent").is_some() {
        return false;
    }
    let paragraphs = tree.descendants_named(content, ns::WORD, "p").count();
    // Элемент внутри строки собственных абзацев не содержит.
    paragraphs <= 1
}

/// Текст элемента, каким его видит модель.
fn text(tree: &XmlTree, content: NodeId) -> String {
    let texts = tree.descendants_named(content, ns::WORD, "t");
    texts.map(|node| node_text(tree, node)).collect()
}
