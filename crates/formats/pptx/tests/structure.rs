//! Состав презентации: слайды и фигуры добавляются, удаляются и меняют место.
//! Записанный файл читается так же, а лишнего в нём не остаётся.

mod desk;

use desk::{Desk, check_links, open, parts, png, sample};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::Package;
use ro_pptx::PptxFile;
use ro_slides::shapes::{
    Backdrop, Color, Dash, Fill, Geometry, Gradient, GradientKind, Line, Shadow, Slot, Stop, Theme,
};
use ro_slides::{
    Align, Direction, EMU_PER_POINT, EffectClass, Frame, Gap, LayoutId, Lettering, Media, Order,
    Presentation, Preset, Recording, Route, Selection, Shape, ShapeId, ShapeKind, SlideId, Start,
    TextPlace, TextSpan, TextUnit, Transition, TransitionKind, presets,
};

const POINT: i64 = EMU_PER_POINT;

#[test]
fn slides_are_added_copied_moved_and_removed() {
    let mut desk = Desk::blank();
    let first = desk.deck().slides[0].id;
    let layout = desk.deck().next_layout(Some(first));
    assert_eq!(desk.deck().layouts[layout.0 as usize].kind, "obj");
    let added = desk.run(|deck| deck.add_slide(Some(first), layout)).slide;
    assert_eq!(desk.deck().index_of(added).unwrap(), 1);
    desk.run(|deck| deck.set_title(added, "Новый"));
    let copy = desk.run(|deck| deck.duplicate_slide(added)).slide;
    desk.run(|deck| deck.set_title(copy, "Копия"));
    desk.run(|deck| deck.move_slide(copy, 0));
    let titles = |deck: &Presentation| -> Vec<String> {
        deck.slides.iter().map(ro_slides::Slide::title).collect()
    };
    assert_eq!(
        titles(desk.deck()),
        ["Копия", "Название", "Новый", "Заголовок"]
    );
    let bytes = desk.save();
    check_links(&bytes);
    let (_, reopened) = open(&bytes);
    assert_eq!(titles(&reopened), titles(desk.deck()));

    let near = desk.run(|deck| deck.remove_slide(copy)).slide;
    assert_eq!(near, first);
    desk.run(|deck| deck.remove_slide(added));
    let saved = parts(&desk.save());
    let slides = saved
        .keys()
        .filter(|name| name.starts_with("ppt/slides/slide"));
    assert_eq!(slides.count(), 2);
    assert!(saved.values().all(|body| !body.contains("Копия")));
    while desk.session.undo() {}
    assert_eq!(
        desk.save(),
        desk.file
            .write(&PptxFile::blank(Language::Russian).unwrap().1)
            .unwrap()
    );
}

#[test]
fn removed_slide_leaves_nothing_behind() {
    let source = sample("P01.pptx");
    let mut desk = Desk::new(&source);
    let second = desk.deck().slides[1].id;
    let notes = desk.deck().slides[1].notes.clone();
    assert!(!notes.is_empty());
    desk.run(|deck| deck.remove_slide(second));
    let bytes = desk.save();
    check_links(&bytes);
    let saved = parts(&bytes);
    assert!(
        saved.keys().all(|name| !name.contains("charts/")),
        "{:?}",
        saved.keys()
    );
    assert!(saved.values().all(|body| !body.contains(&notes)));
    // Соседние слайды не тронуты.
    let before = parts(&source);
    let kept: Vec<_> = saved
        .iter()
        .filter(|(name, _)| name.starts_with("ppt/slides/slide"))
        .collect();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|(name, body)| before[*name] == **body));
}

#[test]
fn copied_slide_owns_its_chart_and_notes() {
    let mut desk = Desk::new(&sample("P01.pptx"));
    let second = desk.deck().slides[1].id;
    let copy = desk.run(|deck| deck.duplicate_slide(second)).slide;
    desk.run(|deck| deck.set_notes(copy, "Другая заметка"));
    let bytes = desk.save();
    check_links(&bytes);
    let saved = parts(&bytes);
    let charts = saved
        .keys()
        .filter(|name| name.starts_with("ppt/charts/chart") && !name.contains("_rels"));
    assert_eq!(charts.count(), 2);
    let (_, reopened) = open(&bytes);
    assert_eq!(reopened.slide(copy).unwrap().notes, "Другая заметка");
    assert_eq!(
        reopened.slide(second).unwrap().notes,
        desk.deck().slides[1].notes
    );
    let chart = |id: SlideId| {
        let shapes = &reopened.slide(id).unwrap().shapes;
        let shape = shapes.iter().find(|shape| shape.kind == ShapeKind::Chart);
        shape.unwrap().resource.clone().unwrap()
    };
    assert_ne!(chart(copy), chart(second));
}

