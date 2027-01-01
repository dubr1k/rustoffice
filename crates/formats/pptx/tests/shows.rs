//! Произвольные показы и настройка показа: чтение, запись и отмена.

mod desk;

use desk::{Desk, check_links, parts, with_part};
use ro_slides::{EffectClass, Media, Playback, Recording, ShowOptions, SlideId, Start, Timing};

const MAIN: &str = "ppt/presentation.xml";

#[test]
fn custom_show_is_added_and_leaves_no_trace() {
    let source = Desk::blank().save();
    let mut desk = Desk::new(&source);
    let ids: Vec<SlideId> = desk.deck().slides.iter().map(|slide| slide.id).collect();
    let order = [ids[1], ids[0], ids[1]];
    let (id, edit) = desk
        .deck()
        .add_custom_show("Для \"совета\" & гостей", &order)
        .unwrap();
    desk.session.commit(edit).unwrap();
    let saved = desk.save();
    check_links(&saved);
    let again = Desk::new(&saved);
    let show = again.deck().custom_show(id).unwrap();
    assert_eq!(show.name, "Для \"совета\" & гостей");
    assert_eq!(show.slides, order);
    assert_eq!(again.save(), saved);
    let mut again = again;
    again.run(|deck| deck.remove_custom_show(id));
    assert_eq!(parts(&again.save())[MAIN], parts(&source)[MAIN]);
    while desk.session.undo() {}
    assert_eq!(desk.save(), source);
}

#[test]
fn deleted_slide_leaves_the_show_and_returns_with_undo() {
    let mut desk = Desk::blank();
    let ids: Vec<SlideId> = desk.deck().slides.iter().map(|slide| slide.id).collect();
    let (both, edit) = desk.deck().add_custom_show("Оба", &ids).unwrap();
    desk.session.commit(edit).unwrap();
    let (one, edit) = desk.deck().add_custom_show("Один", &ids[1..2]).unwrap();
    desk.session.commit(edit).unwrap();
    let options = ShowOptions {
        loops: true,
        uses_timings: false,
        plays_voice: false,
        custom: Some(one),
    };
    desk.run(|deck| deck.set_show_options(options));
    let saved = desk.save();
    assert_eq!(Desk::new(&saved).deck().show_options, options);
    desk.run(|deck| deck.remove_slide(ids[1]));
    assert_eq!(desk.deck().custom_show(both).unwrap().slides, ids[..1]);
    assert!(desk.deck().custom_show(one).is_none());
    let again = Desk::new(&desk.save());
    assert_eq!(again.deck().show_options.custom, None);
    desk.session.undo();
    assert_eq!(desk.deck().custom_show(one).unwrap().slides, ids[1..2]);
    assert_eq!(desk.save(), saved);
}

#[test]
fn slide_timings_are_kept_with_the_steps_of_the_animation() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let timing = |time, steps: &[u32]| Timing {
        slide,
        time,
        steps: steps.to_vec(),
    };
    let timings = [timing(4000, &[1200, 2500])];
    desk.run(|deck| deck.record_show(&timings, &[], ""));
    let own = |desk: &Desk| {
        let again = Desk::new(&desk.save());
        let own = again.deck().slides[0].transition.clone();
        own.map(|own| (own.after, own.steps))
    };
    assert_eq!(own(&desk), Some((Some(4000), vec![1200, 2500])));
    // Новая запись заменяет прежнюю, а не добавляется к ней.
    let timings = [timing(3000, &[800])];
    desk.run(|deck| deck.record_show(&timings, &[], ""));
    assert_eq!(own(&desk), Some((Some(3000), vec![800])));
    desk.run(|deck| Ok::<_, ()>(deck.clear_timings()));
    assert_eq!(own(&desk), Some((None, vec![])));
}

