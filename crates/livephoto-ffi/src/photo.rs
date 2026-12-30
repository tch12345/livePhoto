//! Android Motion Photos. Everything goes from file to file in small pieces, so a video is never held in memory.

use livephoto_core::{MotionPhotoError, MotionPhotoInfo, PhotoDates};

#[uniffi::remote(Record)]
pub struct MotionPhotoInfo {
    pub jpeg_size: u64,
    pub video_size: u64,
    /// -1 when the photo does not say it.
    pub presentation_timestamp_us: i64,
}

/// The date for the photo, as EXIF writes it: `2026:12:30 18:05:00` and `+08:00`.
#[uniffi::remote(Record)]
pub struct PhotoDates {
    pub date: String,
    pub offset: String,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PhotoFileError {
    #[error("the cover is not a JPEG")]
    NotAJpeg,
    #[error("the video is not an MP4")]
    NotAnMp4,
    #[error("the video is too large for a moving photo")]
    VideoTooLarge,
    #[error("no video inside the photo")]
    NotAMotionPhoto,
    #[error("{reason}")]
    File { reason: String },
}

impl From<std::io::Error> for PhotoFileError {
    fn from(error: std::io::Error) -> Self {
        Self::File { reason: error.to_string() }
    }
}

impl From<MotionPhotoError> for PhotoFileError {
    fn from(error: MotionPhotoError) -> Self {
        match error {
            MotionPhotoError::NotAJpeg => Self::NotAJpeg,
            MotionPhotoError::NotAnMp4 => Self::NotAnMp4,
            MotionPhotoError::VideoTooLarge => Self::VideoTooLarge,
            MotionPhotoError::NotAMotionPhoto => Self::NotAMotionPhoto,
            MotionPhotoError::Io(error) => error.into(),
        }
    }
}

/// Writes a photo that moves on every Android brand, and reads it back. `output_path` has to be a new file.
#[uniffi::export]
fn write_motion_photo(
    photo_path: String,
    video_path: String,
    keyframe_sec: f64,
    dates: Option<PhotoDates>,
    output_path: String,
) -> Result<MotionPhotoInfo, PhotoFileError> {
    Ok(livephoto_core::write_motion_photo_file(
        photo_path.as_ref(), video_path.as_ref(), keyframe_sec, dates.as_ref(), output_path.as_ref())?)
}

#[uniffi::export]
fn inspect_motion_photo(path: String) -> Result<MotionPhotoInfo, PhotoFileError> {
    Ok(livephoto_core::inspect_motion_photo_file(path.as_ref())?)
}

/// Writes the still photo, the video or both into new files.
#[uniffi::export]
fn split_motion_photo(
    path: String,
    photo_path: Option<String>,
    video_path: Option<String>,
) -> Result<MotionPhotoInfo, PhotoFileError> {
    let (photo, video) = (photo_path.as_deref().map(AsRef::as_ref), video_path.as_deref().map(AsRef::as_ref));
    Ok(livephoto_core::split_motion_photo_file(path.as_ref(), photo, video)?)
}

/// Changes the dates inside a photo file that belongs to the app.
#[uniffi::export]
fn set_photo_dates(path: String, dates: PhotoDates) -> Result<(), PhotoFileError> {
    Ok(livephoto_core::set_photo_file_dates(path.as_ref(), &dates)?)
}

/// False for a QuickTime movie: Android shows a photo with one inside as a still.
#[uniffi::export]
fn is_plain_mp4(path: String) -> bool {
    livephoto_core::is_plain_mp4(path.as_ref())
}