#[test]
fn shapes_are_added_with_their_look() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let star = Geometry::Preset {
        name: "star5".into(),
        adjust: vec![("adj".into(), 25_000)],
    };
    let frame = Frame::new(100 * POINT, 80 * POINT, 200 * POINT, 160 * POINT);
    let id = desk
        .run(|deck| deck.add_shape(slide, Shape::figure(star, "Звезда 1", frame)))
        .shape
        .unwrap();
    desk.run(|deck| deck.set_text((slide, id), "Пять\nконцов"));
    desk.run(|deck| {
        let span = deck.whole((slide, id)).unwrap();
        deck.reshape((slide, id), &span, |line| line.align = Some(Align::End))
    });
    desk.run(|deck| {
        deck.set_look(slide, id, |look| {
            look.fill = Fill::Gradient(Gradient {
                kind: GradientKind::Linear {
                    angle: 5_400_000,
                    scaled: false,
                },
                stops: vec![
                    Stop {
                        at: 0,
                        color: Color::theme(Slot::Accent2),
                    },
                    Stop {
                        at: 100_000,
                        color: Color::rgb([255, 255, 255]),
                    },
                ],
                turns: true,
            });
            look.line = Line {
                dash: Dash::Dash,
                ..Line::solid([10, 20, 30], 3 * POINT)
            };
            look.effects.shadow = Some(Shadow {
                color: Color::rgb([0, 0, 0]),
                blur: 4 * POINT,
                distance: 3 * POINT,
                angle: 2_700_000,
                scale: (100_000, 100_000),
            });
        })
    });
    let text = Shape::text_box("Надпись 2", frame.offset(0, 200 * POINT), "Сноска");
    desk.run(|deck| deck.add_shape(slide, text));
    let line = Shape::arrow(
        "Стрелка 3",
        Frame {
            flips: (false, true),
            ..frame
        },
    );
    desk.run(|deck| deck.add_shape(slide, line));
    let bytes = desk.save();
    check_links(&bytes);
    let (_, reopened) = open(&bytes);
    let shapes = &reopened.slide(slide).unwrap().shapes;
    assert_eq!(shapes.len(), 5);
    let star = &shapes[2];
    let white = star.levels[0].style.color.as_ref().unwrap();
    let theme = &*reopened.theme(&reopened.slides[1]);
    assert_eq!(white.opaque(theme), [255, 255, 255]);
    assert!(shapes[3].is_text_box && shapes[3].body.grows);
    assert_eq!(
        (shapes[4].kind, shapes[4].frame.flips),
        (ShapeKind::Line, (false, true))
    );
    assert!(shapes[4].look.line.tail.is_some());

    // Повторная правка файла меняет только нужное.
    let mut desk = Desk::new(&bytes);
    desk.run(|deck| deck.set_look(slide, id, |look| look.line.width = POINT));
    let (before, after) = (parts(&bytes), parts(&desk.save()));
    let changed: Vec<_> = after
        .keys()
        .filter(|name| before.get(*name) != after.get(*name))
        .collect();
    assert_eq!(changed, ["ppt/slides/slide2.xml"]);
    let old = &before["ppt/slides/slide2.xml"];
    assert_eq!(
        after["ppt/slides/slide2.xml"],
        old.replace("w=\"38100\"", "w=\"12700\"")
    );
}

#[test]
fn picture_is_stored_once_and_goes_with_the_last_copy() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let frame = desk.deck().middle(300 * POINT, 200 * POINT);
    let add = |deck: &Presentation| deck.add_picture(slide, "Рисунок 1", frame, png(), "Точка");
    let first = desk.run(add).shape.unwrap();
    let second = desk
        .run(|deck| deck.duplicate_shape(slide, first))
        .shape
        .unwrap();
    desk.run(add);
    let media = |bytes: &[u8]| -> usize {
        let saved = parts(bytes);
        saved
            .keys()
            .filter(|name| name.starts_with("ppt/media/"))
            .count()
    };
    let bytes = desk.save();
    check_links(&bytes);
    assert_eq!(media(&bytes), 1);
    let (_, reopened) = open(&bytes);
    let shape = reopened.shape(slide, second).unwrap();
    assert_eq!(shape.description, "Точка");
    assert_eq!(shape.resource.as_deref(), Some("ppt/media/image1.png"));

    // После открытия заново удаляются все копии: файла изображения не остаётся.
    let mut desk = Desk::new(&bytes);
    let pictures: Vec<ShapeId> = desk.deck().slides[0]
        .shapes
        .iter()
        .filter(|shape| shape.kind == ShapeKind::Picture)
        .map(|shape| shape.id)
        .collect();
    assert_eq!(pictures.len(), 3);
    for (index, shape) in pictures.into_iter().enumerate() {
        desk.run(|deck| deck.remove_shape(slide, shape));
        assert_eq!(media(&desk.save()), usize::from(index < 2));
    }
    check_links(&desk.save());
}

