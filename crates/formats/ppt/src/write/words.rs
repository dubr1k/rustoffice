//! Текст фигуры: знаки, оформление, поля, ссылки и линейка.

use ro_codecs::bytes::Put;
use ro_slides::{Bullet, LINE_BREAK, LevelStyle, TextParagraph, TextRun, TextStyle};

use super::links::Links;
use super::loss::{Loss, Losses};
use super::numbering::Numbering;
use super::records::atom;
use super::steps::{LEVELS, Levels, Step, Tongue, Voice, stops};
use crate::ids;

/// Знак, на месте которого стоит поле.
const FIELD: u16 = 0x2A;
const PARAGRAPH: u16 = 0x0D;

/// Готовый текст фигуры.
#[derive(Debug, Default)]
pub struct Words {
    /// Вид текста, знаки, оформление и ссылки.
    pub records: Vec<u8>,
    /// Отступы уровней, если они свои.
    pub ruler: Vec<u8>,
    pub numbering: Option<Vec<u8>>,
}

/// Оформление участками: сколько знаков и какие правки.
type Runs = Vec<(u32, Vec<u8>)>;

fn add(runs: &mut Runs, count: usize, look: Vec<u8>) {
    match runs.last_mut() {
        Some((known, last)) if *last == look => *known += count as u32,
        _ => runs.push((count as u32, look)),
    }
}

fn joined(runs: &Runs) -> Vec<u8> {
    let mut output = Vec::new();
    for (count, look) in runs {
        output.put_u32(*count);
        output.put(look);
    }
    output
}

/// Знаки текста. Служебные у PowerPoint значат своё.
fn symbols(text: &str) -> impl Iterator<Item = u16> {
    let own = text.chars().map(|own| match own {
        '\n' => LINE_BREAK,
        own => own,
    });
    let own = own.filter(|own| *own >= ' ' || matches!(*own, '\t' | LINE_BREAK));
    own.collect::<String>()
        .encode_utf16()
        .collect::<Vec<u16>>()
        .into_iter()
}

/// Запись о виде текста.
pub fn head(kind: u16) -> Vec<u8> {
    atom(ids::TEXT_HEADER, 0, &u32::from(kind).to_le_bytes())
}

/// Текст без собственного оформления.
pub fn plain(kind: u16, text: &str) -> Vec<u8> {
    let mut data = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            data.put_u16(PARAGRAPH);
        }
        symbols(line).for_each(|unit| data.put_u16(unit));
    }
    [head(kind), atom(ids::TEXT_WIDE, 0, &data)].concat()
}

fn place(record: u16, at: usize) -> Vec<u8> {
    atom(record, 0, &(at as u32).to_le_bytes())
}

pub struct Source<'a> {
    pub kind: u16,
    pub text: &'a [TextParagraph],
    pub levels: &'a [LevelStyle],
    /// Уровни образца: их фигура и так наследует.
    pub base: &'a Levels,
    /// Запись, которой отмечено поле: у колонтитулов образца она своя.
    pub field: u16,
}

