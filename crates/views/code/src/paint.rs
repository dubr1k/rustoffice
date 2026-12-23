//! Раскраска кода цветами темы.

use std::ops::Range;

use egui::text::LayoutJob;
use egui::{Color32, FontId, TextFormat};
use ro_view_kit::{Colors, KindColor};

/// Смысл участка кода.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Keyword,
    Text,
    Number,
    Comment,
    /// Команда сборщика или вёрстки.
    Command,
    Wrong,
}

/// Участок текста в байтах. Между участками обычный текст.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub tone: Tone,
}

fn color(colors: &Colors, tone: Tone) -> Color32 {
    match tone {
        Tone::Keyword => colors.kind(KindColor::Writer),
        Tone::Text => colors.kind(KindColor::Slides),
        Tone::Number => colors.kind(KindColor::Markdown),
        Tone::Comment => colors.success,
        Tone::Command => colors.weak,
        Tone::Wrong => colors.error,
    }
}

/// Текст с цветами. Участки идут по порядку и не пересекаются.
pub(crate) fn job(text: &str, spans: &[Span], font: &FontId, colors: &Colors) -> LayoutJob {
    let mut job = LayoutJob::default();
    // Длинные строки прокручиваются, а не переносятся: иначе номера строк
    // разошлись бы с текстом.
    job.wrap.max_width = f32::INFINITY;
    let plain = TextFormat::simple(font.clone(), colors.text);
    let mut at = 0;
    for span in spans {
        let Some(own) = text.get(span.range.clone()) else {
            continue;
        };
        if let Some(between) = text.get(at..span.range.start) {
            job.append(between, 0.0, plain.clone());
        }
        let format = TextFormat::simple(font.clone(), color(colors, span.tone));
        job.append(own, 0.0, format);
        at = span.range.end;
    }
    job.append(text.get(at..).unwrap_or_default(), 0.0, plain);
    job
}
