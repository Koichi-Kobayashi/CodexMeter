// SPDX-License-Identifier: MIT

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::*;
fn rgb(c: u32, a: u8) -> Color {
    Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, a)
}
fn draw(w: u32, h: u32, render: impl FnOnce(&mut Pixmap, Transform)) -> Image {
    let mut pix = Pixmap::new(w * 2, h * 2).unwrap();
    render(&mut pix, Transform::from_scale(2., 2.));
    Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        pix.data(),
        pix.width(),
        pix.height(),
    ))
}
fn gradient(x: f32, y: f32, colors: &[(u32, u8)]) -> Paint<'static> {
    Paint {
        shader: LinearGradient::new(
            Point::from_xy(0., 0.),
            Point::from_xy(x, y),
            colors
                .iter()
                .enumerate()
                .map(|(n, &(c, a))| {
                    GradientStop::new(n as f32 / (colors.len() - 1) as f32, rgb(c, a))
                })
                .collect(),
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap(),
        ..Paint::default()
    }
}
fn stroke(w: f32) -> Stroke {
    Stroke {
        width: w,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}
pub fn ring(idx: usize, value: f64, light: bool) -> Image {
    // カウントダウンだけが変わったときは、各リングの描画済み画像を再利用する。
    thread_local! {static CACHE:std::cell::RefCell<[(f64,bool,Image);2]>=Default::default();}
    CACHE.with_borrow_mut(|cache| {
        let (v, l, image) = &mut cache[idx];
        if *v == value && *l == light && image.size().width > 0 {
            return image.clone();
        }
        *v = value;
        *l = light;
        *image = draw(148, 148, |p, t| {
            let mut paint = Paint::default();
            let track = match (light, idx) {
                (true, _) => 0xd6e3f7,
                (_, 0) => 0x355383,
                _ => 0x443d75,
            };
            let (start, end) = if idx == 0 {
                (0x80eeff, 0x1c6bff)
            } else {
                (0xe0b7ff, 0x8542ff)
            };
            paint.set_color(rgb(track, 255));
            p.stroke_path(
                &PathBuilder::from_circle(74., 74., 63.).unwrap(),
                &paint,
                &stroke(10.5),
                t,
                None,
            );
            if value <= 0. {
                return;
            }
            let mut path = PathBuilder::new();
            path.move_to(74., 11.);
            let steps = (value * 3.).ceil() as usize;
            for n in 1..=steps {
                let a = std::f64::consts::TAU * value / 100. * n as f64 / steps as f64;
                path.line_to(74. + 63. * a.sin() as f32, 74. - 63. * a.cos() as f32);
            }
            let path = path.finish().unwrap();
            for (width, a) in [(22., 9), (18., 15), (14., 24)] {
                paint.set_color(rgb(end, a));
                p.stroke_path(&path, &paint, &stroke(width), t, None);
            }
            let line = gradient(10., 140., &[(start, 255), (end, 255)]);
            p.stroke_path(&path, &line, &stroke(10.7), t, None);
        });
        image.clone()
    })
}
pub fn chart(data: &[f64], max: f64, w: u32, h: u32, light: bool, mini: bool) -> Image {
    draw(w, h, |p, t| {
        let mut paint = Paint::default();
        let width = w as f32;
        let height = h as f32;
        let bottom = height - 4.;
        let pad = if mini { 4. } else { 11. };
        if !mini {
            paint.set_color(rgb(if light { 0x32558e } else { 0xbdd5ff }, 35));
            for i in 0..5 {
                let y = 4. + (height - 8.) * i as f32 / 4.;
                p.fill_rect(Rect::from_xywh(0., y, width, 0.6).unwrap(), &paint, t, None);
            }
        }
        if data.is_empty() {
            return;
        }
        let mut path = PathBuilder::new();
        let points: Vec<_> = data
            .iter()
            .enumerate()
            .map(|(i, v)| {
                (
                    pad + (width - 2. * pad) * i as f32 / (data.len() - 1).max(1) as f32,
                    bottom - (height - 9.) * (*v / max.max(1.)) as f32,
                )
            })
            .collect();
        path.move_to(points[0].0, points[0].1);
        for pair in points.windows(2) {
            let [(x, y), (u, v)] = [pair[0], pair[1]];
            let mid = (x + u) * 0.5;
            path.cubic_to(mid, y, mid, v, u, v)
        }
        let (x, y) = *points.last().unwrap();
        if points.len() > 1 {
            let line = path.clone().finish().unwrap();
            path.line_to(x, bottom);
            path.line_to(pad, bottom);
            path.close();
            let fill = gradient(0., bottom, &[(0x4884ff, 145), (0x4252ea, 6)]);
            p.fill_path(&path.finish().unwrap(), &fill, FillRule::Winding, t, None);
            let linepaint = gradient(
                width,
                0.,
                &[
                    (0x4dabff, 255),
                    (if mini { 0x359fff } else { 0xa277ff }, 255),
                    (0x789dff, 255),
                ],
            );
            p.stroke_path(
                &line,
                &linepaint,
                &stroke(if mini { 2. } else { 2.1 }),
                t,
                None,
            );
        }
        for (i, (a, b)) in points.iter().enumerate() {
            if !mini && points.len() < 60 {
                paint.set_color(rgb(if i % 2 == 0 { 0x7aabff } else { 0xa387ff }, 255));
                p.fill_path(
                    &PathBuilder::from_circle(*a, *b, 2.).unwrap(),
                    &paint,
                    FillRule::Winding,
                    t,
                    None,
                );
            }
        }
        for (r, c, alpha) in [
            (5., 0x619aff, 60),
            (3., 0x738bff, 255),
            (1.7, 0xeaffff, 255),
        ] {
            paint.set_color(rgb(c, alpha));
            p.fill_path(
                &PathBuilder::from_circle(x, y, r).unwrap(),
                &paint,
                FillRule::Winding,
                t,
                None,
            );
        }
    })
}
