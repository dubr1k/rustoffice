//! Взаимное расположение частей формулы.

use egui::{Color32, Rect, pos2};
use ro_equations::Equation;
use ro_equations_view::{Drawing, draw};
use ro_i18n::Language;
use ro_stage::Stage;
use ro_view_kit::Kit;

const SIZE: f32 = 20.0;

struct Desk {
    stage: Stage,
    /// Границы, которые сообщила вёрстка.
    frame: Rect,
}

impl Desk {
    fn new(text: &str, is_display: bool) -> Self {
        let mut stage = Stage::new(800.0, 400.0);
        let mut kit = Kit::new(Language::Russian);
        let equation = Equation::parse(text).unwrap();
        let mut frame = Rect::NOTHING;
        for _ in 0..2 {
            stage.frame(Vec::new(), |ui| {
                let (ctx, color) = (ui.ctx().clone(), Color32::BLACK);
                let drawing = draw(&ctx, &mut kit.fonts, &equation, SIZE, color, is_display);
                let origin = pos2(100.0, 200.0);
                drawing.paint(ui.painter(), origin);
                frame = bounds(&drawing, origin);
            });
        }
        Self { stage, frame }
    }

    /// Место надписи на экране.
    fn at(&self, text: &str) -> Rect {
        let found = self.stage.find(text);
        let rect = found.unwrap_or_else(|| panic!("нет «{text}»:\n{}", self.stage.text()));
        assert!(
            self.frame.expand(2.0).contains_rect(rect),
            "{text} вышел за границы"
        );
        rect
    }
}

fn bounds(drawing: &Drawing, origin: egui::Pos2) -> Rect {
    Rect::from_min_max(
        pos2(origin.x, origin.y - drawing.up()),
        pos2(origin.x + drawing.width(), origin.y + drawing.down()),
    )
}

#[test]
fn fraction_is_smaller_inside_text() {
    let height = |is_display| {
        let desk = Desk::new(r"\frac{a}{b+c}", is_display);
        let (top, bottom) = (desk.at("a"), desk.at("b"));
        assert!(top.bottom() <= bottom.top());
        // Числитель стоит посередине над знаменателем.
        let middle = (bottom.left() + desk.at("c").right()) / 2.0;
        assert!((top.center().x - middle).abs() < 2.0);
        desk.frame.height()
    };
    assert!(height(false) < height(true) * 0.85);
}

#[test]
fn indices_stand_to_the_right() {
    let desk = Desk::new("x_i^2", false);
    let (base, low, high) = (desk.at("x"), desk.at("i"), desk.at("2"));
    assert!(low.left() >= base.right() - 1.0 && high.left() >= base.right() - 1.0);
    assert!(high.bottom() <= low.top() + 1.0);
    assert!(high.top() < base.top() && low.bottom() > base.bottom());
}

#[test]
fn limits_depend_on_the_place() {
    let alone = Desk::new(r"\sum_{i=1}^n{a}", true);
    let (sign, low, high) = (alone.at("∑"), alone.at("1"), alone.at("n"));
    assert!(high.bottom() <= sign.top() && sign.bottom() <= low.top());
    let limit = Desk::new(r"\lim_x{a}", false);
    assert!(limit.at("x").top() >= limit.at("lim").bottom() - 4.0);
    let power = Desk::new(r"\sin^2{a}", true);
    assert!(power.at("2").left() >= power.at("sin").right() - 1.0);
    let inside = Desk::new(r"\sum_{i=1}^n{a}", false);
    assert!(inside.at("n").left() >= inside.at("∑").right() - 1.0);
    // Пределы интеграла стоят сбоку и в отдельной строке.
    let integral = Desk::new(r"\int_0^1{x}", true);
    assert!(integral.at("1").left() >= integral.at("∫").right() - 1.0);
}

#[test]
fn rows_and_columns_are_aligned() {
    let desk = Desk::new(r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}", true);
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|text| desk.at(text).center());
    assert!((a.x - c.x).abs() < 1.5 && (b.x - d.x).abs() < 1.5);
    assert!(a.x < b.x && a.y < c.y);

    // Знаки равенства системы стоят друг под другом, хотя левые части разные.
    let desk = Desk::new(r"\begin{aligned}x+y+z&=3 \\ x&≤1\end{aligned}", true);
    assert!((desk.at("=").center().x - desk.at("≤").center().x).abs() < 1.5);
    assert!(desk.at("=").bottom() < desk.at("≤").top());
}

#[test]
fn unary_minus_is_not_spaced() {
    let gap = |text: &str| {
        let desk = Desk::new(text, false);
        desk.at("b").left() - desk.at("−").right()
    };
    assert!(gap("a-b") > gap("-b") + 2.0);
    assert!(gap("a-b") > gap("a=(-b)") + 2.0);
    assert!(gap("a-b") > gap(r"a,\ -b") + 2.0);
}

#[test]
fn every_construct_is_drawn() {
    for text in [
        r"\sqrt[3]{\frac{1+x}{1-x}}",
        r"\hat{x}\check{x}\tilde{x}\acute{x}\grave{x}\dot{x}\ddot{x}\dddot{x}\breve{x}\bar{x}\vec{x}",
        r"\overline{x}+\underline{y}",
        r"\left\{\frac{a}{b}\right\}\left[\frac{a}{b}\right]\left\langle\frac{a}{b}\right\rangle",
        r"\left\lfloor\frac{a}{b}\right\rfloor\left\lceil\frac{a}{b}\right\rceil\left\|\frac{a}{b}\right\|",
        r"\lim_{x\to 0}{\frac{\sin x}{x}}+\text{если }\mathbf{F}",
    ] {
        for is_display in [false, true] {
            let desk = Desk::new(text, is_display);
            assert!(desk.frame.width() > SIZE && desk.frame.height() > 0.5 * SIZE);
            assert!(desk.frame.is_finite(), "{text}");
        }
    }
}
