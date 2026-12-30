//! Where the picture lands on the phone screen or in a collage. The page (`layoutCollagePanels`) and the Mac renderer
//! (`collagePanels` in `WallpaperEdit.swift`) follow this file; every app is tested with `spec/adjustments.json`.

use crate::models::{ClipEdit, CollageLayout, PanelFraming};

/// In pixels, y counted downwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The largest zoom a finger or a slider reaches.
pub const MAX_ZOOM: f64 = 3.0;

/// The place and length of each collage panel along the canvas, and the gap between them. Even, because encoders need it.
pub fn panel_spans(side: u32, count: u32, layout: CollageLayout) -> (Vec<(u32, u32)>, u32) {
    let share = if layout == CollageLayout::Columns { 0.008 } else { 0.00625 };
    let gap = (((f64::from(side) * share).round() as u32) / 2 * 2).max(4);
    let usable = side.saturating_sub(gap * (count - 1));
    let base = (usable / count) & !1;
    let last = usable.saturating_sub(base * (count - 1)) & !1;
    let spans = (0..count).map(|place| (place * (base + gap), if place + 1 == count { last } else { base }));
    (spans.collect(), gap)
}

/// The part of the canvas for each video, from top to bottom or left to right. A single video gets all of it.
pub fn panel_rects(count: u32, layout: CollageLayout) -> Vec<PixelRect> {
    let (width, height) = ClipEdit::CANVAS;
    let (across, down) = (f64::from(width), f64::from(height));
    if count < 2 {
        return vec![PixelRect { x: 0.0, y: 0.0, width: across, height: down }];
    }
    let columns = layout == CollageLayout::Columns;
    let (spans, _) = panel_spans(if columns { width } else { height }, count, layout);
    let rect = |(start, length): (u32, u32)| {
        let (start, length) = (f64::from(start), f64::from(length));
        if columns {
            PixelRect { x: start, y: 0.0, width: length, height: down }
        } else {
            PixelRect { x: 0.0, y: start, width: across, height: length }
        }
    };
    spans.into_iter().map(rect).collect()
}

/// Where the whole picture is drawn, from the corner of its panel. `source` is its size after turning. It can be larger than the panel. In a collage it
/// `stays_inside`: an empty strip never shows.
pub fn drawn_rect(source: (f64, f64), panel: (f64, f64), framing: PanelFraming, stays_inside: bool) -> PixelRect {
    if source.0 <= 0.0 || source.1 <= 0.0 {
        return PixelRect { x: 0.0, y: 0.0, width: panel.0, height: panel.1 };
    }
    let scale = (panel.0 / source.0).max(panel.1 / source.1) * framing.zoom;
    let (width, height) = (source.0 * scale, source.1 * scale);
    let moved = |offset: f64, side: f64, panel: f64| {
        let room = (side - panel).abs() / 2.0;
        let by = offset * panel;
        (panel - side) / 2.0 + if stays_inside { by.clamp(-room, room) } else { by }
    };
    PixelRect { x: moved(framing.offset_x, width, panel.0), y: moved(framing.offset_y, height, panel.1), width, height }
}

/// The zoom that shows the whole picture.
pub fn fit_zoom(source: (f64, f64), panel: (f64, f64)) -> f64 {
    let (across, down) = (panel.0 / source.0, panel.1 / source.1);
    if across > 0.0 && down > 0.0 { across.min(down) / across.max(down) } else { 1.0 }
}

