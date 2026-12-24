//! Единицы внешнего интерфейса — пункты, множитель задаётся отдельно.
use crate::{CommandError, Formatting};
use ro_i18n::Phrase;
use ro_writer::{
    LayoutEdit as E, LineSpacing as L, PageSetup, ParagraphFormat, TabKind, TabLeader, TabStop,
};

const KINDS: [(&str, TabKind); 5] = [
    ("left", TabKind::Left),
    ("center", TabKind::Center),
    ("right", TabKind::Right),
    ("decimal", TabKind::Decimal),
    ("bar", TabKind::Bar),
];

const LEADERS: [(&str, TabLeader); 6] = [
    ("none", TabLeader::None),
    ("dots", TabLeader::Dots),
    ("hyphens", TabLeader::Hyphens),
    ("line", TabLeader::Line),
    ("heavy", TabLeader::Heavy),
    ("middle_dots", TabLeader::MiddleDots),
];

/// Значение по имени. Пропущенное поле берёт первое из списка.
fn named<T: Copy>(known: &[(&str, T)], name: Option<&str>) -> Option<T> {
    let Some(name) = name else {
        return known.first().map(|(_, value)| *value);
    };
    let found = known.iter().find(|(known, _)| *known == name)?;
    Some(found.1)
}

/// Позиции абзаца в том же виде, в котором их принимает `tabs`.
pub(super) fn tabs(format: &ParagraphFormat) -> Option<String> {
    fn name<T: PartialEq>(known: &[(&'static str, T)], value: &T) -> &'static str {
        let found = known.iter().find(|(_, known)| known == value);
        found.map_or("", |(name, _)| *name)
    }
    let stops: Vec<String> = format
        .stops()
        .map(|stop| {
            let mut text = (f64::from(stop.at) / 20.0).to_string();
            if stop != TabStop::left(stop.at) {
                text = format!("{text}:{}", name(&KINDS, &stop.kind));
            }
            if stop.leader != TabLeader::None {
                text = format!("{text}:{}", name(&LEADERS, &stop.leader));
            }
            text
        })
        .collect();
    (!stops.is_empty()).then(|| stops.join(" "))
}

pub(super) fn parse(f: &Formatting, mut page: PageSetup) -> Result<E, CommandError> {
    let invalid = || {
        CommandError::invalid(&Phrase::new(
            "Проверьте layout и layout_value",
            "Check layout and layout_value",
        ))
    };
    let key = f.layout.as_deref().ok_or_else(invalid)?;
    let v = f.layout_value.as_deref().ok_or_else(invalid)?;
    let points = |v: &str, factor: f64| -> Result<i32, CommandError> {
        let value = v.replace(',', ".").parse::<f64>().map_err(|_| invalid())? * factor;
        if !value.is_finite() || value.abs() > 31680.0 {
            return Err(invalid());
        }
        Ok(value.round() as i32)
    };
    let amount = |factor| points(v, factor);
    let n = || amount(20.0);
    let flag = || v.parse::<bool>().map_err(|_| invalid());
    Ok(match key {
        "column_width" => E::ColumnWidth(n()?),
        "image_wrap" => E::WrapImage(super::writer_shape::wrap(v, None).ok_or_else(invalid)?),
        // Проценты слева, сверху, справа и снизу или `none`.
        "image_correction" => {
            E::CorrectImage(crate::formatting::image_correction(v).ok_or_else(invalid)?)
        }
        "image_crop" => E::CropImage(crate::formatting::image_crop(v).ok_or_else(invalid)?),
        "image_rotation" => E::TurnImage(v.parse().map_err(|_| invalid())?),
        "image_width" => E::ImageWidth(n()?),
        "image_height" => E::ImageHeight(n()?),
        "before" if v == "auto" => E::AutoBefore,
        "before" if v == "inherit" => E::InheritBefore,
        "after" if v == "auto" => E::AutoAfter,
        "after" if v == "inherit" => E::InheritAfter,
        "before" => E::Before(n()?),
        "after" => E::After(n()?),
        "left" => E::Left(n()?),
        "right" => E::Right(n()?),
        "first" => E::First(n()?),
        "tab" => E::Tab(n()?),
        "tabs" => {
            let mut stops = Vec::new();
            for value in v.split_whitespace().filter(|_| v != "none") {
                if stops.len() == ro_writer::ParagraphFormat::MAX_TABS {
                    return Err(invalid());
                }
                let mut fields = value.split(':');
                let at = points(fields.next().unwrap_or_default(), 20.)?;
                let kind = named(&KINDS, fields.next()).ok_or_else(invalid)?;
                let leader = named(&LEADERS, fields.next()).ok_or_else(invalid)?;
                if fields.next().is_some() {
                    return Err(invalid());
                }
                stops.push(TabStop { at, kind, leader });
            }
            if stops.is_empty() && v != "none" {
                return Err(invalid());
            }
            E::Tabs(stops)
        }
        "exact" => E::Line(L::Exact(n()?)),
        "at_least" => E::Line(L::AtLeast(n()?)),
        "multiple" => E::Line(L::Multiple(amount(240.0)?)),
        "section" => E::Section(super::writer_section::start(v).ok_or_else(invalid)?),
        "different_first" => E::FirstPage(flag()?),
        "columns" => E::Columns(v.parse().map_err(|_| invalid())?),
        "column_gap" => E::ColumnGap(u32::try_from(n()?).map_err(|_| invalid())?),
        "column_widths" => {
            let points = |v: &str| u32::try_from(points(v, 20.0).ok()?).ok();
            E::OwnColumns(super::writer_section::columns(v, points).ok_or_else(invalid)?)
        }
        "start" => E::Start(if v == "auto" {
            None
        } else {
            Some(v.parse().map_err(|_| invalid())?)
        }),
        "different_even" => E::EvenPages(flag()?),
        key if let Some(index) = super::writer_band::index(key) => E::Band(index, v.into()),
        key if let Some(index) = key.strip_prefix("own_").and_then(super::writer_band::index) => {
            E::OwnBand(index, flag()?)
        }
        "orientation" => {
            if !matches!(v, "landscape" | "portrait") {
                return Err(invalid());
            }
            if (v == "landscape") != (page.width > page.height) {
                std::mem::swap(&mut page.width, &mut page.height);
            }
            E::Paper(page)
        }
        _ => {
            let value = u32::try_from(n()?).map_err(|_| invalid())?;
            *match key {
                "width" => &mut page.width,
                "height" => &mut page.height,
                "margin_left" => &mut page.margin_left,
                "margin_right" => &mut page.margin_right,
                "margin_top" => &mut page.margin_top,
                "margin_bottom" => &mut page.margin_bottom,
                "header_distance" => &mut page.header,
                "footer_distance" => &mut page.footer,
                _ => return Err(invalid()),
            } = value;
            E::Paper(page)
        }
    })
}
