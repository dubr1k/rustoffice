//! Объём фигуры: скос граней, глубина и поворот камеры.

use crate::Color;

/// Скос грани. Размеры в EMU.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Bevel {
    /// Имя вида скоса в DrawingML, например `circle`.
    pub preset: String,
    pub width: i64,
    pub height: i64,
}

impl Bevel {
    pub const SIZE: i64 = 76_200;

    pub fn round(size: i64) -> Self {
        Self {
            preset: "circle".into(),
            width: size,
            height: size,
        }
    }
}

/// Камера: готовый вид и собственный поворот, если он задан.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Camera {
    /// Имя вида в DrawingML.
    pub preset: String,
    /// Поворот вокруг осей X, Y и Z в шестидесятитысячных долях градуса.
    pub rotation: Option<[i32; 3]>,
    /// Угол обзора в тех же единицах.
    pub field: Option<i32>,
}

impl Camera {
    pub const FRONT: &'static str = "orthographicFront";

    pub fn new(preset: &str) -> Self {
        Self {
            preset: preset.to_owned(),
            rotation: None,
            field: None,
        }
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self::new(Self::FRONT)
    }
}

/// Освещение: набор ламп и сторона, с которой светит главная.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Light {
    pub rig: String,
    pub side: String,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            rig: "threePt".into(),
            side: "t".into(),
        }
    }
}

impl Light {
    /// Направление на лампу в осях экрана: вправо и вниз.
    pub fn direction(&self) -> (f64, f64) {
        let part = |minus: char, plus: char| {
            let has = |side| f64::from(u8::from(self.side.contains(side)));
            has(plus) - has(minus)
        };
        let (x, y) = (part('l', 'r'), part('t', 'b'));
        let length = f64::hypot(x, y).max(1.0);
        (x / length, y / length)
    }
}

/// Размеры в EMU.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct Solid {
    pub camera: Camera,
    pub light: Light,
    pub top: Option<Bevel>,
    pub bottom: Option<Bevel>,
    /// Глубина фигуры и цвет её боковых граней.
    pub depth: i64,
    pub depth_color: Option<Color>,
    /// Ширина обводки силуэта и её цвет.
    pub contour: i64,
    pub contour_color: Option<Color>,
    pub material: Option<String>,
    /// Насколько фигура приподнята к зрителю.
    pub lift: i64,
}

impl Solid {
    /// Фигура выглядит плоской: описание есть, но объёма оно не даёт.
    pub fn is_flat(&self) -> bool {
        self.top.is_none()
            && self.bottom.is_none()
            && self.depth == 0
            && self.contour == 0
            && self.lift == 0
            && View::of(self).is_none()
    }
}

/// Виды камеры, которые предлагает программа.
pub const CAMERAS: [&str; 12] = [
    Camera::FRONT,
    "isometricLeftDown",
    "isometricRightUp",
    "isometricTopUp",
    "isometricBottomDown",
    "isometricOffAxis1Left",
    "isometricOffAxis2Right",
    "obliqueTopRight",
    "obliqueTopLeft",
    "perspectiveLeft",
    "perspectiveRight",
    "perspectiveRelaxed",
];

/// Повороты готовых видов вокруг осей X, Y и Z, в десятых долях градуса: их
/// показывает PowerPoint в параметрах объёмной фигуры.
const TURNS: [(&str, [i32; 3]); 34] = [
    ("isometricBottomDown", [354, 3147, 2998]),
    ("isometricBottomUp", [354, 453, 602]),
    ("isometricLeftDown", [350, 450, 0]),
    ("isometricLeftUp", [3250, 450, 0]),
    ("isometricRightDown", [3250, 3150, 0]),
    ("isometricRightUp", [350, 3150, 0]),
    ("isometricTopDown", [3246, 453, 2998]),
    ("isometricTopUp", [3246, 3147, 602]),
    ("isometricOffAxis1Left", [180, 640, 0]),
    ("isometricOffAxis1Right", [180, 3340, 0]),
    ("isometricOffAxis1Top", [3013, 3065, 576]),
    ("isometricOffAxis2Left", [180, 260, 0]),
    ("isometricOffAxis2Right", [180, 2960, 0]),
    ("isometricOffAxis2Top", [3013, 535, 3024]),
    ("isometricOffAxis3Bottom", [587, 3065, 3024]),
    ("isometricOffAxis3Left", [3420, 640, 0]),
    ("isometricOffAxis3Right", [3420, 3340, 0]),
    ("isometricOffAxis4Bottom", [587, 535, 576]),
    ("isometricOffAxis4Left", [3420, 260, 0]),
    ("isometricOffAxis4Right", [3420, 2960, 0]),
    ("perspectiveAbove", [3400, 0, 0]),
    ("perspectiveAboveLeftFacing", [393, 143, 3411]),
    ("perspectiveAboveRightFacing", [393, 3457, 189]),
    ("perspectiveBelow", [200, 0, 0]),
    ("perspectiveContrastingLeftFacing", [104, 439, 3564]),
    ("perspectiveContrastingRightFacing", [104, 3161, 36]),
    ("perspectiveHeroicExtremeLeftFacing", [81, 345, 3571]),
    ("perspectiveHeroicExtremeRightFacing", [81, 3255, 29]),
    ("perspectiveHeroicLeftFacing", [3490, 143, 26]),
    ("perspectiveHeroicRightFacing", [3490, 3457, 3574]),
    ("perspectiveLeft", [0, 200, 0]),
    ("perspectiveRelaxed", [3096, 0, 0]),
    ("perspectiveRelaxedModerately", [3248, 0, 0]),
    ("perspectiveRight", [0, 3400, 0]),
];