#[test]
fn layers_and_groups_keep_their_content() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let mut ids = Vec::new();
    for index in 0..3 {
        let frame = Frame {
            rotation: index * 1_200_000,
            ..Frame::new(index * 150 * POINT, 300 * POINT, 100 * POINT, 50 * POINT)
        };
        let shape = Shape::figure(Geometry::default(), &format!("Блок {index}"), frame);
        ids.push(desk.run(|deck| deck.add_shape(slide, shape)).shape.unwrap());
    }
    desk.run(|deck| deck.reorder_shape(slide, ids[2], Order::Back));
    let bytes = desk.save();
    let mut desk = Desk::new(&bytes);
    let before = desk.deck().shape(slide, ids[1]).unwrap().frame;
    let group = desk
        .run(|deck| deck.group_shapes(slide, &[ids[0], ids[1]], "Группа 1"))
        .shape
        .unwrap();
    assert_eq!(desk.deck().slides[1].shapes.len(), 4);
    let frame = desk.deck().shape(slide, group).unwrap().frame;
    desk.run(|deck| deck.set_frame(slide, group, frame.offset(10 * POINT, 0)));
    let copy = desk
        .run(|deck| deck.duplicate_shape(slide, group))
        .shape
        .unwrap();
    let bytes = desk.save();
    check_links(&bytes);
    let mut desk = Desk::new(&bytes);
    let inner = &desk
        .deck()
        .shape(slide, copy)
        .unwrap()
        .group
        .as_ref()
        .unwrap()
        .shapes;
    assert_eq!(inner.len(), 2);
    desk.run(|deck| deck.ungroup_shape(slide, group));
    let after = desk.deck().shape(slide, ids[1]).unwrap().frame;
    assert_eq!(after, before.offset(10 * POINT, 0));
    check_links(&desk.save());
}

#[test]
fn layout_background_and_theme_change() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    desk.run(|deck| deck.set_title(slide, "Итог"));
    desk.run(|deck| deck.set_layout(slide, LayoutId(0)));
    let shape = &desk.deck().slides[1].shapes[0];
    assert_eq!(shape.plain_text(), "Итог");
    // Титульный макет ставит заголовок по центру кеглем 60.
    assert_eq!(shape.levels[0].style.centipoints, Some(6000));
    desk.run(|deck| deck.set_background(slide, Some(Backdrop::solid(Color::theme(Slot::Accent1)))));
    let theme = Theme {
        name: "Другая".into(),
        major: "Georgia".into(),
        colors: {
            let mut colors = desk.deck().masters[0].theme.colors;
            colors[4] = [1, 2, 3];
            colors
        },
        ..desk.deck().masters[0].theme.clone()
    };
    desk.run(|deck| deck.set_theme(0, &theme));
    let (_, reopened) = open(&desk.save());
    let known = &reopened.slides[1];
    let theme = &*reopened.theme(known);
    assert_eq!(reopened.background(known).unwrap().tone(theme), [1, 2, 3]);
    assert_eq!(theme.font("+mj-lt"), Some("Georgia"));
    desk.run(|deck| deck.set_background(slide, None));
    let (_, reopened) = open(&desk.save());
    assert!(reopened.slides[1].background.is_none());
}

#[test]
fn notes_are_written_to_a_deck_without_them() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    desk.run(|deck| deck.set_notes(slide, "Начать с итогов\nи закончить планом"));
    let bytes = desk.save();
    check_links(&bytes);
    let saved = parts(&bytes);
    assert!(saved.contains_key("ppt/notesMasters/notesMaster1.xml"));
    let mut desk = Desk::new(&bytes);
    assert_eq!(
        desk.deck().slides[0].notes,
        "Начать с итогов\nи закончить планом"
    );
    desk.run(|deck| deck.set_notes(slide, "Коротко"));
    let (_, reopened) = open(&desk.save());
    assert_eq!(reopened.slides[0].notes, "Коротко");
}