#[test]
fn voice_starts_with_the_slide_and_replaces_the_old_one() {
    let source = Desk::blank().save();
    let mut desk = Desk::new(&source);
    let slide = desk.deck().slides[0].id;
    let timings = [Timing {
        slide,
        time: 2000,
        steps: Vec::new(),
    }];
    let voice = |sound: &str| Recording {
        media: Media {
            extension: "wav",
            bytes: sound.as_bytes().into(),
        },
        is_video: false,
        size: None,
        duration: Some(2000),
    };
    let count = desk.deck().slides[0].shapes.len();
    let mut saved = Vec::new();
    for sound in ["RIFF1", "RIFF2"] {
        let voices = [(slide, voice(sound))];
        desk.run(|deck| deck.record_show(&timings, &voices, "Голос"));
        saved = desk.save();
        check_links(&saved);
        let again = Desk::new(&saved);
        let own = &again.deck().slides[0];
        assert_eq!(own.shapes.len(), count + 1);
        assert!(own.has_voice() && again.deck().show_options.plays_voice);
        let effect = &own.effects[0];
        assert_eq!(
            (effect.class, effect.start),
            (EffectClass::Media, Start::With)
        );
        let track = own.shapes[count].track.as_ref().unwrap();
        assert_eq!(parts(&saved)[track.resource.trim_start_matches('/')], sound);
        assert_eq!(again.save(), saved);
    }
    let mut again = Desk::new(&saved);
    again.run(|deck| Ok::<_, ()>(deck.clear_voices()));
    let again = Desk::new(&again.save());
    assert!(!again.deck().slides[0].has_voice());
    assert_eq!(again.deck().slides[0].shapes.len(), count);
    while desk.session.undo() {}
    assert_eq!(desk.save(), source);
}

#[test]
fn playback_of_a_recording_survives_the_file() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let recording = Recording {
        media: Media {
            extension: "wav",
            bytes: b"RIFF".as_slice().into(),
        },
        is_video: false,
        size: None,
        duration: Some(5000),
    };
    let frame = desk.deck().recording_frame(&recording);
    desk.run(|deck| deck.add_recording(slide, "Звук", frame, &recording, ""));
    let own = |saved: &[u8]| {
        let again = Desk::new(saved);
        let shape = again.deck().slides[0].shapes.last().cloned();
        shape.and_then(|shape| shape.track).unwrap().playback
    };
    let saved = desk.save();
    assert_eq!(own(&saved), Playback::default());
    let name = "ppt/slides/slide1.xml";
    let changed = with_part(&saved, name, |body| {
        body.replace("vol=\"80000\"", "vol=\"40000\" showWhenStopped=\"0\"")
            .replace("display=\"0\"", "repeatCount=\"indefinite\" display=\"0\"")
            .replace(
                "</p14:media>",
                "<p14:trim st=\"1500.5\" end=\"700\"/></p14:media>",
            )
    });
    let wanted = Playback {
        volume: 40_000,
        loops: true,
        hides: true,
        trim: (1500, 700),
    };
    assert_eq!(own(&changed), wanted);
    // Перенос в другое место файла не теряет настроек.
    let mut desk = Desk::new(&changed);
    desk.run(|deck| deck.duplicate_slide(slide));
    let again = Desk::new(&desk.save());
    let copy = again.deck().slides[1].shapes.last().cloned().unwrap();
    assert_eq!(copy.track.unwrap().playback, wanted);
}

fn recording_slide(video: bool) -> Vec<u8> {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let recording = Recording {
        media: Media {
            extension: if video { "mp4" } else { "wav" },
            bytes: b"recording".as_slice().into(),
        },
        is_video: video,
        size: None,
        duration: Some(3210),
    };
    let frame = desk.deck().recording_frame(&recording);
    desk.run(|deck| deck.add_recording(slide, "Запись", frame, &recording, ""));
    desk.save()
}

const SLIDE: &str = "ppt/slides/slide1.xml";

#[test]
fn recording_verification_distinguishes_resource_numbers_and_external_links() {
    let bytes = recording_slide(false);
    let desk = Desk::new(&bytes);
    for outside in [false, true] {
        let mut deck = desk.deck().clone();
        let player = deck.slides[0].shapes.last_mut().unwrap();
        let track = player.track.as_mut().unwrap();
        if outside {
            track.is_external = true;
        } else {
            track.resource = "ppt/media/media987.wav".to_owned();
        }
        assert!(matches!(
            desk.file.write(&deck),
            Err(ro_pptx::PptxError::Verification { slide: 1 })
        ));
    }
    assert_eq!(desk.save(), bytes);
}

