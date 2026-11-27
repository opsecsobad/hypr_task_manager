//! Hand-drawn line icons in the Fluent style (drawn on a 16x16 grid).

use eframe::egui::epaint::{CubicBezierShape, PathShape, PathStroke};
use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Menu,
    Processes,
    Performance,
    AppHistory,
    Startup,
    Users,
    Details,
    Services,
    Settings,
    Search,
    RunTask,
    EndTask,
    Efficiency,
    More,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Minimize,
    Maximize,
    Restore,
    Close,
    AppGeneric,
    Gear,
    Pause,
    Copy,
    Play,
    Stop,
    Restart,
    Check,
    Block,
    Info,
    Trash,
    User,
    SignOut,
    View,
    Folder,
    Globe,
    AppLogo,
}

struct G {
    o: Pos2,
    s: f32,
}

impl G {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.o + vec2(x * self.s, y * self.s)
    }
    fn r(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.p(x0, y0), self.p(x1, y1))
    }
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
        let n = ((a1 - a0).abs() / (PI / 16.0)).ceil().max(4.0) as usize;
        (0..=n)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                self.p(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    }
}

fn line(p: &Painter, pts: Vec<Pos2>, st: Stroke) {
    p.add(Shape::Path(PathShape::line(pts, PathStroke::from(st))));
}

fn gear(p: &Painter, g: &G, cx: f32, cy: f32, ro: f32, ri: f32, teeth: usize, st: Stroke) {
    let mut pts = Vec::new();
    let n = teeth * 4;
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU - PI / 2.0;
        let r = if (i / 2) % 2 == 0 { ro } else { ri };
        pts.push(g.p(cx + r * a.cos(), cy + r * a.sin()));
    }
    p.add(Shape::closed_line(pts, st));
}

