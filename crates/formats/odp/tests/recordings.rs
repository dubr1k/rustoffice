//! Встроенные записи и параметры проигрывателя LibreOffice Impress.

use ro_codecs::Limits;
use ro_odf::{Bundle, Family, OdfFile};
use ro_slides::{Playback, Presentation};

fn source() -> Presentation {
    source_with("")
}

fn source_with(commands: &str) -> Presentation {
    let mut packed = Bundle::default();
    packed.add("Media/clip.wav", "audio/x-wav", b"RIFF-sample".to_vec());
    packed.add("Media/clip.mp4", "video/mp4", b"sample-video".to_vec());
    let body = r#"<office:body><office:presentation><draw:page draw:name="A">
        <draw:frame xml:id="sound" svg:width="3cm" svg:height="2cm">
            <draw:plugin xlink:href="Media/clip.wav" draw:mime-type="audio/x-wav">
                <draw:param draw:name="Loop" draw:value="true"/>
                <draw:param draw:name="Mute" draw:value="true"/>
                <draw:param draw:name="VolumeDB" draw:value="-10"/>
            </draw:plugin>
        </draw:frame>
        <draw:frame draw:id="movie" svg:width="5cm" svg:height="3cm">
            <draw:plugin xlink:href="Media/clip.mp4" draw:mime-type="video/mp4">
                <draw:param draw:name="VolumeDB" draw:value="-20"/>
                <draw:param draw:name="Mute" draw:value="false"/>
            </draw:plugin>
        </draw:frame>
        </draw:page></office:presentation></office:body>"#;
    let body = body.replace("</draw:page>", &format!("{commands}</draw:page>"));
    let bytes = packed
        .finish(Family::Slides, &body, "", &Default::default())
        .unwrap();
    let file = OdfFile::open(bytes, Limits::default()).unwrap();
    ro_odp::read(&file).unwrap().0
}

fn verify(deck: &Presentation) {
    let shapes = &deck.slides[0].shapes;
    assert_eq!(shapes.len(), 2);
    let sound = shapes[0].track.as_ref().unwrap();
    let movie = shapes[1].track.as_ref().unwrap();
    assert!(!sound.is_video && movie.is_video);
    assert_eq!(deck.media[&sound.resource].bytes.as_ref(), b"RIFF-sample");
    assert_eq!(deck.media[&movie.resource].bytes.as_ref(), b"sample-video");
    assert_eq!(
        sound.playback,
        Playback {
            volume: 0,
            loops: true,
            ..Default::default()
        }
    );
    assert_eq!(
        movie.playback,
        Playback {
            volume: 8_000,
            ..Default::default()
        }
    );
}

#[test]
fn loop_mute_and_volume_survive_a_copy() {
    let deck = source();
    verify(&deck);
    let limits = Limits::default();
    let (bytes, _) = ro_odp::write(&deck, &|_| None, &limits).unwrap();
    let file = OdfFile::open(bytes, limits).unwrap();
    let manifest = std::str::from_utf8(file.resource("META-INF/manifest.xml").unwrap()).unwrap();
    assert!(manifest.contains("audio/x-wav"));
    assert!(manifest.contains("video/mp4"));
    verify(&ro_odp::read(&file).unwrap().0);
}

#[test]
fn missing_poster_does_not_remove_embedded_media() {
    let mut deck = source();
    deck.slides[0].shapes[0].resource = None;
    let limits = Limits::default();
    let (bytes, notices) = ro_odp::write(&deck, &|_| None, &limits).unwrap();
    assert!(!notices.is_empty());
    let file = OdfFile::open(bytes, limits).unwrap();
    let again = ro_odp::read(&file).unwrap().0;
    assert_eq!(again.slides[0].shapes.len(), 2);
    verify(&again);
}

fn steps(first: &str, second: &str) -> String {
    let command = |id: &str, delay: &str, length: &str| {
        format!(
            r#"
    <anim:par smil:begin="next" smil:fill="hold">
      <anim:par smil:begin="0s" smil:fill="hold">
        <anim:par smil:begin="{delay}" smil:fill="hold" presentation:node-type="on-click" presentation:preset-class="media-call" presentation:preset-id="">
          <anim:command smil:begin="0s" smil:dur="{length}" smil:fill="hold" smil:targetElement="{id}" anim:command="play"/>
        </anim:par>
      </anim:par>
    </anim:par>"#
        )
    };
    format!(
        r#"<anim:par presentation:node-type="timing-root">
    <anim:seq presentation:node-type="main-sequence">{}{}</anim:seq></anim:par>"#,
        command(first, "0.24s", "1.6s"),
        command(second, "0.15s", "1.5s")
    )
}

#[test]
fn media_commands_follow_the_click_sequence_not_the_drawing_order() {
    let deck = source_with(&steps("movie", "sound"));
    let slide = &deck.slides[0];
    assert_eq!(slide.effects.len(), 2);
    assert_eq!(slide.effects[0].shape, slide.shapes[1].id);
    assert_eq!(slide.effects[0].delay, 240);
    assert_eq!(slide.effects[0].actions[0].duration, 1600);
    assert_eq!(slide.effects[1].shape, slide.shapes[0].id);
    let mut session = ro_slides::SlidesSession::new(deck.clone());
    session
        .commit(
            deck.change_effect(slide.id, 1, |effect| effect.delay = 390)
                .unwrap(),
        )
        .unwrap();
    let limits = Limits::default();
    let (bytes, notes) = ro_odp::write(session.model(), &|_| None, &limits).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let file = OdfFile::open(bytes, limits).unwrap();
    let (copy, notes) = ro_odp::read(&file).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    verify(&copy);
    assert_eq!(copy.slides[0].effects, session.model().slides[0].effects);
    assert!(session.undo());
    assert_eq!(session.model(), &deck);
}

#[test]
fn missing_targets_do_not_start_another_recording_with_the_wrong_timing() {
    for xml in [
        steps("other", "sound"),
        steps("sound", "sound"),
        steps("sound", "movie").replace("0.24s", "indefinite"),
    ] {
        let deck = source_with(&xml);
        let slide = &deck.slides[0];
        assert_eq!(slide.effects.len(), 2);
        for (shape, effect) in slide.shapes.iter().zip(&slide.effects) {
            assert_eq!(shape.id, effect.shape);
            assert_eq!(effect.delay, 0);
        }
    }
}