#[test]
fn media_extension_does_not_need_the_legacy_link() {
    for video in [false, true] {
        let bytes = with_part(&recording_slide(video), SLIDE, |mut body| {
            let start = body
                .find(if video {
                    "<a:videoFile "
                } else {
                    "<a:audioFile "
                })
                .unwrap();
            let end = start + body[start..].find("/>").unwrap() + 2;
            body.replace_range(start..end, "");
            body.replace(
                "</p14:media>",
                "<p14:trim st=\"220\" end=\"45\"/></p14:media>",
            )
        });
        let mut desk = Desk::new(&bytes);
        let slide = &desk.deck().slides[0];
        let id = slide.id;
        let track = slide.shapes.last().unwrap().track.clone().unwrap();
        assert_eq!(track.is_video, video);
        assert!(!track.is_external);
        assert_eq!(track.playback.trim, (220, 45));
        desk.run(|deck| deck.duplicate_slide(id));
        let saved = desk.save();
        check_links(&saved);
        let copy = Desk::new(&saved);
        assert_eq!(
            copy.deck().slides[1].shapes.last().unwrap().track.as_ref(),
            Some(&track)
        );
        let (old, new) = (parts(&bytes), parts(&saved));
        assert_eq!(old[SLIDE], new[SLIDE]);
        assert_eq!(new[&track.resource], "recording");
        // Совпадение имени элемента в чужом расширении не превращает
        // картинку в проигрыватель, само расширение остаётся в файле.
        let other = with_part(&bytes, SLIDE, |body| {
            body.replace(
                "http://schemas.microsoft.com/office/powerpoint/2010/main",
                "urn:other",
            )
        });
        let unknown = Desk::new(&other);
        assert!(
            unknown.deck().slides[0]
                .shapes
                .last()
                .unwrap()
                .track
                .is_none()
        );
        assert_eq!(unknown.save(), other);
    }
}

#[test]
fn timing_percentages_and_trigger_shape_are_distinct_from_the_player() {
    let bytes = with_part(&recording_slide(false), SLIDE, |body| {
        body.replace("dur=\"3210\"", "dur=\"3210\" accel=\"12.5%\" decel=\"25%\"")
            .replace("vol=\"80000\"", "vol=\"37.5%\"")
            .replace(
                "nodeType=\"clickEffect\"><p:stCondLst><p:cond delay=\"0\"/>",
                "nodeType=\"clickEffect\"><p:stCondLst><p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"2\"/></p:tgtEl></p:cond>",
            )
            .replace(
                "display=\"0\"><p:stCondLst><p:cond delay=\"indefinite\"/>",
                "display=\"0\"><p:stCondLst><p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"2\"/></p:tgtEl></p:cond>",
            )
    });
    let mut desk = Desk::new(&bytes);
    let read = |desk: &Desk| {
        let slide = &desk.deck().slides[0];
        let action = &slide.effects[0].actions[0];
        assert_eq!(slide.effects[0].shape, slide.shapes.last().unwrap().id);
        assert_eq!((action.accelerate, action.decelerate), (12_500, 25_000));
        let track = slide.shapes.last().unwrap().track.as_ref().unwrap();
        assert_eq!(track.playback.volume, 37_500);
        slide.id
    };
    let id = read(&desk);
    desk.run(|deck| deck.change_effect(id, 0, |effect| effect.delay = 240));
    let saved = desk.save();
    check_links(&saved);
    let copy = Desk::new(&saved);
    read(&copy);
    assert_eq!(copy.deck().slides[0].effects[0].delay, 240);
    let body = &parts(&saved)[SLIDE];
    assert_eq!(body.matches("<p:audio>").count(), 1);
    assert_eq!(body.matches("evt=\"onClick\"").count(), 2);
    assert!(body.contains("accel=\"12.5%\""));
    assert!(desk.session.undo());
    assert_eq!(desk.save(), bytes);
}

#[test]
fn unknown_content_of_a_show_is_kept() {
    let source = Desk::blank().save();
    let tree = parts(&source)[MAIN].clone();
    let relation = tree.split("<p:sldId ").nth(1).unwrap();
    let relation = relation.split("r:id=\"").nth(1).unwrap();
    let relation = relation.split('"').next().unwrap().to_owned();
    let tail = "<p:extLst><p:ext uri=\"{Z}\"><z:keep xmlns:z=\"urn:z\"/></p:ext></p:extLst>";
    let source = with_part(&source, MAIN, |body| {
        let list = format!(
            "<p:custShowLst><p:custShow name=\"А\" id=\"4\"><p:sldLst><p:sld r:id=\"{relation}\"/></p:sldLst>{tail}</p:custShow></p:custShowLst>"
        );
        let at = body
            .find("<p:defaultTextStyle")
            .or(body.find("</p:presentation>"));
        let at = at.unwrap();
        format!("{}{list}{}", &body[..at], &body[at..])
    });
    let mut desk = Desk::new(&source);
    assert_eq!(desk.save(), source);
    desk.run(|deck| deck.change_custom_show(4, Some("Б"), None));
    let body = parts(&desk.save())[MAIN].clone();
    assert!(body.contains("name=\"Б\"") && body.contains(tail), "{body}");
}