pub fn paint(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let size = rect.width().min(rect.height());
    let g = G { o: rect.center() - Vec2::splat(size / 2.0), s: size / 16.0 };
    let w = (g.s * 1.1).max(1.0);
    let st = Stroke::new(w, color);
    let cr = |r: f32| CornerRadius::same((r * g.s).round() as u8);
    match icon {
        Icon::Menu => {
            for y in [4.0, 8.0, 12.0] {
                p.line_segment([g.p(2.0, y), g.p(14.0, y)], st);
            }
        }
        Icon::Processes => {
            p.rect_stroke(g.r(2.0, 2.5, 14.0, 13.5), cr(2.0), st, StrokeKind::Middle);
            p.line_segment([g.p(6.0, 2.5), g.p(6.0, 13.5)], st);
            p.line_segment([g.p(6.0, 6.2), g.p(14.0, 6.2)], st);
            p.line_segment([g.p(6.0, 9.8), g.p(14.0, 9.8)], st);
        }
        Icon::Performance => {
            p.rect_stroke(g.r(2.0, 2.5, 14.0, 13.5), cr(2.0), st, StrokeKind::Middle);
            line(p, vec![g.p(4.0, 9.5), g.p(6.0, 9.5), g.p(7.3, 5.5), g.p(8.8, 11.0), g.p(10.2, 7.5), g.p(12.0, 7.5)], st);
        }
        Icon::AppHistory => {
            let pts = g.arc(8.0, 8.0, 5.8, -PI * 1.1, PI * 0.75);
            line(p, pts, st);
            let a = -PI * 1.1;
            let tip = g.p(8.0 + 5.8 * a.cos(), 8.0 + 5.8 * a.sin());
            line(p, vec![tip + vec2(-2.2 * g.s, 0.0), tip, tip + vec2(0.0, 2.4 * g.s)], st);
            line(p, vec![g.p(8.0, 4.8), g.p(8.0, 8.3), g.p(10.4, 9.8)], st);
        }
        Icon::Startup => {
            line(p, g.arc(8.0, 10.0, 6.0, PI, TAU), st);
            p.line_segment([g.p(2.0, 10.0), g.p(2.0, 12.0)], st);
            p.line_segment([g.p(14.0, 10.0), g.p(14.0, 12.0)], st);
            p.line_segment([g.p(8.0, 10.0), g.p(11.2, 6.2)], st);
            p.circle_filled(g.p(8.0, 10.0), 1.3 * g.s, color);
        }
        Icon::Users => {
            p.circle_stroke(g.p(6.0, 5.2), 2.4 * g.s, st);
            line(p, g.arc(6.0, 14.0, 4.6, PI * 1.05, PI * 1.95), st);
            p.circle_stroke(g.p(11.4, 6.0), 1.9 * g.s, st);
            line(p, g.arc(11.4, 13.6, 3.4, PI * 1.25, PI * 1.95), st);
        }
        Icon::Details => {
            for y in [4.0, 8.0, 12.0] {
                p.circle_filled(g.p(3.2, y), 0.9 * g.s, color);
                p.line_segment([g.p(6.0, y), g.p(14.0, y)], st);
            }
        }
        Icon::Services => {
            // puzzle piece
            let mut pts = vec![g.p(3.0, 5.0), g.p(6.0, 5.0)];
            pts.extend(g.arc(7.5, 4.6, 1.6, PI, TAU));
            pts.extend([g.p(9.0, 5.0), g.p(12.0, 5.0), g.p(12.0, 8.0)]);
            pts.extend(g.arc(12.4, 9.5, 1.6, -PI / 2.0, PI / 2.0));
            pts.extend([g.p(12.0, 11.0), g.p(12.0, 14.0), g.p(3.0, 14.0)]);
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Settings | Icon::Gear => {
            gear(p, &g, 8.0, 8.0, 6.6, 5.0, 8, st);
            p.circle_stroke(g.p(8.0, 8.0), 2.2 * g.s, st);
        }
        Icon::Search => {
            p.circle_stroke(g.p(6.8, 6.8), 4.6 * g.s, st);
            p.line_segment([g.p(10.2, 10.2), g.p(14.0, 14.0)], st);
        }
        Icon::RunTask => {
            p.rect_stroke(g.r(2.0, 2.5, 14.0, 13.5), cr(2.0), st, StrokeKind::Middle);
            p.line_segment([g.p(2.0, 5.5), g.p(14.0, 5.5)], st);
            p.line_segment([g.p(8.0, 7.5), g.p(8.0, 11.8)], st);
            p.line_segment([g.p(5.8, 9.6), g.p(10.2, 9.6)], st);
        }
        Icon::EndTask | Icon::Block => {
            p.circle_stroke(g.p(8.0, 8.0), 6.0 * g.s, st);
            p.line_segment([g.p(3.8, 12.2), g.p(12.2, 3.8)], st);
        }
        Icon::Efficiency => {
            let a = g.p(2.5, 13.5);
            let b = g.p(13.5, 2.5);
            p.add(CubicBezierShape::from_points_stroke([a, g.p(1.5, 6.0), g.p(7.0, 2.0), b], false, Color32::TRANSPARENT, st));
            p.add(CubicBezierShape::from_points_stroke([a, g.p(9.0, 14.5), g.p(14.0, 9.0), b], false, Color32::TRANSPARENT, st));
            p.line_segment([g.p(2.5, 13.5), g.p(9.5, 6.5)], st);
        }
        Icon::More => {
            for x in [3.5, 8.0, 12.5] {
                p.circle_filled(g.p(x, 8.0), 1.1 * g.s, color);
            }
        }
        Icon::ChevronRight => line(p, vec![g.p(6.0, 3.5), g.p(10.5, 8.0), g.p(6.0, 12.5)], st),
        Icon::ChevronDown => line(p, vec![g.p(3.5, 6.0), g.p(8.0, 10.5), g.p(12.5, 6.0)], st),
        Icon::ChevronUp => line(p, vec![g.p(3.5, 10.0), g.p(8.0, 5.5), g.p(12.5, 10.0)], st),
        Icon::Minimize => {
            p.line_segment([g.p(3.0, 8.0), g.p(13.0, 8.0)], Stroke::new(1.0, color));
        }
        Icon::Maximize => {
            p.rect_stroke(g.r(3.0, 3.0, 13.0, 13.0), CornerRadius::same(1), Stroke::new(1.0, color), StrokeKind::Middle);
        }
        Icon::Restore => {
            let s1 = Stroke::new(1.0, color);
            p.rect_stroke(g.r(3.0, 5.0, 11.0, 13.0), CornerRadius::same(1), s1, StrokeKind::Middle);
            line(p, vec![g.p(5.0, 5.0), g.p(5.0, 3.0), g.p(13.0, 3.0), g.p(13.0, 11.0), g.p(11.0, 11.0)], s1);
        }
        Icon::Close => {
            let s1 = Stroke::new(1.0, color);
            p.line_segment([g.p(3.0, 3.0), g.p(13.0, 13.0)], s1);
            p.line_segment([g.p(13.0, 3.0), g.p(3.0, 13.0)], s1);
        }
        Icon::AppGeneric => {
            let body = g.r(1.5, 2.5, 14.5, 13.5);
            p.rect_filled(body, cr(1.5), Color32::from_rgb(0xF4, 0xF6, 0xF9));
            let bar = g.r(1.5, 2.5, 14.5, 5.5);
            p.rect_filled(bar, CornerRadius { nw: (1.5 * g.s) as u8, ne: (1.5 * g.s) as u8, sw: 0, se: 0 }, Color32::from_rgb(0x2B, 0x79, 0xD0));
            p.rect_stroke(body, cr(1.5), Stroke::new(1.0, Color32::from_rgb(0x6E, 0x86, 0xA3)), StrokeKind::Inside);
        }
        Icon::Pause => {
            p.circle_stroke(g.p(8.0, 8.0), 6.0 * g.s, st);
            p.line_segment([g.p(6.5, 5.5), g.p(6.5, 10.5)], st);
            p.line_segment([g.p(9.5, 5.5), g.p(9.5, 10.5)], st);
        }
        Icon::Copy => {
            p.rect_stroke(g.r(5.0, 4.5, 13.5, 14.0), cr(1.5), st, StrokeKind::Middle);
            line(p, vec![g.p(3.0, 11.0), g.p(3.0, 3.5), g.p(4.0, 2.5), g.p(10.5, 2.5)], st);
        }
        Icon::Play => {
            p.add(Shape::closed_line(vec![g.p(4.5, 2.5), g.p(13.0, 8.0), g.p(4.5, 13.5)], st));
        }
        Icon::Stop => {
            p.rect_stroke(g.r(3.0, 3.0, 13.0, 13.0), cr(1.5), st, StrokeKind::Middle);
        }
        Icon::Restart => {
            let pts = g.arc(8.0, 8.0, 5.6, -PI * 0.35, PI * 1.45);
            line(p, pts, st);
            let a = -PI * 0.35;
            let tip = g.p(8.0 + 5.6 * a.cos(), 8.0 + 5.6 * a.sin());
            line(p, vec![tip + vec2(-2.6 * g.s, -0.6 * g.s), tip, tip + vec2(0.3 * g.s, -2.6 * g.s)], st);
        }
        Icon::Check => line(p, vec![g.p(2.5, 8.5), g.p(6.0, 12.0), g.p(13.5, 4.0)], st),
        Icon::Info => {
            p.circle_stroke(g.p(8.0, 8.0), 6.0 * g.s, st);
            p.line_segment([g.p(8.0, 7.0), g.p(8.0, 11.5)], st);
            p.circle_filled(g.p(8.0, 5.0), 0.8 * g.s, color);
        }
        Icon::Trash => {
            p.line_segment([g.p(2.5, 4.0), g.p(13.5, 4.0)], st);
            line(p, vec![g.p(6.0, 4.0), g.p(6.0, 2.5), g.p(10.0, 2.5), g.p(10.0, 4.0)], st);
            line(p, vec![g.p(4.0, 4.0), g.p(4.8, 14.0), g.p(11.2, 14.0), g.p(12.0, 4.0)], st);
        }
        Icon::User => {
            p.circle_stroke(g.p(8.0, 5.0), 3.0 * g.s, st);
            line(p, g.arc(8.0, 15.0, 6.0, PI * 1.08, PI * 1.92), st);
        }
        Icon::SignOut => {
            line(p, vec![g.p(9.0, 2.5), g.p(3.0, 2.5), g.p(3.0, 13.5), g.p(9.0, 13.5)], st);
            p.line_segment([g.p(6.5, 8.0), g.p(14.0, 8.0)], st);
            line(p, vec![g.p(11.0, 5.0), g.p(14.0, 8.0), g.p(11.0, 11.0)], st);
        }
        Icon::View => {
            p.rect_stroke(g.r(2.0, 3.0, 14.0, 13.0), cr(1.5), st, StrokeKind::Middle);
            p.line_segment([g.p(2.0, 6.5), g.p(14.0, 6.5)], st);
            p.line_segment([g.p(6.5, 6.5), g.p(6.5, 13.0)], st);
        }
        Icon::Folder => {
            line(p, vec![g.p(1.5, 13.0), g.p(1.5, 3.5), g.p(6.0, 3.5), g.p(7.5, 5.0), g.p(14.5, 5.0), g.p(14.5, 13.0)], st);
            p.line_segment([g.p(1.5, 13.0), g.p(14.5, 13.0)], st);
        }
        Icon::Globe => {
            p.circle_stroke(g.p(8.0, 8.0), 6.0 * g.s, st);
            p.line_segment([g.p(2.0, 8.0), g.p(14.0, 8.0)], st);
            p.add(Shape::ellipse_stroke(g.p(8.0, 8.0), vec2(2.6 * g.s, 6.0 * g.s), st));
        }
        Icon::AppLogo => {
            let screen = g.r(0.5, 1.5, 15.5, 12.0);
            p.rect_filled(screen, cr(2.0), Color32::from_rgb(0x1F, 0x7A, 0xC9));
            p.rect_filled(g.r(1.6, 2.6, 14.4, 10.9), cr(1.2), Color32::from_rgb(0xE8, 0xF4, 0xFC));
            line(
                p,
                vec![g.p(2.5, 8.5), g.p(5.0, 8.5), g.p(6.5, 4.5), g.p(8.5, 10.0), g.p(10.0, 6.5), g.p(13.5, 6.5)],
                Stroke::new(1.3 * g.s, Color32::from_rgb(0x15, 0x9A, 0x55)),
            );
            p.rect_filled(g.r(6.0, 12.0, 10.0, 13.6), CornerRadius::ZERO, Color32::from_rgb(0x1F, 0x7A, 0xC9));
            p.rect_filled(g.r(4.0, 13.6, 12.0, 15.0), cr(0.7), Color32::from_rgb(0x1F, 0x7A, 0xC9));
        }
    }
}

/// Small green leaf used in the Status column for Efficiency mode.
pub fn leaf(p: &Painter, rect: Rect, dark: bool) {
    let c = if dark { Color32::from_rgb(0x6C, 0xCB, 0x5F) } else { Color32::from_rgb(0x0F, 0x7B, 0x0F) };
    paint(p, Icon::Efficiency, rect, c);
}

pub fn suspended(p: &Painter, rect: Rect) {
    let c = Color32::from_rgb(0xE0, 0x7B, 0x00);
    paint(p, Icon::Pause, rect, c);
}

pub fn pos(x: f32, y: f32) -> Pos2 {
    pos2(x, y)
}
