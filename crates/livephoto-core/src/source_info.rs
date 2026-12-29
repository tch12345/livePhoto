//! What a video says about where, when and with what it was filmed. It is copied into the Live Photo when
//! the video has it, and never made up.

use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    /// ISO 8601 with its time zone, such as `2026-05-01T18:30:00+0800`.
    #[serde(default)]
    pub created: Option<String>,
    /// ISO 6709, such as `+35.6595+139.7005+040.000/`.
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub make: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// The same facts in the forms that photo and movie files store.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StoredInfo {
    /// `2026:05:01 18:30:00`
    pub exif_date: Option<String>,
    /// `+08:00`
    pub exif_offset: Option<String>,
    /// `2026-05-01T18:30:00+0800`
    pub movie_date: Option<String>,
    pub location: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub altitude: Option<f64>,
    pub make: Option<String>,
    pub model: Option<String>,
}

/// How a movie is written.
#[derive(Debug, Clone, Default)]
pub struct WriteOptions {
    /// Copy the picture without encoding it, when the format allows.
    pub passthrough: bool,
    /// Leave the sound out.
    pub mute: bool,
    pub info: SourceInfo,
}

impl From<bool> for WriteOptions {
    fn from(passthrough: bool) -> Self {
        Self { passthrough, ..Self::default() }
    }
}

impl SourceInfo {
    pub fn is_empty(&self) -> bool {
        self.stored() == StoredInfo::default()
    }

    pub fn stored(&self) -> StoredInfo {
        let date = self.created.as_deref().and_then(parse_date);
        let place = self.location.as_deref().and_then(parse_location);
        let text = |value: &Option<String>| {
            value.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_string)
        };
        StoredInfo {
            exif_date: date.map(|date| date.format("%Y:%m:%d %H:%M:%S").to_string()),
            exif_offset: date.map(|date| date.format("%:z").to_string()),
            movie_date: date.map(|date| date.format("%Y-%m-%dT%H:%M:%S%z").to_string()),
            location: place.and(self.location.clone()),
            latitude: place.map(|place| place.0),
            longitude: place.map(|place| place.1),
            altitude: place.and_then(|place| place.2),
            make: text(&self.make),
            model: text(&self.model),
        }
    }
}

/// An unset clock (1904, 1970) or a date in the future says nothing about the video.
fn parse_date(text: &str) -> Option<DateTime<FixedOffset>> {
    let text = text.trim();
    let date = DateTime::parse_from_rfc3339(text)
        .or_else(|_| DateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f%z"))
        .ok()?;
    let earliest = DateTime::parse_from_rfc3339("1990-01-01T00:00:00Z").ok()?;
    let latest = Utc::now() + chrono::Duration::days(1);
    (date > earliest && date < latest).then_some(date)
}

/// Latitude, longitude and height in metres. 0, 0 is what an unset receiver writes.
fn parse_location(text: &str) -> Option<(f64, f64, Option<f64>)> {
    let numbers = text.split(['/', 'C']).next()?;
    let mut starts: Vec<usize> = numbers.match_indices(['+', '-']).map(|(at, _)| at).collect();
    starts.push(numbers.len());
    let parts: Vec<&str> = starts.windows(2).map(|ends| &numbers[ends[0]..ends[1]]).collect();
    // More digits before the point mean degrees and minutes written together, which nothing we read uses.
    let whole_digits = |part: &str| part[1..].split('.').next().map_or(0, str::len);
    if whole_digits(parts.first()?) > 2 || whole_digits(parts.get(1)?) > 3 {
        return None;
    }
    let values: Vec<f64> = parts.iter().map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let (&latitude, &longitude) = (values.first()?, values.get(1)?);
    let known = latitude.abs() <= 90.0 && longitude.abs() <= 180.0 && (latitude, longitude) != (0.0, 0.0);
    known.then_some((latitude, longitude, values.get(2).copied()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(created: &str, location: &str) -> StoredInfo {
        SourceInfo { created: Some(created.into()), location: Some(location.into()), ..Default::default() }.stored()
    }

    #[test]
    fn keeps_the_local_time_and_place_of_the_video() {
        let stored = info("2026-05-01T18:30:00+0800", "+35.6595+139.7005+040.000/");
        assert_eq!(stored.exif_date.as_deref(), Some("2026:05:01 18:30:00"));
        assert_eq!(stored.exif_offset.as_deref(), Some("+08:00"));
        assert_eq!(stored.movie_date.as_deref(), Some("2026-05-01T18:30:00+0800"));
        assert_eq!((stored.latitude, stored.longitude, stored.altitude), (Some(35.6595), Some(139.7005), Some(40.0)));
        // Android and FFmpeg write these forms.
        let stored = info("2026-05-01T10:30:00.000000Z", "-33.8568-070.2153/");
        assert_eq!(stored.exif_offset.as_deref(), Some("+00:00"));
        assert_eq!((stored.latitude, stored.longitude, stored.altitude), (Some(-33.8568), Some(-70.2153), None));
    }

    #[test]
    fn unset_or_broken_facts_are_left_out() {
        for (date, place) in [
            ("1904-01-01T00:00:00Z", "+00.0000+000.0000/"),
            ("1970-01-01T00:00:00Z", "+91.0000+010.0000/"),
            ("2999-01-01T00:00:00Z", "somewhere"),
            ("yesterday", "+35.6595/"),
            // Degrees and minutes: 0 degrees 30.5 minutes is not 30.5 degrees.
            ("", "+0030.5000+00059.5000/"),
        ] {
            assert_eq!(info(date, place), StoredInfo::default(), "{date} {place}");
        }
        assert!(SourceInfo { make: Some("  ".into()), ..Default::default() }.is_empty());
    }
}