#[test]
fn table_is_created_filled_and_reshaped() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let frame = desk.deck().middle(500 * POINT, 0);
    let style = desk.deck().table_style.clone();
    let table = Shape::new_table("Таблица 1", 3, 3, frame, &style);
    let id = desk.run(|deck| deck.add_shape(slide, table)).shape.unwrap();
    let cell = |at| ro_slides::TextPlace {
        cell: Some(at),
        ..(slide, id).into()
    };
    for (at, text) in [((0, 0), "Товар"), ((0, 1), "Цена"), ((2, 2), "Конец")] {
        desk.run(|deck| deck.set_text(cell(at), text));
    }
    let bytes = desk.save();
    check_links(&bytes);
    assert!(parts(&bytes)["ppt/tableStyles.xml"].contains(&style));
    let mut desk = Desk::new(&bytes);
    desk.run(|deck| deck.insert_row(slide, id, 1));
    desk.run(|deck| deck.remove_column(slide, id, 1));
    desk.run(|deck| {
        deck.change_cell(slide, id, (3, 1), |cell| {
            cell.fill = Some(Fill::Solid(Color::rgb([255, 200, 0])));
            cell.borders[3] = Some(Line::solid([1, 1, 1], POINT));
        })
    });
    desk.run(|deck| {
        let place = cell((3, 1));
        deck.restyle(place, &TextSpan::within(0, 0.."Конец".len()), |style| {
            style.bold = Some(true);
        })
    });
    let (_, reopened) = open(&desk.save());
    let shape = reopened.shape(slide, id).unwrap();
    let table = shape.table.as_ref().unwrap();
    assert_eq!(
        table.plain(),
        [["Товар", ""], ["", ""], ["", ""], ["", "Конец"]]
    );
    let looks = &reopened.table_styles;
    let style = looks.iter().find(|known| known.id == table.style);
    let theme = &*reopened.theme(&reopened.slides[1]);
    let head = table.look(style, 0, 0);
    assert_eq!(head.style.bold, Some(true));
    assert_eq!(head.fill.color().unwrap().opaque(theme), theme.colors[4]);
}

#[test]
fn shapes_and_slides_move_between_presentations() {
    let sheet = sample("P01.pptx");
    let source = Desk::new(&sheet);
    let read = |name: &str| source.file.resource(name).map(<[u8]>::to_vec);
    let mut target = Desk::blank();
    let place = target.deck().slides[0].id;
    let mut pasted = 0;
    for slide in &source.deck().slides {
        for shape in &slide.shapes {
            let chosen = Selection::shape(slide.id, shape.id);
            let clip = source.deck().clip(&chosen, &read).unwrap();
            let edit = target.deck().paste_clip(Some(place), &clip, false);
            target.run(|_| edit);
            let copy = target.deck().slides[0].shapes.last().unwrap();
            assert_eq!(copy.plain_text(), shape.plain_text());
            assert_eq!(copy.geometry, shape.geometry);
            assert_eq!(copy.look.line, shape.look.line);
            pasted += 1;
        }
    }
    assert!(pasted > 3, "{pasted}");
    // Слайд целиком переходит на макет с тем же именем.
    let first = &source.deck().slides[0];
    let clip = source.deck().clip(&Selection::slide(first.id), &read);
    target.run(|deck| deck.paste_clip(Some(place), &clip.unwrap(), false));
    assert_eq!(target.deck().slides[1].title(), first.title());
    assert_eq!(target.deck().slides[1].shapes.len(), first.shapes.len());
    check_links(&target.save());
}

#[test]
fn picture_copied_and_undone_can_still_be_pasted() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let frame = Frame::new(0, 0, 100 * POINT, 100 * POINT);
    let selection = desk.run(|deck| deck.add_picture(slide, "Рисунок", frame, png(), ""));
    let clip = desk.deck().clip(&selection, &|_| None).unwrap();
    assert!(desk.session.undo());
    assert!(desk.deck().media.is_empty());
    desk.run(|deck| deck.paste_clip(Some(slide), &clip, true));
    desk.run(|deck| deck.paste_clip(Some(slide), &clip, true));
    assert_eq!(desk.deck().media.len(), 1);
    let names = parts(&desk.save()).into_keys();
    assert_eq!(names.filter(|name| name.contains("media/")).count(), 1);
}

#[test]
fn slide_number_follows_the_order() {
    let mut desk = Desk::new(&numbered());
    let ids: Vec<SlideId> = desk.deck().slides.iter().map(|slide| slide.id).collect();
    let numbers = |desk: &Desk| -> Vec<String> {
        let slides = desk.deck().slides.iter();
        slides.map(|slide| slide.shapes[0].plain_text()).collect()
    };
    assert_eq!(numbers(&desk), ["Слайд 1", "Слайд 2"]);
    desk.run(|deck| deck.move_slide(ids[0], 1));
    assert_eq!(numbers(&desk), ["Слайд 1", "Слайд 2"]);
    assert_eq!(desk.deck().slides[0].id, ids[1]);
    desk.run(|deck| deck.duplicate_slide(ids[1]));
    assert_eq!(numbers(&desk), ["Слайд 1", "Слайд 2", "Слайд 3"]);
    assert_eq!(
        open(&desk.save()).1.slides[2].shapes[0].plain_text(),
        "Слайд 3"
    );
}