/// Keeps a change from a finger or a slider within its limits: the picture cannot leave its panel, and in a collage it
/// always fills it. `source` is the size after turning.
pub fn limited_framing(framing: PanelFraming, source: (f64, f64), panel: (f64, f64), in_collage: bool) -> PanelFraming {
    if source.0 <= 0.0 || source.1 <= 0.0 {
        return PanelFraming { quarter_turns: framing.quarter_turns % 4, mirrored: framing.mirrored, ..Default::default() };
    }
    let smallest = if in_collage { 1.0 } else { fit_zoom(source, panel) / 2.0 };
    let zoom = framing.zoom.clamp(smallest, MAX_ZOOM);
    let drawn = drawn_rect(source, panel, PanelFraming { zoom, ..PanelFraming::default() }, false);
    let limited = |offset: f64, side: f64, panel: f64| {
        let room = (side / panel - 1.0).abs() / 2.0;
        let room = if in_collage { room.min(1.0) } else { room };
        offset.clamp(-room, room)
    };
    PanelFraming {
        zoom,
        offset_x: limited(framing.offset_x, drawn.width, panel.0),
        offset_y: limited(framing.offset_y, drawn.height, panel.1),
        cover_sec: framing.cover_sec.filter(|cover| cover.is_finite() && *cover >= 0.0),
        quarter_turns: framing.quarter_turns % 4,
        mirrored: framing.mirrored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(value: &serde_json::Value) -> Vec<f64> {
        value.as_array().unwrap().iter().map(|number| number.as_f64().unwrap()).collect()
    }

    #[test]
    fn pictures_land_where_the_shared_examples_say() {
        let spec: serde_json::Value = serde_json::from_str(include_str!("../../../spec/adjustments.json")).unwrap();
        for case in spec["collage"].as_array().unwrap() {
            let layout = serde_json::from_value(case["layout"].clone()).unwrap();
            let rects = panel_rects(case["count"].as_u64().unwrap() as u32, layout);
            let made: Vec<_> = rects.iter().map(|rect| vec![rect.x, rect.y, rect.width, rect.height]).collect();
            let wanted: Vec<_> = case["panels"].as_array().unwrap().iter().map(numbers).collect();
            assert_eq!(made, wanted, "{case}");
        }
        for case in spec["framing"].as_array().unwrap() {
            let (source, panel, offset, drawn) =
                (numbers(&case["source"]), numbers(&case["panel"]), numbers(&case["offset"]), numbers(&case["drawn"]));
            let framing = PanelFraming {
                zoom: case["zoom"].as_f64().unwrap(), offset_x: offset[0], offset_y: offset[1], ..Default::default()
            };
            let rect =
                drawn_rect((source[0], source[1]), (panel[0], panel[1]), framing, case["stays_inside"].as_bool().unwrap());
            for (made, wanted) in [rect.x, rect.y, rect.width, rect.height].into_iter().zip(drawn) {
                assert!((made - wanted).abs() < 0.001, "{case}: {rect:?}");
            }
        }
    }

    #[test]
    fn a_picture_cannot_be_pushed_off_the_screen() {
        let (wide, tall, screen) = ((1920.0, 1080.0), (1080.0, 1920.0), (884.0, 1920.0));
        let pushed = PanelFraming { zoom: 1.0, offset_x: 9.0, offset_y: -9.0, cover_sec: Some(f64::NAN), ..Default::default() };
        let limited = limited_framing(pushed, wide, screen, false);
        // A wide video that fills a tall screen reaches far beyond it, and its edge must still be reachable.
        assert!((limited.offset_x - 1.4306).abs() < 0.001 && limited.offset_y == 0.0 && limited.cover_sec.is_none());
        let edge = drawn_rect(wide, screen, limited, false);
        assert!(edge.x.abs() < 1e-9, "{edge:?}");
        assert_eq!(limited_framing(pushed, wide, screen, true).offset_x, 1.0);

        let zoom = |zoom, in_collage| limited_framing(PanelFraming { zoom, ..Default::default() }, tall, screen, in_collage).zoom;
        assert_eq!((zoom(9.0, false), zoom(0.01, true)), (MAX_ZOOM, 1.0));
        assert!((zoom(0.01, false) - fit_zoom(tall, screen) / 2.0).abs() < 1e-9);
        assert_eq!(limited_framing(pushed, (0.0, 0.0), screen, false), PanelFraming::default());
        // A finger that moves or resizes a picture never turns it back.
        let turned = PanelFraming { quarter_turns: 7, mirrored: true, ..pushed };
        for source in [wide, (0.0, 0.0)] {
            let limited = limited_framing(turned, source, screen, true);
            assert_eq!((limited.quarter_turns, limited.mirrored), (3, true));
        }
    }
}
