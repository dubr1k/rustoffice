//! Свойства фигуры, абзаца и текста с учётом всех стилей над ними.

use ro_odf::{Props, Scope, Style, Styles};
use ro_slides::{TabKind, TabStop};

use crate::units::emu;

/// Действующие свойства по видам.
#[derive(Debug, Clone, Default)]
pub(super) struct Cloth {
    pub graphic: Props,
    pub paragraph: Props,
    pub text: Props,
    /// Свойства ячейки таблицы.
    pub cell: Props,
    /// Позиции табуляции от отступа абзаца. Лежат вложенными элементами.
    pub stops: Option<Vec<TabStop>>,
}

impl Cloth {
    /// Умолчания файла для фигур.
    pub fn of(styles: &Styles) -> Self {
        let mut output = Self::default();
        for family in ["paragraph", "graphic", "presentation"] {
            if let Some(own) = styles.default(family) {
                output.lay(styles, own);
            }
        }
        output
    }

    /// Кладёт свойства одного стиля поверх действующих.
    pub fn lay(&mut self, styles: &Styles, style: &Style) {
        if let Some(own) = stops(styles, style) {
            self.stops = Some(own);
        }
        let targets = [
            ("graphic", &mut self.graphic),
            ("paragraph", &mut self.paragraph),
            ("text", &mut self.text),
            ("table-cell", &mut self.cell),
        ];
        for (group, target) in targets {
            for (name, value) in style.groups.get(group).into_iter().flatten() {
                put(target, name, value);
            }
        }
    }

    /// Стиль со всеми предками, без умолчаний.
    pub fn dress(&mut self, styles: &Styles, scope: Scope, family: &str, name: &str) {
        let lineage: Vec<&Style> = styles.lineage(scope, family, name).collect();
        // Заливка из стиля абзаца к самой фигуре не относится.
        let kept = matches!(family, "paragraph" | "text").then(|| self.graphic.clone());
        for style in lineage.into_iter().rev() {
            self.lay(styles, style);
        }
        if let Some(kept) = kept {
            self.graphic = kept;
        }
    }

    /// Стиль фигуры. У текста структуры уровень `level` берёт свой стиль
    /// образца: `Обычный-outline3` вместо `Обычный-outline1`.
    pub fn shape(
        &mut self,
        styles: &Styles,
        scope: Scope,
        (family, name): (&'static str, &str),
        level: usize,
    ) {
        let lineage: Vec<&Style> = styles.lineage(scope, family, name).collect();
        let outline = lineage.iter().enumerate().find_map(|(at, style)| {
            let start = style.name.strip_suffix("-outline1")?;
            Some((at, format!("{start}-outline{}", level + 1)))
        });
        let own = match outline.filter(|_| level > 0) {
            Some((at, name)) if styles.find(scope, family, &name).is_some() => {
                self.dress(styles, scope, family, &name);
                &lineage[..at]
            }
            _ => &lineage[..],
        };
        for style in own.iter().rev() {
            self.lay(styles, style);
        }
    }
}

/// Кегль в процентах считается от прежнего.
pub(super) fn put(target: &mut Props, name: &str, value: &str) {
    if name == "fo:font-size"
        && let Some(share) = ro_odf::units::percent(value)
    {
        let known = target.get(name).and_then(|own| ro_odf::units::points(own));
        let size = known.unwrap_or(18.0) * share / 100.0;
        target.insert(name.to_owned(), format!("{size}pt"));
        return;
    }
    // Общий отступ заменяет заданные раньше отступы по сторонам.
    if name == "fo:padding" || name == "fo:border" {
        for side in ["left", "right", "top", "bottom"] {
            target.remove(&format!("{name}-{side}"));
        }
    }
    target.insert(name.to_owned(), value.to_owned());
}

fn stops(styles: &Styles, style: &Style) -> Option<Vec<TabStop>> {
    let part = styles.part(style.scope);
    let node = part.child(style.node, "style:paragraph-properties")?;
    let list = part.child(node, "style:tab-stops")?;
    let stop = |node| {
        let get = |name: &str| part.attribute(node, name);
        Some(TabStop {
            at: emu(&get("style:position")?)?,
            kind: match get("style:type").as_deref() {
                Some("center") => TabKind::Center,
                Some("right") => TabKind::End,
                Some("char") => TabKind::Decimal,
                _ => TabKind::Start,
            },
        })
    };
    let all = part.children(list, "style:tab-stop");
    let mut stops: Vec<TabStop> = all.filter_map(stop).collect();
    stops.sort_by_key(|stop| stop.at);
    Some(stops)
}
