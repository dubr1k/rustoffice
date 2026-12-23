//! Готовые пути движения с номерами PowerPoint. Начало пути — середина
//! фигуры, координаты — доли слайда.

use ro_i18n::Phrase;

use super::EffectClass;
use super::preset::Preset;

/// Путь, который нарисовал пользователь.
pub(super) const CUSTOM: u32 = 0;

pub(super) struct Known {
    pub id: u32,
    code: &'static str,
    name: Phrase,
    pub path: &'static str,
}

const fn known(id: u32, code: &'static str, name: Phrase, path: &'static str) -> Known {
    Known {
        id,
        code,
        name,
        path,
    }
}

const fn p(russian: &'static str, english: &'static str) -> Phrase {
    Phrase::new(russian, english)
}

impl Known {
    pub const fn preset(&self) -> Preset {
        Preset {
            class: EffectClass::Path,
            id: self.id,
            code: self.code,
            name: self.name,
            duration: 2000,
            variants: &[],
        }
    }
}

pub(super) const PATHS: [Known; 34] = [
    known(
        0,
        "custom_path",
        p("Свой путь", "Custom Path"),
        "M 0 0 L 0.25 0 E",
    ),
    known(42, "move_down", p("Вниз", "Down"), "M 0 0 L 0 0.25 E"),
    known(64, "move_up", p("Вверх", "Up"), "M 0 0 L 0 -0.25 E"),
    known(35, "move_left", p("Влево", "Left"), "M 0 0 L -0.25 0 E"),
    known(63, "move_right", p("Вправо", "Right"), "M 0 0 L 0.25 0 E"),
    known(
        49,
        "move_diagonal_down",
        p("По диагонали вниз", "Diagonal Down Right"),
        "M 0 0 L 0.25 0.25 E",
    ),
    known(
        56,
        "move_diagonal_up",
        p("По диагонали вверх", "Diagonal Up Right"),
        "M 0 0 L 0.25 -0.25 E",
    ),
    known(
        37,
        "move_arc_down",
        p("Дуга вниз", "Arc Down"),
        "M 0 0 C 0.014 0.1 0.07 0.15 0.125 0.15 C 0.18 0.15 0.236 0.1 0.25 0 E",
    ),
    known(
        44,
        "move_arc_up",
        p("Дуга вверх", "Arc Up"),
        "M 0 0 C 0.014 -0.1 0.07 -0.15 0.125 -0.15 C 0.18 -0.15 0.236 -0.1 0.25 0 E",
    ),
    known(
        51,
        "move_arc_left",
        p("Дуга влево", "Arc Left"),
        "M 0 0 C -0.1 0.014 -0.15 0.07 -0.15 0.125 C -0.15 0.18 -0.1 0.236 0 0.25 E",
    ),
    known(
        58,
        "move_arc_right",
        p("Дуга вправо", "Arc Right"),
        "M 0 0 C 0.1 0.014 0.15 0.07 0.15 0.125 C 0.15 0.18 0.1 0.236 0 0.25 E",
    ),
    known(
        50,
        "move_turn_down",
        p("Поворот вниз", "Turn Down"),
        "M 0 0 L 0.125 0 C 0.194 0 0.25 0.056 0.25 0.125 L 0.25 0.25 E",
    ),
    known(
        36,
        "move_turn_down_right",
        p("Поворот вниз и вправо", "Turn Down Right"),
        "M 0 0 L 0 0.125 C 0 0.194 0.056 0.25 0.125 0.25 L 0.25 0.25 E",
    ),
    known(
        43,
        "move_turn_up",
        p("Поворот вверх", "Turn Up"),
        "M 0 0 L 0.125 0 C 0.194 0 0.25 -0.056 0.25 -0.125 L 0.25 -0.25 E",
    ),
    known(
        57,
        "move_turn_up_right",
        p("Поворот вверх и вправо", "Turn Up Right"),
        "M 0 0 L 0 -0.125 C 0 -0.194 0.056 -0.25 0.125 -0.25 L 0.25 -0.25 E",
    ),
    known(
        59,
        "move_s_curve",
        p("S-образная кривая", "S Curve 1"),
        "M 0 0 C 0.125 0 0.125 0.25 0.25 0.25 E",
    ),
    known(
        39,
        "move_s_curve_up",
        p("S-образная кривая вверх", "S Curve 2"),
        "M 0 0 C 0.125 0 0.125 -0.25 0.25 -0.25 E",
    ),
    known(
        40,
        "move_sine_wave",
        p("Синусоида", "Sine Wave"),
        "M 0 0 C 0.0228 -0.0833 0.0397 -0.0833 0.0625 0 C 0.0853 0.0833 0.1022 0.0833 0.125 0 \
C 0.1478 -0.0833 0.1647 -0.0833 0.1875 0 C 0.2103 0.0833 0.2272 0.0833 0.25 0 E",
    ),
    known(
        38,
        "move_zigzag",
        p("Зигзаг", "Zigzag"),
        "M 0 0 L 0.0312 -0.0625 L 0.0938 0.0625 L 0.1562 -0.0625 L 0.2188 0.0625 L 0.25 0 E",
    ),
    known(
        62,
        "move_stairs",
        p("Ступени вниз", "Stairs Down"),
        "M 0 0 L 0.0625 0 L 0.0625 0.0625 L 0.125 0.0625 L 0.125 0.125 L 0.1875 0.125 L \
0.1875 0.1875 L 0.25 0.1875 L 0.25 0.25 E",
    ),
    known(
        1,
        "move_circle",
        p("По кругу", "Circle"),
        "M 0 0 C 0.069 0 0.125 0.056 0.125 0.125 C 0.125 0.194 0.069 0.25 0 0.25 C -0.069 \
0.25 -0.125 0.194 -0.125 0.125 C -0.125 0.056 -0.069 0 0 0 Z",
    ),
    known(
        7,
        "move_square",
        p("Квадрат", "Square"),
        "M 0 0 L 0.25 0 L 0.25 0.25 L 0 0.25 Z",
    ),
    known(
        3,
        "move_diamond",
        p("Ромб", "Diamond"),
        "M 0 0 L 0.125 0.125 L 0 0.25 L -0.125 0.125 Z",
    ),
    known(
        13,
        "move_triangle",
        p("Треугольник", "Equal Triangle"),
        "M 0 0 L 0.125 0.25 L -0.125 0.25 Z",
    ),
    known(
        2,
        "move_right_triangle",
        p("Прямоугольный треугольник", "Right Triangle"),
        "M 0 0 L 0.25 0.25 L 0 0.25 Z",
    ),
    known(
        8,
        "move_trapezoid",
        p("Трапеция", "Trapezoid"),
        "M 0 0 L 0.125 0 L 0.1875 0.25 L -0.0625 0.25 Z",
    ),
    known(
        14,
        "move_parallelogram",
        p("Параллелограмм", "Parallelogram"),
        "M 0 0 L 0.1875 0 L 0.125 0.25 L -0.0625 0.25 Z",
    ),
    known(
        15,
        "move_pentagon",
        p("Пятиугольник", "Pentagon"),
        "M 0 0 L 0.1189 0.0864 L 0.0735 0.2261 L -0.0735 0.2261 L -0.1189 0.0864 Z",
    ),
    known(
        4,
        "move_hexagon",
        p("Шестиугольник", "Hexagon"),
        "M 0 0 L 0.125 0 L 0.1875 0.125 L 0.125 0.25 L 0 0.25 L -0.0625 0.125 Z",
    ),
    known(
        10,
        "move_octagon",
        p("Восьмиугольник", "Octagon"),
        "M 0 0 L 0.1036 0 L 0.1768 0.0732 L 0.1768 0.1768 L 0.1036 0.25 L 0 0.25 L -0.0732 \
0.1768 L -0.0732 0.0732 Z",
    ),
    known(
        5,
        "move_star",
        p("Пятиконечная звезда", "5 Point Star"),
        "M 0 0 L 0.0294 0.0845 L 0.1189 0.0864 L 0.0476 0.1405 L 0.0735 0.2261 L 0 0.175 L \
-0.0735 0.2261 L -0.0476 0.1405 L -0.1189 0.0864 L -0.0294 0.0845 Z",
    ),
    known(
        9,
        "move_heart",
        p("Сердце", "Heart"),
        "M 0 0 C 0.03 -0.07 0.125 -0.06 0.125 0.02 C 0.125 0.09 0.05 0.13 0 0.19 C -0.05 0.13 \
-0.125 0.09 -0.125 0.02 C -0.125 -0.06 -0.03 -0.07 0 0 Z",
    ),
    known(
        26,
        "move_figure_8",
        p("Восьмёрка по горизонтали", "Horizontal Figure 8"),
        "M 0 0 C 0.05 -0.1 0.15 -0.1 0.15 0 C 0.15 0.1 0.05 0.1 0 0 C -0.05 -0.1 -0.15 -0.1 \
-0.15 0 C -0.15 0.1 -0.05 0.1 0 0 Z",
    ),
    known(
        22,
        "move_figure_8_vertical",
        p("Восьмёрка по вертикали", "Vertical Figure 8"),
        "M 0 0 C -0.1 0.05 -0.1 0.15 0 0.15 C 0.1 0.15 0.1 0.05 0 0 C -0.1 -0.05 -0.1 -0.15 0 \
-0.15 C 0.1 -0.15 0.1 -0.05 0 0 Z",
    ),
];