/// Половина высоты кадра в пунктах, которую камера видит при любом угле
/// обзора: 45 градусам соответствует расстояние 1090 пунктов.
const HALF_FRAME: f64 = 451.5;

/// Проекция фигуры на экран. Начало координат — середина фигуры, ось Y
/// направлена вниз, ось Z — к зрителю, единица — пункт.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    turn: [[f64; 3]; 3],
    /// Расстояние до зрителя. У параллельной проекции его нет.
    eye: Option<f64>,
    /// Сдвиг на единицу глубины у косоугольной проекции.
    slant: (f64, f64),
}

impl View {
    /// `None` — камера смотрит прямо, боковых граней не видно.
    pub fn of(solid: &Solid) -> Option<Self> {
        let camera = &solid.camera;
        let name = camera.preset.as_str();
        let known = TURNS.iter().find(|(known, _)| *known == name);
        let known = known.map_or([0.0; 3], |(_, turn)| {
            turn.map(|angle| f64::from(angle) / 10.0)
        });
        let angles = match camera.rotation {
            Some(own) => own.map(|angle| f64::from(angle) / 60_000.0),
            None => known,
        };
        let slant = slant(name);
        let is_turned = angles.iter().any(|angle| angle % 360.0 != 0.0);
        if !is_turned && slant == (0.0, 0.0) {
            return None;
        }
        let is_perspective = name.contains("erspective");
        let usual = match name.contains("HeroicExtreme") {
            true => 80.0,
            false => 45.0,
        };
        let field = camera.field.map(|own| f64::from(own) / 60_000.0);
        let field = field.unwrap_or(usual).clamp(1.0, 170.0);
        let eye = HALF_FRAME / (field / 2.0).to_radians().tan();
        Some(Self {
            turn: turned(angles),
            eye: is_perspective.then_some(eye),
            slant,
        })
    }

    /// Место точки фигуры на экране.
    pub fn place(&self, (x, y, z): (f64, f64, f64)) -> (f64, f64) {
        let row = |at: usize| {
            let [a, b, c] = self.turn[at];
            a * x + b * y + c * z
        };
        let (mut across, mut down) = (row(0) - self.slant.0 * z, row(1) - self.slant.1 * z);
        if let Some(eye) = self.eye {
            // Точка за спиной зрителя не должна вывернуть проекцию.
            let grown = eye / (eye - row(2)).max(eye * 0.05);
            across *= grown;
            down *= grown;
        }
        (across, down)
    }

    /// Прямые остаются равномерными: делить фигуру на части не нужно.
    pub fn is_parallel(&self) -> bool {
        self.eye.is_none()
    }

    /// Лицевая сторона повёрнута к зрителю.
    pub fn is_facing(&self) -> bool {
        self.turn[2][2] >= 0.0
    }
}

/// Косоугольная проекция сдвигает дальние точки в сторону из своего имени.
fn slant(name: &str) -> (f64, f64) {
    let amount = match name {
        _ if name.starts_with("oblique") => 0.3,
        _ if name.starts_with("legacy") => 0.5,
        _ => return (0.0, 0.0),
    };
    let part = |minus: &str, plus: &str| {
        f64::from(u8::from(name.contains(plus))) - f64::from(u8::from(name.contains(minus)))
    };
    let (x, y) = (part("Left", "Right"), part("Top", "Bottom"));
    let length = f64::hypot(x, y).max(1.0);
    (x / length * amount, y / length * amount)
}

/// Поворот вокруг Y, затем X, затем Z: такой порядок у PowerPoint.
fn turned([x, y, z]: [f64; 3]) -> [[f64; 3]; 3] {
    let [(sx, cx), (sy, cy), (sz, cz)] = [x, y, z].map(|angle| angle.to_radians().sin_cos());
    let about_y = [[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]];
    let about_x = [[1.0, 0.0, 0.0], [0.0, cx, sx], [0.0, -sx, cx]];
    let about_z = [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]];
    product(&about_z, &product(&about_x, &about_y))
}

fn product(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|at| a[row][at] * b[at][column]).sum())
    })
}
