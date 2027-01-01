//! Встроенные записи и параметры проигрывателя Impress.

use ro_codecs::xml::NodeId;
use ro_odf::Part;
use ro_slides::Playback;

/// Расширение для имени части и MIME для манифеста и draw:plugin.
pub(crate) fn format(name: &str) -> Option<(&'static str, &'static str)> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "mp4" => ("mp4", "video/mp4"),
        "m4v" => ("m4v", "video/x-m4v"),
        "mov" => ("mov", "video/quicktime"),
        "avi" => ("avi", "video/x-msvideo"),
        "wmv" => ("wmv", "video/x-ms-wmv"),
        "webm" => ("webm", "video/webm"),
        "mp3" => ("mp3", "audio/mpeg"),
        "wav" => ("wav", "audio/x-wav"),
        "m4a" => ("m4a", "audio/mp4"),
        "wma" => ("wma", "audio/x-ms-wma"),
        _ => return None,
    })
}

/// В показе Slides обычная громкость PowerPoint соответствует полному
/// системному уровню. В Impress он обозначен нулём децибел.
fn volume(db: i16) -> u32 {
    let gain = 10_f64.powf(f64::from(db.clamp(-100, 0)) / 20.0);
    (f64::from(Playback::default().volume) * gain).round() as u32
}

pub(crate) fn read(part: &Part, plugin: NodeId) -> (Playback, bool) {
    let mut playback = Playback::default();
    let mut mute = false;
    let mut limited = false;
    for param in part.children(plugin, "draw:param") {
        let Some(value) = part.attribute(param, "draw:value") else {
            continue;
        };
        let on = matches!(value.trim(), "true" | "1");
        match part.attribute(param, "draw:name").as_deref() {
            Some("Loop") => playback.loops = on,
            Some("Mute") => mute = on,
            Some("VolumeDB") => {
                if let Ok(db) = value.trim().parse() {
                    playback.volume = volume(db);
                    limited = !(-100..=0).contains(&db);
                } else {
                    limited = true;
                }
            }
            _ => {}
        }
    }
    if mute {
        limited |= playback.volume != Playback::default().volume;
        playback.volume = 0;
    }
    (playback, limited)
}

pub(crate) fn write(playback: Playback) -> (String, bool) {
    let loops = playback.loops;
    let mute = playback.volume == 0;
    let db = if mute {
        0
    } else {
        let ratio = f64::from(playback.volume) / f64::from(Playback::default().volume);
        (20.0 * ratio.min(1.0).log10()).round() as i16
    };
    let rounded = !mute && volume(db) != playback.volume;
    let xml = format!(
        r#"<draw:param draw:name="Loop" draw:value="{loops}"/><draw:param draw:name="Mute" draw:value="{mute}"/><draw:param draw:name="VolumeDB" draw:value="{db}"/>"#
    );
    (xml, rounded)
}

pub(crate) fn play(shape: ro_slides::ShapeId, delay: u32, duration: u32) -> ro_slides::Effect {
    use ro_slides::{Action, Change, Effect, EffectClass, Start};
    let play = Change::Command {
        name: "playFrom(0.0)".to_owned(),
    };
    Effect {
        shape,
        class: EffectClass::Media,
        preset: 1,
        start: Start::Click,
        delay,
        actions: vec![Action::new(play, 0, duration)],
        ..Effect::default()
    }
}
