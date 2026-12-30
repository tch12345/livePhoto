/// How much smaller a video may be read before it is drawn into its panel: 1 is the full size, 2 is half.
///
/// A 4K video in a third of the phone screen shows less than half of its pixels, so reading half of them saves most of
/// the memory and nothing is lost. A zoomed panel shows more of them and gets the full size. Every app reads its videos
/// with this rule, and `spec/decode-policy.json` holds the examples.
///
/// `video` is the upright size after turning, `zoom` 1 fills the `panel`.
pub fn read_divider(video: (f64, f64), panel: (f64, f64), zoom: f64) -> u32 {
    let scale = (panel.0 / video.0).max(panel.1 / video.1) * zoom;
    if scale > 0.0 && scale <= 0.5 { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn matches_the_shared_examples() {
        let spec: Value = serde_json::from_str(include_str!("../../../spec/decode-policy.json")).unwrap();
        let cases = spec["read_divider"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let size = |key: &str| (case[key][0].as_f64().unwrap(), case[key][1].as_f64().unwrap());
            let (video, panel, zoom) = (size("video"), size("panel"), case["zoom"].as_f64().unwrap());
            let divider = read_divider(video, panel, zoom);
            assert_eq!(u64::from(divider), case["divider"].as_u64().unwrap(), "{}", case["name"]);
            // The picture is never enlarged because it was read too small.
            let drawn = (panel.0 / video.0).max(panel.1 / video.1) * zoom * video.0;
            assert!(divider == 1 || video.0 / f64::from(divider) >= drawn, "{}", case["name"]);
        }
    }

    #[test]
    fn an_unknown_size_is_read_in_full() {
        assert_eq!(read_divider((0.0, 0.0), (884.0, 636.0), 1.0), 1);
    }
}
