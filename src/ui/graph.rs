//! Scrolling history graphs (Performance page and sidebar thumbnails).

use super::theme::GraphColors;
use crate::sys::HISTORY;
use eframe::egui::epaint::{Mesh, PathShape, PathStroke};
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2};

pub struct Spec<'a> {
    pub series: &'a [f32],
    pub dashed: Option<&'a [f32]>,
    pub kernel: Option<&'a [f32]>,
    pub max: f32,
    pub colors: GraphColors,
    pub seq: u64,
    pub grid: bool,
    pub bg: Color32,
    pub fill: bool,
}

fn points(rect: Rect, s: &[f32], max: f32) -> Vec<Pos2> {
    let n = s.len();
    let step = rect.width() / (HISTORY - 1) as f32;
    s.iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.max.x - (n - 1 - i) as f32 * step;
            let t = if max > 0.0 { (v / max).clamp(0.0, 1.0) } else { 0.0 };
            pos2(x, rect.max.y - t * rect.height())
        })
        .collect()
}

fn area(painter: &Painter, pts: &[Pos2], base: f32, color: Color32) {
    if pts.len() < 2 {
        return;
    }
    let mut m = Mesh::default();
    for (i, p) in pts.iter().enumerate() {
        m.colored_vertex(*p, color);
        m.colored_vertex(pos2(p.x, base), color);
        if i > 0 {
            let k = (i * 2) as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    painter.add(Shape::mesh(m));
}

pub fn draw(painter: &Painter, rect: Rect, spec: &Spec) {
    let painter = painter.with_clip_rect(rect);
    painter.rect_filled(rect, 0, spec.bg);
    if spec.grid {
        let gs = Stroke::new(1.0, spec.colors.grid);
        for i in 1..10 {
            let y = (rect.min.y + rect.height() * i as f32 / 10.0).round() + 0.5;
            painter.hline(rect.x_range(), y, gs);
        }
        // Vertical lines scroll left as time advances, like Task Manager.
        let step = rect.width() / (HISTORY - 1) as f32;
        let off = (spec.seq % 3) as f32 * step;
        let mut x = rect.max.x - off;
        while x > rect.min.x {
            painter.vline(x.round() + 0.5, rect.y_range(), gs);
            x -= step * 3.0;
        }
    }
    let base = rect.max.y;
    let pts = points(rect, spec.series, spec.max);
    if spec.fill {
        area(&painter, &pts, base, spec.colors.fill);
    }
    if let Some(k) = spec.kernel {
        let kp = points(rect, k, spec.max);
        area(&painter, &kp, base, spec.colors.fill);
        if kp.len() > 1 {
            painter.add(PathShape::line(kp, PathStroke::new(1.0, spec.colors.line.gamma_multiply(0.6))));
        }
    }
    if pts.len() > 1 {
        painter.add(PathShape::line(pts, PathStroke::new(1.2, spec.colors.line)));
    }
    if let Some(d) = spec.dashed {
        let dp = points(rect, d, spec.max);
        if dp.len() > 1 {
            painter.extend(Shape::dashed_line(&dp, Stroke::new(1.2, spec.colors.line), 4.0, 3.0));
        }
    }
    painter.rect_stroke(rect, 0, Stroke::new(1.0, spec.colors.line), StrokeKind::Inside);
}

/// Horizontal stacked bar (memory composition).
pub fn composition(painter: &Painter, rect: Rect, parts: &[(f32, Color32)], border: Color32) {
    let total: f32 = parts.iter().map(|p| p.0).sum::<f32>().max(1.0);
    let mut x = rect.min.x;
    for (v, c) in parts {
        let w = rect.width() * v / total;
        let r = Rect::from_min_max(pos2(x, rect.min.y), pos2(x + w, rect.max.y));
        painter.rect_filled(r, 0, *c);
        x += w;
        if x < rect.max.x - 1.0 {
            painter.vline(x.round() + 0.5, rect.y_range(), Stroke::new(1.0, border));
        }
    }
    painter.rect_stroke(rect, 0, Stroke::new(1.0, border), StrokeKind::Inside);
}
