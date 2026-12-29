//! Готовые фигуры из приложения к ECMA-376.
//!
//! Файл `presets.txt` повторяет `presetShapeDefinitions.xml` стандарта в
//! короткой записи. Происхождение и правила записи описаны в решении 0010.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::{Definition, Guide, Handle, HandleAxis, PathDefinition, Shade, Step};

const SOURCE: &str = include_str!("presets.txt");

fn index() -> &'static HashMap<&'static str, &'static str> {
    static INDEX: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    INDEX.get_or_init(|| definitions(SOURCE))
}

fn definitions(source: &str) -> HashMap<&str, &str> {
    source
        .split('@')
        .skip(1)
        .filter_map(|part| part.split_once('\n'))
        .map(|(name, body)| (name.trim_end_matches('\r'), body))
        .collect()
}

#[test]
fn preset_names_are_the_same_with_windows_line_endings() {
    let lf = SOURCE.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    let windows = definitions(&crlf);
    for (name, body) in definitions(&lf) {
        assert!(windows.contains_key(name), "{name}");
        assert!(windows[name].lines().eq(body.lines()), "{name}");
    }
}

/// Имена всех фигур стандарта.
pub fn names() -> Vec<&'static str> {
    let mut names: Vec<&str> = index().keys().copied().collect();
    names.sort_unstable();
    names
}

/// Определение фигуры. Разбирается один раз.
pub(super) fn find(name: &str) -> Option<Arc<Definition>> {
    static KNOWN: OnceLock<Mutex<HashMap<&'static str, Arc<Definition>>>> = OnceLock::new();
    let (name, body) = index().get_key_value(name)?;
    let known = KNOWN.get_or_init(Mutex::default);
    let mut known = known
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let entry = known.entry(name).or_insert_with(|| Arc::new(parse(body)));
    Some(Arc::clone(entry))
}

fn parse(body: &str) -> Definition {
    let mut output = Definition::default();
    for line in body.lines() {
        let mut words = line.split(' ');
        let kind = words.next().unwrap_or_default();
        let words: Vec<String> = words.map(str::to_owned).collect();
        read(&mut output, kind, words);
    }
    output
}

fn read(output: &mut Definition, kind: &str, mut words: Vec<String>) {
    let mut step = |step: Option<Step>| {
        if let (Some(path), Some(step)) = (output.paths.last_mut(), step) {
            path.steps.push(step);
        }
    };
    match kind {
        "a" | "g" if words.len() > 1 => {
            let guide = Guide {
                name: words.remove(0),
                formula: words,
            };
            match kind {
                "a" => output.adjust.push(guide),
                _ => output.guides.push(guide),
            }
        }
        "h" | "o" if words.len() == 8 => {
            let axis = |at: usize| {
                (words[at] != "-").then(|| HandleAxis {
                    guide: words[at].clone(),
                    min: words[at + 1].clone(),
                    max: words[at + 2].clone(),
                })
            };
            output.handles.push(Handle {
                axes: [axis(0), axis(3)],
                x: words[6].clone(),
                y: words[7].clone(),
                is_polar: kind == "o",
            });
        }
        "r" => output.text = words.try_into().ok(),
        "p" if words.len() == 4 => output.paths.push(PathDefinition {
            width: words[0].parse().ok(),
            height: words[1].parse().ok(),
            shade: shade(&words[2]),
            is_stroked: words[3] == "1",
            steps: Vec::new(),
        }),
        "M" => step(words.try_into().ok().map(Step::Move)),
        "L" => step(words.try_into().ok().map(Step::Line)),
        "Q" => step(words.try_into().ok().map(Step::Quadratic)),
        "C" => step(words.try_into().ok().map(Step::Cubic)),
        "A" => step(words.try_into().ok().map(Step::Arc)),
        "Z" => step(Some(Step::Close)),
        _ => {}
    }
}

fn shade(name: &str) -> Shade {
    match name {
        "none" => Shade::None,
        "lighten" => Shade::Lighten,
        "lightenLess" => Shade::LightenLess,
        "darken" => Shade::Darken,
        "darkenLess" => Shade::DarkenLess,
        _ => Shade::Normal,
    }
}

impl Shade {
    /// Значение атрибута `fill` контура.
    pub fn parse(name: &str) -> Self {
        shade(name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "norm",
            Self::None => "none",
            Self::Lighten => "lighten",
            Self::LightenLess => "lightenLess",
            Self::Darken => "darken",
            Self::DarkenLess => "darkenLess",
        }
    }
}