#[test]
fn animation_is_created_changed_and_kept() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let own = desk.deck().slides[1].shapes.iter();
    let shapes: Vec<ShapeId> = own.map(|own| own.id).collect();
    // Каждый эффект галереи записывается и читается таким же.
    for preset in presets() {
        for (variant, _) in preset.variants.iter().chain(&[(0, preset.name)]) {
            desk.run(|deck| deck.add_effect(slide, &shapes, preset, Some(*variant), false));
        }
    }
    let count = desk.deck().slides[1].effects.len();
    assert!(count > 100, "{count}");
    desk.run(|deck| {
        let preset = Preset::by_code("fade").unwrap();
        deck.add_effect(slide, &shapes[1..], preset, None, true)
    });
    desk.run(|deck| {
        deck.change_effect(slide, 3, |effect| {
            effect.set_duration(1500);
            effect.start = Start::After;
            effect.delay = 300;
            effect.trigger = Some(shapes[1]);
        })
    });
    // Записанный файл открывается, эффекты в нём правятся и остаются.
    let mut desk = Desk::new(&desk.save());
    let slide = desk.deck().slides[1].id;
    let before = desk.deck().slides[1].effects.len();
    let untouched = parts(&desk.save());
    desk.run(|deck| deck.move_effect(slide, 0, 5));
    desk.run(|deck| deck.change_effect(slide, 0, |effect| effect.start = Start::After));
    desk.run(|deck| deck.remove_effect(slide, 7));
    assert_eq!(desk.deck().slides[1].effects.len(), before - 1);
    for _ in 0..3 {
        assert!(desk.session.undo());
    }
    assert_eq!(parts(&desk.save()), untouched);
    // Без фигуры её эффектов в файле нет, отмена возвращает и то и другое.
    desk.run(|deck| deck.remove_shape(slide, shapes[1]));
    let body = &parts(&desk.save())["ppt/slides/slide2.xml"];
    assert!(!body.contains(&format!("spid=\"{}\"", shapes[1].0)));
    assert!(body.contains("<p:timing>"));
    assert!(desk.session.undo());
    assert_eq!(parts(&desk.save()), untouched);
    check_links(&desk.save());
}

#[test]
fn routes_letters_and_triggers_are_written() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let own = desk.deck().slides[1].shapes.iter();
    let shapes: Vec<ShapeId> = own.map(|own| own.id).collect();
    let route = Route::through(&[(0.1, 0.0), (0.1, 0.2)], true).unwrap();
    // Эффекты двух фигур-кнопок идут вперемешку, в файле они собраны вместе.
    for _ in 0..2 {
        for button in &shapes[..2] {
            desk.run(|deck| deck.add_route(slide, &shapes[..1], &route));
            let at = desk.deck().slides[1].effects.len() - 1;
            desk.run(|deck| deck.set_trigger(slide, at, Some(*button)));
        }
    }
    let letters = Lettering {
        gap: Gap::Time(70),
        is_backward: true,
        ..Lettering::new(TextUnit::Letter)
    };
    desk.run(|deck| deck.change_effect(slide, 0, |effect| effect.letters = Some(letters)));
    let desk = Desk::new(&desk.save());
    let effects = &desk.deck().slides[1].effects;
    let triggers: Vec<_> = effects.iter().filter_map(|own| own.trigger).collect();
    assert_eq!(triggers, [shapes[0], shapes[0], shapes[1], shapes[1]]);
    assert_eq!(effects[0].letters, Some(letters));
    assert_eq!(effects[0].route(), Some(Route::parse(&route.text())));
}

