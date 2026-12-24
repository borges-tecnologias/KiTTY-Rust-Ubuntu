//! A marca: um gato piscando, com `>` e `_` no lugar dos olhos.

use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Stroke};

const EYES: [&[[f32; 2]]; 2] = [&[[0.28, 0.50], [0.42, 0.61], [0.28, 0.72]], &[[0.54, 0.72], [0.74, 0.72]]];

pub fn paint(p: &Painter, r: Rect, head: Color32, eyes: Color32) {
    let at = |v: [f32; 2]| -> Pos2 { pos2(r.left() + v[0] * r.width(), r.top() + v[1] * r.height()) };
    p.rect_filled(Rect::from_min_max(at([0.08, 0.28]), at([0.92, 0.92])), r.width() * 0.2, head);
    p.add(Shape::convex_polygon(vec![at([0.08, 0.55]), at([0.08, 0.08]), at([0.46, 0.30])], head, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![at([0.92, 0.55]), at([0.54, 0.30]), at([0.92, 0.08])], head, Stroke::NONE));
    for line in EYES {
        p.add(Shape::line(line.iter().map(|v| at(*v)).collect(), Stroke::new(r.width() * 0.085, eyes)));
    }
}

/// A mesma marca em pixels, para a janela e a bandeja.
pub fn icon(size: u32) -> (Vec<u8>, u32) {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    const S: u32 = 4;
    for y in 0..size {
        for x in 0..size {
            let (mut head, mut eye) = (0, 0);
            for i in 0..S * S {
                let u = (x as f32 + (i % S) as f32 / S as f32 + 0.125) / size as f32;
                let v = (y as f32 + (i / S) as f32 / S as f32 + 0.125) / size as f32;
                if EYES.iter().any(|l| l.windows(2).any(|s| seg(u, v, s[0], s[1]) < 0.05)) {
                    eye += 1;
                } else if in_head(u, v) {
                    head += 1;
                }
            }
            let n = (S * S) as f32;
            let a = (head + eye) as f32 / n;
            let k = if head + eye > 0 { head as f32 / (head + eye) as f32 } else { 0.0 };
            for (h, e) in [(0xF5, 0x23), (0xB8, 0x17), (0x3D, 0x03)] {
                out.push((h as f32 * k + e as f32 * (1.0 - k)) as u8);
            }
            out.push((a * 255.0) as u8);
        }
    }
    (out, size)
}

fn seg(x: f32, y: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((x - a[0] - t * dx).powi(2) + (y - a[1] - t * dy).powi(2)).sqrt()
}

fn in_head(x: f32, y: f32) -> bool {
    let (cx, cy) = ((x - 0.5).abs() - 0.42 + 0.2, (y - 0.60).abs() - 0.32 + 0.2);
    let body = (cx.max(0.0).powi(2) + cy.max(0.0).powi(2)).sqrt() <= 0.2;
    let m = if x > 0.5 { 1.0 - x } else { x };
    // Orelha: triângulo (0.08,0.55) (0.08,0.08) (0.46,0.30).
    let ear = m >= 0.08 && y >= 0.08 + (m - 0.08) * (0.22 / 0.38) && y <= 0.55 - (m - 0.08) * (0.25 / 0.38);
    body || ear
}
