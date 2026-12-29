//! 底板、陰影與圖示依螢幕縮放先畫成點陣圖，動畫時只要搬動圖片。
//! 尺寸單位是 96 DPI；邊長都取偶數像素，中心才會落在整數像素上。

use std::f64::consts::PI;

use taskbarpop_core::layout::{Arc, INNER_RADIUS, ITEM_DIAMETER, OUTER_RADIUS};
use taskbarpop_core::settings::Style;

use crate::frame::{Frame, PLATE_EDGE, expanded};
use crate::raster::{Bitmap, Canvas};
use crate::theme::{Color, PLATE_WIDTH, Palette, icon_size};

pub const DISC_SIDE: f64 = 106.0;
pub const RADIUS: f64 = ITEM_DIAMETER / 2.0;

const BARE_ICON_SIDE: f64 = 74.0;
const FLAT_RADIUS: f64 = PLATE_WIDTH / 2.0 - 4.0;
// 格狀的共用底板的圓角，不含邊。
const PLATE_CORNER: f64 = 24.0;
// 兩圈的底板相隔 18，多蓋住兩邊各 2。
const BETWEEN_WIDTH: f64 = OUTER_RADIUS - INNER_RADIUS - PLATE_WIDTH + 4.0;

pub fn even_pixels(size: f64, scale: f64) -> usize {
    2 * (size * scale / 2.0).round_ties_even() as usize
}

/// 圓形底：外圈 edge_width 寬度的邊，加上陰影。
pub fn disc(fill: Color, edge: Color, edge_width: f64, scale: f64) -> Bitmap {
    let side = even_pixels(DISC_SIDE, scale);
    let mut image = Bitmap::new(side, side);
    let (middle, mut canvas) = (side as f64 / 2.0, image.canvas());
    canvas.disc(middle, middle, (RADIUS + edge_width) * scale, edge);
    canvas.disc(middle, middle, RADIUS * scale, fill);
    image.with_shadow(4.0 * scale, 18.0 * scale, 0.4)
}

/// 沒有邊和陰影的圓，放在共用底板上用，比底板窄才不會凸出去。
pub fn flat_disc(fill: Color, scale: f64) -> Bitmap {
    let side = even_pixels(DISC_SIDE, scale);
    let mut image = Bitmap::new(side, side);
    image.canvas().disc(side as f64 / 2.0, side as f64 / 2.0, FLAT_RADIUS * scale, fill);
    image
}

pub fn icon(icon: &Bitmap, style: Style, scale: f64) -> Bitmap {
    let size = even_pixels(icon_size(style), scale);
    let small = icon.resized(size, size);
    if style != Style::Bare {
        return small;
    }
    let side = even_pixels(BARE_ICON_SIDE, scale);
    let mut image = Bitmap::new(side, side);
    let inset = (side - size) as i32 / 2;
    image.canvas().copy(&small, inset, inset, 256);
    image.with_shadow(2.0 * scale, 8.0 * scale, 0.45)
}

/// 整組共用的底板：弧形是一圈或兩圈的弧，格狀是圓角矩形。
pub fn plate(frame: &Frame, palette: &Palette) -> Bitmap {
    let mut image = Bitmap::new(frame.pixels.width as usize, frame.pixels.height as usize);
    let (scale, mut canvas) = (frame.scale, image.canvas());
    if let Some(plate) = frame.plate {
        for (color, more) in [(palette.edge, PLATE_EDGE), (palette.plate, 0.0)] {
            let area = expanded(plate, more);
            let area = (area.left * scale, area.top * scale, area.right * scale, area.bottom * scale);
            canvas.rounded(area, (PLATE_CORNER + more) * scale, color);
        }
    }
    let between = match frame.arcs[..] {
        [inner, outer] => Some(between(inner, outer)),
        _ => None,
    };
    // 先畫完所有的邊再畫底，兩圈才會連成一片。
    for (color, more) in [(palette.edge, PLATE_EDGE), (palette.plate, 0.0)] {
        for arc in &frame.arcs {
            draw_arc(&mut canvas, arc, color, PLATE_WIDTH + 2.0 * more, scale, true);
        }
        if let Some(arc) = between {
            // 平頭沒有往外多出來的部分，兩端各縮一個邊寬才看得到邊。
            let cut = (PLATE_EDGE - more) / arc.radius;
            let arc = Arc { start: arc.start + cut, end: arc.end - cut, ..arc };
            draw_arc(&mut canvas, &arc, color, BETWEEN_WIDTH + 2.0 * more, scale, false);
        }
    }
    image.with_shadow(4.0 * scale, 15.0 * scale, 0.35)
}

/// 兩圈正中間的弧，用來補滿兩圈之間的縫。
fn between(inner: Arc, outer: Arc) -> Arc {
    Arc {
        center: inner.center,
        radius: (inner.radius + outer.radius) / 2.0,
        start: inner.start.max(outer.start),
        end: inner.end.min(outer.end),
    }
}

/// 有寬度的弧；round 是兩端要不要圓頭。
fn draw_arc(canvas: &mut Canvas, arc: &Arc, color: Color, width: f64, scale: f64, round: bool) {
    let (x, y, radius, half) = (arc.center.x * scale, arc.center.y * scale, arc.radius * scale, width * scale / 2.0);
    let (first, last) = (arc.at(arc.start), arc.at(arc.end));
    let to_end = |px: f64, py: f64| {
        (px - first.x * scale).hypot(py - first.y * scale).min((px - last.x * scale).hypot(py - last.y * scale))
    };
    let (middle, reach) = ((arc.start + arc.end) / 2.0, (arc.end - arc.start) / 2.0);
    let outside = radius + half + 1.0;
    let area = (x - outside, y - outside, x + outside, y + outside);
    canvas.fill(area, color, |px, py| {
        let distance = (px - x).hypot(py - y);
        let along = (distance - radius).abs();
        // 離底板很遠的像素不用算角度。
        if along > half + 1.0 && !round {
            return 0.0;
        }
        let mut angle = (px - x).atan2(y - py) - middle;
        if angle > PI {
            angle -= 2.0 * PI;
        } else if angle < -PI {
            angle += 2.0 * PI;
        }
        let past = (angle.abs() - reach) * distance;
        if round {
            half + 0.5 - if past <= 0.0 { along } else { to_end(px, py) }
        } else {
            (half + 0.5 - along).min(0.5 - past)
        }
    });
}