#[test]
fn cells_are_merged_split_and_resized() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let frame = Frame::new(0, 0, 300 * POINT, 100 * POINT);
    let shape = Shape::new_table("Т", 3, 3, frame, "");
    let table = desk.run(|deck| deck.add_shape(slide, shape)).shape.unwrap();
    for (row, column, text) in [(0, 0, "а"), (0, 1, "б"), (1, 0, "в"), (2, 0, "г")] {
        let place = TextPlace {
            slide,
            shape: table,
            cell: Some((row, column)),
        };
        desk.run(|deck| deck.set_text(place, text));
    }
    let untouched = parts(&desk.save());
    desk.run(|deck| deck.merge_cells(slide, table, (0, 0), (0, 1)));
    // Уже объединённая ячейка растёт дальше.
    desk.run(|deck| deck.merge_cells(slide, table, (0, 0), (0, 2)));
    desk.run(|deck| deck.merge_cells(slide, table, (1, 0), (2, 0)));
    let known = |desk: &Desk| {
        desk.deck()
            .shape(slide, table)
            .unwrap()
            .table
            .clone()
            .unwrap()
    };
    let own = known(&desk);
    assert_eq!(
        (own.rows[0].cells[0].span, own.rows[1].cells[0].span),
        ((3, 1), (1, 2))
    );
    assert_eq!(own.plain()[0], ["а\nб", "", ""]);
    // Одну ячейку объединять не с чем, а чужое объединение не режется.
    for (from, to) in [((1, 1), (1, 1)), ((0, 0), (0, 2)), ((0, 1), (1, 1))] {
        assert!(
            desk.deck().merge_cells(slide, table, from, to).is_err(),
            "{from:?} {to:?}"
        );
    }
    desk.run(|deck| deck.split_cell(slide, table, (0, 0)));
    let own = known(&desk);
    assert!(
        own.rows[0]
            .cells
            .iter()
            .all(|cell| cell.span == (1, 1) && !cell.is_covered)
    );
    let mut wide = own.clone();
    wide.widths = vec![50 * POINT, 150 * POINT, 100 * POINT];
    desk.run(|deck| deck.resize_table(slide, table, frame, &wide));
    // Ссылки на исходный XML у записанной таблицы свои, содержимое то же.
    let content = |table: &ro_slides::Table| {
        let cells = table.rows.iter().flat_map(|row| &row.cells);
        let shape: Vec<_> = cells.map(|cell| (cell.span, cell.is_covered)).collect();
        let heights: Vec<_> = table.rows.iter().map(|row| row.height).collect();
        (table.widths.clone(), heights, shape, table.plain())
    };
    let written = open(&desk.save()).1;
    let written = written.shape(slide, table).unwrap().table.clone();
    assert_eq!(content(&written.unwrap()), content(&known(&desk)));

    for _ in 0..5 {
        assert!(desk.session.undo());
    }
    assert_eq!(parts(&desk.save()), untouched);
}

#[test]
fn recording_is_written_and_moves_between_files() {
    let recording = |extension: &'static str, is_video: bool| Recording {
        media: Media {
            extension,
            bytes: extension.as_bytes().into(),
        },
        is_video,
        size: is_video.then_some((640, 360)),
        duration: Some(2500),
    };
    let (video, sound) = (recording("mp4", true), recording("mp3", false));
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let mut shapes = Vec::new();
    for own in [&video, &sound, &video] {
        let frame = desk.deck().recording_frame(own);
        let edit = |deck: &Presentation| deck.add_recording(slide, "Запись", frame, own, "Опыт");
        shapes.push(desk.run(edit).shape.unwrap());
    }
    // Одинаковые записи и заставки лежат в файле один раз.
    let names = |bytes: &[u8]| -> Vec<String> {
        let all = parts(bytes).into_keys();
        all.filter(|name| name.contains("media/")).collect()
    };
    let bytes = desk.save();
    assert_eq!(names(&bytes).len(), 4);
    check_links(&bytes);
    let desk = Desk::new(&bytes);
    let known = &desk.deck().slides[1];
    let track = known.shape(shapes[0]).unwrap().track.clone().unwrap();
    assert!(track.is_video && !track.is_external);
    assert_eq!(desk.file.resource(&track.resource), Some(&b"mp4"[..]));
    assert_eq!(known.effects.len(), 3);
    assert_eq!(known.effects[0].class, EffectClass::Media);
    let body = &parts(&bytes)["ppt/slides/slide2.xml"];
    assert_eq!(body.matches("<p:cMediaNode").count(), 3);
    // Копия в другой презентации приносит запись с собой.
    let read = |name: &str| desk.file.resource(name).map(<[u8]>::to_vec);
    let clip = desk.deck().clip(&Selection::shape(slide, shapes[1]), &read);
    let mut other = Desk::blank();
    let place = other.deck().slides[0].id;
    let pasted = other.run(|deck| deck.paste_clip(Some(place), &clip.unwrap(), false));
    let bytes = other.save();
    let saved = open(&bytes);
    let copy = saved.1.shape(place, pasted.shape.unwrap()).unwrap();
    let track = copy.track.as_ref().unwrap();
    assert_eq!(saved.0.resource(&track.resource), Some(&b"mp3"[..]));
    // Удалённая запись не остаётся в файле.
    other.run(|deck| deck.remove_shape(place, pasted.shape.unwrap()));
    assert!(names(&other.save()).is_empty());
}