pub fn write(
    source: &Source,
    tongue: &mut Tongue,
    links: &mut Links,
    losses: &mut Losses,
) -> Words {
    let mut units = Vec::new();
    let (mut lines, mut voices): (Runs, Runs) = (Vec::new(), Vec::new());
    let (mut fields, mut actions) = (Vec::new(), Vec::new());
    let usual = LevelStyle::default();
    let level = |line: &TextParagraph| source.levels.get(usize::from(line.level));
    let bullet = |line: &TextParagraph| {
        let own = line.bullet.clone();
        own.unwrap_or_else(|| level(line).and_then(|level| level.bullet.clone()))
    };
    let is_number = |line| matches!(bullet(line), Some(Bullet::Number(_)));
    let mut numbering = source.text.iter().any(is_number).then(Numbering::default);
    let mut places: [Option<Step>; LEVELS] = Default::default();

    for (index, line) in source.text.iter().enumerate() {
        if index > 0 {
            units.push(PARAGRAPH);
        }
        let start = units.len();
        let depth = usize::from(line.level).min(LEVELS - 1);
        tongue.is_rough |= usize::from(line.level) >= LEVELS;
        let own = level(line).unwrap_or(&usual);
        let base = source.base.get(depth);
        let mark = numbering
            .as_mut()
            .map(|own| own.mark(bullet(line).as_ref()));
        let mut look = |style: &TextStyle| {
            let mut output = Vec::new();
            let voice: Voice = tongue.voice(style, own);
            voice.put(base.map(|(_, voice)| voice), mark, &mut output);
            output
        };
        for run in &line.runs {
            let from = units.len();
            if run.is_number || run.date_format.is_some() {
                fields.push((from, run.date_format));
                units.push(FIELD);
            } else {
                units.extend(symbols(&run.text));
            }
            if units.len() == from {
                continue;
            }
            add(&mut voices, units.len() - from, look(&run.style));
            if let Some(link) = &run.link {
                match links.action(link) {
                    Some(action) => actions.push((from, units.len(), action)),
                    None => losses.add(Loss::Link),
                }
            }
        }
        // Знак конца абзаца есть и у последнего, хотя в тексте его нет.
        let last = line.runs.last().map(|run: &TextRun| &run.style);
        add(&mut voices, 1, look(last.unwrap_or(&TextStyle::default())));
        let step = tongue.step(line, own);
        let mut data = (depth as u16).to_le_bytes().to_vec();
        step.put(base.map(|(step, _)| step), false, &mut data);
        add(&mut lines, units.len() - start + 1, data);
        // У абзацев одного текста не бывает разных позиций.
        let first = places.iter().flatten().next();
        tongue.is_rough |= first.is_some_and(|first| first.tabs != step.tabs);
        places[depth].get_or_insert(step);
    }

    if std::mem::take(&mut tongue.is_rough) {
        losses.add(Loss::Text);
    }
    let mut records = head(source.kind);
    if !units.is_empty() {
        let mut data = Vec::new();
        units.iter().for_each(|unit| data.put_u16(*unit));
        records.put(&atom(ids::TEXT_WIDE, 0, &data));
        let style = [joined(&lines), joined(&voices)].concat();
        records.put(&atom(ids::TEXT_STYLE, 0, &style));
        for (at, date) in fields {
            if let Some(index) = date {
                let mut data = (at as u32).to_le_bytes().to_vec();
                data.extend_from_slice(&[index, 0, 0, 0]);
                records.put(&atom(ids::DATE_FIELD, 0, &data));
            } else {
                records.put(&place(source.field, at));
            }
        }
        for (start, end, action) in actions {
            records.put(&action);
            let mut range = Vec::new();
            range.put_u32(start as u32);
            range.put_u32(end as u32);
            records.put(&atom(ids::LINK_RANGE, 0, &range));
        }
    }
    Words {
        records,
        ruler: ruler(&places, source.base),
        numbering: numbering.map(|own| own.write()),
    }
}

/// Табуляция и отступы уровней, которые отличаются от образца.
fn ruler(places: &[Option<Step>; LEVELS], base: &Levels) -> Vec<u8> {
    let mut mask = 0_u32;
    let mut data = Vec::new();
    // Линейка одна на весь текст: берётся табуляция первого уровня, где она
    // своя.
    let tabs = places.iter().enumerate().find_map(|(level, own)| {
        let own = &own.as_ref()?.tabs;
        let known = base.get(level).map(|(step, _)| &step.tabs);
        (known != Some(own)).then_some(own)
    });
    if let Some((step, own)) = tabs {
        mask |= 0b101;
        data.put_u16(*step);
        stops(own, &mut data);
    }
    for (level, own) in places.iter().enumerate() {
        let Some(own) = own else {
            continue;
        };
        let known = base.get(level).map(|(step, _)| step);
        if known.is_none_or(|known| known.margin != own.margin) {
            mask |= 1 << (3 + level);
            data.put_u16(own.margin as u16);
        }
        if known.is_none_or(|known| known.first != own.first) {
            mask |= 1 << (8 + level);
            data.put_u16(own.first as u16);
        }
    }
    if mask == 0 {
        return Vec::new();
    }
    atom(ids::RULER, 0, &[mask.to_le_bytes().to_vec(), data].concat())
}
