//! Команды презентации и показа.

use ro_i18n::Phrase;
use ro_slides::{Edge, HolderKind, Order};

use super::{Command, Entry, Keys, entry, p};
use crate::actions::{Action, SlideAction};

const fn holder(kind: HolderKind, title: Phrase) -> Entry {
    entry(
        Command::Edit(Action::Slide(SlideAction::Holder(kind))),
        title,
        p("макет образец добавить место", "layout master add slot"),
        None,
    )
}

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Edit(Action::ToggleHidden),
        p("Скрыть или показать слайд", "Hide or show slide"),
        p("показ", "slideshow"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Add(None))),
        p("Новый слайд", "New slide"),
        p("добавить вставить", "add insert"),
        Some(Keys::primary("M")),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Duplicate)),
        p("Дублировать", "Duplicate"),
        p("копия слайд фигура", "copy slide shape"),
        Some(Keys::primary("D").shift()),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Remove)),
        p("Удалить слайд", "Delete slide"),
        p("убрать", "remove"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Shift(-1))),
        p("Слайд выше", "Move slide up"),
        p("порядок перенести раньше", "order reorder earlier"),
        Some(Keys::primary("PageUp").shift()),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Shift(1))),
        p("Слайд ниже", "Move slide down"),
        p("порядок перенести позже", "order reorder later"),
        Some(Keys::primary("PageDown").shift()),
    ),
    entry(
        Command::SortSlides,
        p("Сортировщик слайдов", "Slide sorter"),
        p(
            "сетка миниатюры порядок секции все слайды",
            "grid thumbnails order sections all slides",
        ),
        None,
    ),
    entry(
        Command::EditMaster,
        p("Образец слайдов", "Slide master"),
        p(
            "макет шаблон заполнители оформление всех слайдов",
            "layout template placeholders style all slides",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::AddLayout)),
        p("Новый макет", "New layout"),
        p("добавить образец", "add master"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::DuplicateLayout)),
        p("Дублировать макет", "Duplicate layout"),
        p("копия образец", "copy master"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::RemoveLayout)),
        p("Удалить макет", "Delete layout"),
        p("убрать образец", "remove master"),
        None,
    ),
    holder(
        HolderKind::Title,
        p("Заполнитель: заголовок", "Placeholder: title"),
    ),
    holder(
        HolderKind::Content,
        p("Заполнитель: содержимое", "Placeholder: content"),
    ),
    holder(
        HolderKind::Text,
        p("Заполнитель: текст", "Placeholder: text"),
    ),
    holder(
        HolderKind::Picture,
        p("Заполнитель: рисунок", "Placeholder: picture"),
    ),
    holder(
        HolderKind::Chart,
        p("Заполнитель: диаграмма", "Placeholder: chart"),
    ),
    holder(
        HolderKind::Table,
        p("Заполнитель: таблица", "Placeholder: table"),
    ),
    holder(
        HolderKind::Media,
        p("Заполнитель: звук или видео", "Placeholder: media"),
    ),
    holder(
        HolderKind::Date,
        p("Заполнитель: дата", "Placeholder: date"),
    ),
    holder(
        HolderKind::Footer,
        p("Заполнитель: нижний колонтитул", "Placeholder: footer"),
    ),
    holder(
        HolderKind::SlideNumber,
        p("Заполнитель: номер слайда", "Placeholder: slide number"),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::AddSection)),
        p("Новая секция", "New section"),
        p("добавить раздел группа слайдов", "add group slides"),
        None,
    ),
    entry(
        Command::RenameSection,
        p("Переименовать секцию", "Rename section"),
        p("название имя раздел", "name title"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::RemoveSection(None))),
        p(
            "Удалить секцию, оставить слайды",
            "Remove section, keep slides",
        ),
        p("убрать раздел", "delete group"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::ShiftSection(None, -1))),
        p("Секция выше", "Move section up"),
        p("порядок перенести раньше", "order reorder earlier"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::ShiftSection(None, 1))),
        p("Секция ниже", "Move section down"),
        p("порядок перенести позже", "order reorder later"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::TextBox)),
        p("Вставить надпись", "Insert text box"),
        p("текст поле добавить", "text add"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Shape("rect"))),
        p("Вставить прямоугольник", "Insert rectangle"),
        p("фигура блок добавить", "shape box add"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Shape("ellipse"))),
        p("Вставить круг", "Insert ellipse"),
        p("фигура овал эллипс", "shape oval circle"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Arrow)),
        p("Вставить стрелку", "Insert arrow"),
        p("линия фигура", "line shape"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Table(3, 3))),
        p("Вставить таблицу", "Insert table"),
        p("строки столбцы", "rows columns"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Order(Order::Front))),
        p("На передний план", "Bring to front"),
        p("порядок слой поверх", "order layer above"),
        Some(Keys::primary("]").shift()),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Order(Order::Back))),
        p("На задний план", "Send to back"),
        p("порядок слой под", "order layer below"),
        Some(Keys::primary("[").shift()),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Order(Order::Forward))),
        p("Переместить вперёд", "Bring forward"),
        p("порядок слой", "order layer"),
        Some(Keys::primary("]")),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Order(Order::Backward))),
        p("Переместить назад", "Send backward"),
        p("порядок слой", "order layer"),
        Some(Keys::primary("[")),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Group)),
        p("Сгруппировать", "Group"),
        p("группа фигуры объединить", "group shapes combine"),
        Some(Keys::primary("G")),
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Align(Edge::Left))),
        p("Выровнять фигуры по левому краю", "Align shapes left"),
        p("выравнивание объекты", "alignment objects"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Align(Edge::Center))),
        p("Выровнять фигуры по центру", "Align shapes center"),
        p("выравнивание объекты середина", "alignment objects middle"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Align(Edge::Right))),
        p("Выровнять фигуры по правому краю", "Align shapes right"),
        p("выравнивание объекты", "alignment objects"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Align(Edge::Top))),
        p("Выровнять фигуры по верхнему краю", "Align shapes top"),
        p("выравнивание объекты", "alignment objects"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Align(Edge::Middle))),
        p("Выровнять фигуры по середине", "Align shapes middle"),
        p(
            "выравнивание объекты вертикаль",
            "alignment objects vertical",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Align(Edge::Bottom))),
        p("Выровнять фигуры по нижнему краю", "Align shapes bottom"),
        p("выравнивание объекты", "alignment objects"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Distribute(true))),
        p("Распределить по горизонтали", "Distribute horizontally"),
        p("промежутки фигуры равные", "gaps shapes equal"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Distribute(false))),
        p("Распределить по вертикали", "Distribute vertically"),
        p("промежутки фигуры равные", "gaps shapes equal"),
        None,
    ),
    entry(
        Command::Edit(Action::Slide(SlideAction::Ungroup)),
        p("Разгруппировать", "Ungroup"),
        p("группа фигуры", "group shapes"),
        Some(Keys::primary("G").shift()),
    ),
    entry(
        Command::InsertRecording,
        p("Вставить звук или видео…", "Insert audio or video…"),
        p(
            "запись музыка ролик mp4 mp3",
            "recording music clip mp4 mp3",
        ),
        None,
    ),
    entry(
        Command::AddComment,
        p("Новое примечание", "New comment"),
        p(
            "комментарий обсуждение ответ рецензия",
            "note discussion reply review",
        ),
        Some(Keys::primary("M").alt()),
    ),
    entry(
        Command::StartShow,
        p("Начать показ сначала", "Start slideshow from the beginning"),
        p("презентация слайды экран", "presentation slides screen"),
        Some(Keys::plain("F5")),
    ),
    entry(
        Command::StartShowHere,
        p(
            "Начать показ с этого слайда",
            "Start slideshow from this slide",
        ),
        p("презентация текущий экран", "presentation current screen"),
        Some(Keys::plain("F5").shift()),
    ),
    entry(
        Command::StartPresenter,
        p("Показ с экраном докладчика", "Presenter view"),
        p(
            "заметки проектор второй монитор",
            "notes projector second monitor",
        ),
        Some(Keys::plain("F5").alt()),
    ),
    entry(
        Command::Rehearse,
        p("Репетиция с таймером", "Rehearse timings"),
        p(
            "замер время слайдов автоматический показ",
            "timer slide time automatic slideshow",
        ),
        None,
    ),
    entry(
        Command::RecordShow,
        p("Запись показа с голосом…", "Record slide show…"),
        p(
            "записать показ голос микрофон речь диктор",
            "record narration voice microphone",
        ),
        None,
    ),
    entry(
        Command::SetUpShow,
        p("Настройка показа…", "Set up slideshow…"),
        p(
            "произвольный показ по кругу время слайды выбранные",
            "custom show loop timings kiosk selected slides",
        ),
        None,
    ),
];