#[test]
fn transitions_of_every_kind_are_written() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let kinds = [
        TransitionKind::Cut {
            through_black: true,
        },
        TransitionKind::Fade {
            through_black: false,
        },
        TransitionKind::Push(Direction::Up),
        TransitionKind::Wipe(Direction::Right),
        TransitionKind::Cover(Direction::LeftDown),
        TransitionKind::Pull(Direction::Left),
        TransitionKind::Split {
            is_horizontal: false,
            is_out: false,
        },
        TransitionKind::Blinds { is_vertical: true },
        TransitionKind::Checker { is_vertical: false },
        TransitionKind::Comb { is_vertical: true },
        TransitionKind::RandomBar { is_vertical: false },
        TransitionKind::Strips(Direction::RightDown),
        TransitionKind::Circle,
        TransitionKind::Diamond,
        TransitionKind::Plus,
        TransitionKind::Wedge,
        TransitionKind::Wheel { spokes: 3 },
        TransitionKind::Zoom { is_out: false },
        TransitionKind::Dissolve,
        TransitionKind::Newsflash,
        TransitionKind::Random,
        TransitionKind::Morph,
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        let own = Transition {
            kind: Some(kind),
            duration: [500, 750, 1000, 2350][index % 4],
            on_click: index % 2 == 0,
            after: (index % 3 == 0).then_some(4000),
            steps: Vec::new(),
        };
        desk.run(|deck| deck.set_transition(slide, Some(own.clone()), index % 5 == 0));
        let saved = open(&desk.save()).1;
        assert_eq!(saved.slides[0].transition, Some(own));
    }
    // Без эффекта длительность не записывается.
    let only_time = Transition {
        duration: 500,
        after: Some(1000),
        ..Transition::default()
    };
    desk.run(|deck| deck.set_transition(slide, Some(only_time), true));
    desk.run(|deck| deck.set_transition(slide, None, true));
    assert_eq!(open(&desk.save()).1.slides[1].transition, None);
    // Новый слайд получает переход и анимацию сразу.
    let added = desk
        .run(|deck| deck.add_slide(Some(slide), LayoutId(1)))
        .slide;
    let own = Transition {
        kind: Some(TransitionKind::Circle),
        ..Transition::default()
    };
    desk.run(|deck| deck.set_transition(added, Some(own), false));
    let title = desk.deck().slide(added).unwrap().shapes[0].id;
    let preset = Preset::by_code("spin").unwrap();
    desk.run(|deck| deck.add_effect(added, &[title], preset, None, false));
    let saved = open(&desk.save()).1;
    assert_eq!(saved.slides[1].effects.len(), 1);
}

/// Две страницы с полем номера в тексте.
fn numbered() -> Vec<u8> {
    let bytes = Desk::blank().save();
    let mut package = Package::open(bytes, Limits::default()).unwrap();
    for number in 1..=2 {
        let name = format!("ppt/slides/slide{number}.xml");
        let body = String::from_utf8(package.part(&name).unwrap().to_vec()).unwrap();
        let start = body.find("<a:p>").unwrap();
        let end = body.find("</a:p>").unwrap();
        let text = format!(
            "<a:p><a:r><a:t>Слайд </a:t></a:r><a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\"><a:t>{number}</a:t></a:fld>"
        );
        let body = format!("{}{text}{}", &body[..start], &body[end..]);
        package.replace(&name, body.into_bytes()).unwrap();
    }
    package.to_bytes().unwrap()
}

#[test]
fn picture_crop_round_trip_and_reset_keep_original_media() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let frame = desk.deck().middle(300 * POINT, 200 * POINT);
    let id = desk
        .run(|deck| deck.add_picture(slide, "Рисунок", frame, png(), ""))
        .shape
        .unwrap();
    let source = desk.save();
    let mut desk = Desk::new(&source);
    for invalid in [
        [50000, 0, 50000, 0],
        [0, 90000, 0, 10000],
        [-1, 0, 0, 0],
        [i32::MAX; 4],
    ] {
        assert!(desk.deck().crop_picture(slide, id, invalid).is_err());
    }
    let sides = [12000, 5000, 3456, 20000];
    desk.run(|deck| deck.crop_picture(slide, id, sides));
    assert!(desk.session.undo());
    assert_eq!(
        desk.deck().shape(slide, id).unwrap().crop,
        Default::default()
    );
    assert!(desk.session.redo());
    let saved = desk.save();
    let media = "ppt/media/image1.png";
    assert_eq!(parts(&source)[media], parts(&saved)[media]);
    let mut desk = Desk::new(&saved);
    let crop = desk.deck().shape(slide, id).unwrap().crop;
    assert_eq!([crop.left, crop.top, crop.right, crop.bottom], sides);
    desk.run(|deck| deck.crop_picture(slide, id, [0; 4]));
    let (_, deck) = open(&desk.save());
    assert_eq!(deck.shape(slide, id).unwrap().crop, Default::default());
}