/// Обычная надпись берёт общие стили презентации, прочий стиль образца лишь
/// дополняет их: так показывают PowerPoint и LibreOffice.
#[test]
fn text_boxes_follow_the_common_styles_of_the_presentation() {
    let source = with_part(&Desk::blank().save(), MAIN, |body| {
        let style = "<p:defaultTextStyle><a:lvl1pPr xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" algn=\"ctr\"><a:defRPr sz=\"2400\"/></a:lvl1pPr></p:defaultTextStyle>";
        assert!(!body.contains("<p:defaultTextStyle"));
        body.replace("</p:presentation>", &format!("{style}</p:presentation>"))
    });
    let desk = Desk::new(&source);
    let level = &desk.deck().masters[0].other[0];
    assert_eq!(level.align, Some(ro_slides::Align::Center));
    assert_eq!(level.style.centipoints, Some(2400));
}

#[test]
fn compose_keeps_custom_shows_and_rebinds_stops_to_new_slides() {
    use ro_codecs::Limits;
    use ro_i18n::Language;
    use ro_pptx::PptxFile;
    use ro_slides::{CustomShow, Presentation, Slide};

    let mut deck = Presentation {
        slides: [410, 280]
            .map(|id| Slide {
                id: SlideId(id),
                ..Slide::default()
            })
            .to_vec(),
        custom_shows: [CustomShow {
            id: 8,
            name: "Подробно".into(),
            slides: vec![SlideId(280), SlideId(410), SlideId(280)],
        }]
        .into(),
        show_options: ShowOptions {
            custom: Some(8),
            loops: true,
            uses_timings: false,
            plays_voice: false,
        },
        ..Presentation::default()
    };
    let compose = |deck| PptxFile::compose(deck, Language::Russian, Limits::default());
    let (_, again) = compose(deck.clone()).unwrap();
    assert_eq!(again.show_options, deck.show_options);
    assert_eq!(
        again.custom_show(8).unwrap().slides,
        [SlideId(257), SlideId(256), SlideId(257)]
    );
    deck.slides.pop();
    assert!(matches!(compose(deck), Err(ro_pptx::PptxError::Shows)));
}

#[test]
fn nested_interactive_sequence_does_not_repeat_the_action_in_the_main_sequence() {
    // Щелчок по заголовку запускает запись внутри вложенной последовательности.
    let bytes = with_part(&recording_slide(false), SLIDE, |body| {
        body.replace(r#"nodeType="mainSeq"><p:childTnLst>"#,r#"nodeType="mainSeq"><p:childTnLst><p:seq><p:cTn id="91" nodeType="interactiveSeq"><p:stCondLst><p:cond evt="onClick" delay="0"><p:tgtEl><p:spTgt spid="2"/></p:tgtEl></p:cond></p:stCondLst><p:childTnLst>"#)
            .replace("<p:prevCondLst>","</p:seq></p:childTnLst></p:cTn><p:prevCondLst>")
    });
    let mut desk = Desk::new(&bytes);
    let read = |desk: &Desk| {
        let slide = &desk.deck().slides[0];
        assert_eq!(slide.effects.len(), 1);
        assert_eq!(slide.effects[0].trigger, Some(ro_slides::ShapeId(2)));
        assert_eq!(slide.effects[0].shape, slide.shapes.last().unwrap().id);
        slide.id
    };
    let id = read(&desk);
    desk.run(|deck| deck.change_effect(id, 0, |effect| effect.delay = 360));
    let saved = desk.save();
    check_links(&saved);
    let copy = Desk::new(&saved);
    read(&copy);
    assert_eq!(copy.deck().slides[0].effects[0].delay, 360);
    assert_eq!(parts(&saved)[SLIDE].matches("playFrom(").count(), 1);
    assert!(desk.session.undo());
    assert_eq!(desk.save(), bytes);
}