#[test]
fn replacing_a_duplicate_keeps_its_frame_and_the_shared_original() {
    use ro_slides::shapes::PictureFit;
    let new: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let mut frame = desk.deck().middle(200 * POINT, 200 * POINT);
    frame.rotation = 5400000;
    frame.flips = (true, false);
    let first = desk
        .run(|d| d.add_picture(slide, "First", frame, png(), "Alt"))
        .shape
        .unwrap();
    let second = desk.run(|d| d.duplicate_shape(slide, first)).shape.unwrap();
    let source = desk.save();
    let mut desk = Desk::new(&source);
    let before = desk.deck().shape(slide, second).unwrap().clone();
    desk.run(|d| d.replace_picture(slide, second, new.into(), (240, 120), PictureFit::Fill));
    assert!(desk.session.undo());
    assert_eq!(desk.deck().shape(slide, second).unwrap(), &before);
    assert!(desk.session.redo());
    let bytes = desk.save();
    check_links(&bytes);
    let (file, deck) = open(&bytes);
    let old = deck.shape(slide, first).unwrap();
    let changed = deck.shape(slide, second).unwrap();
    assert_eq!(
        file.resource(old.resource.as_deref().unwrap()),
        Some(png().bytes.as_ref())
    );
    assert_eq!(
        file.resource(changed.resource.as_deref().unwrap()),
        Some(new)
    );
    assert_eq!(changed.frame, before.frame);
    assert_eq!(changed.description, before.description);
    assert_eq!(changed.crop.left, 25000);
    assert_eq!(changed.crop.right, 25000);
    // После отмены в том же окне кэш не должен вернуть предыдущее изображение.
    let key = desk.deck().shape(slide, second).unwrap().resource.clone();
    assert!(desk.session.undo());
    let other: &[u8] = include_bytes!("../../../../tools/fixtures/assets/scan-en.png");
    desk.run(|d| d.replace_picture(slide, second, other.into(), (1, 1), PictureFit::Keep));
    assert_ne!(desk.deck().shape(slide, second).unwrap().resource, key);
}

#[test]
fn correction_is_per_picture_and_reset_keeps_original_media() {
    use ro_slides::shapes::Correction;
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let frame = desk.deck().middle(200 * POINT, 100 * POINT);
    let id = desk
        .run(|d| d.add_picture(slide, "Photo", frame, png(), "Alt"))
        .shape
        .unwrap();
    let other = desk.run(|d| d.duplicate_shape(slide, id)).shape.unwrap();
    let value = Correction {
        brightness: -12345,
        contrast: 30000,
    };
    assert!(
        desk.deck()
            .correct_picture(
                slide,
                id,
                Correction {
                    brightness: 100001,
                    ..value
                }
            )
            .is_err()
    );
    for expected in [
        value,
        Correction {
            brightness: 0,
            ..value
        },
        Correction::default(),
    ] {
        desk.run(|deck| deck.correct_picture(slide, id, expected));
        assert!(desk.session.undo());
        assert!(desk.session.redo());
        let bytes = desk.save();
        check_links(&bytes);
        let (file, deck) = open(&bytes);
        let image = deck.shape(slide, id).unwrap();
        assert_eq!(image.tone.correction, expected);
        assert_eq!(
            deck.shape(slide, other).unwrap().tone.correction,
            Correction::default()
        );
        assert_eq!(
            file.resource(image.resource.as_deref().unwrap()),
            Some(png().bytes.as_ref())
        );
        desk = Desk::new(&bytes);
    }
}

#[test]
fn automatic_date_roundtrips_as_a_field() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[0].id;
    let mut shape = Shape::text_box(
        "Date",
        desk.deck().middle(200 * POINT, 100 * POINT),
        "2026-12-24",
    );
    let run = &mut shape.text.as_mut().unwrap()[0].runs[0];
    run.locked = true;
    run.date_format = Some(0);
    let id = desk.run(|deck| deck.add_shape(slide, shape)).shape.unwrap();
    let bytes = desk.save();
    let (_, deck) = open(&bytes);
    let run = &deck.shape(slide, id).unwrap().text.as_ref().unwrap()[0].runs[0];
    assert!(run.locked);
    assert_eq!(run.date_format, Some(0));
    assert_eq!(run.text, "2026-12-24");
}
