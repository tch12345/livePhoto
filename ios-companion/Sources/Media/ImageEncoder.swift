@preconcurrency import AVFoundation
import CoreGraphics
import CoreMedia
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// ImageIO and AVFoundation cover-still encoding helpers shared across export and assembly flows.
enum ImageEncoder {
    // MARK: - Cover JPEG Export (Android Motion Photo)

    /// Re-encodes a full-resolution cover photo to a clean single-stream JPEG (NO MPF / Apple HDR
    /// Gain Map trailing JPEG) while preserving full pixel resolution and standard EXIF/orientation.
    ///
    /// Avoiding `CGImageDestinationAddImageFromSource` on iPhone HEIC photos prevents ImageIO from
    /// copying Apple's auxiliary HDR Gain Map after the primary JPEG EOI (`FF D9`), which would
    /// corrupt Samsung Gallery and Android Motion Photo container offsets.
    static func encodeFullResJPEG(from sourceURL: URL, quality: CGFloat) throws -> Data {
        guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil) else {
            throw CompanionError.invalidMedia("Could not open cover photo")
        }
        guard let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            throw CompanionError.invalidMedia("Could not decode cover image")
        }
        let mutableData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            mutableData as CFMutableData,
            UTType.jpeg.identifier as CFString,
            1,
            nil
        ) else {
            throw CompanionError.writeFailed("Could not create JPEG encoder")
        }

        let srcProps = (CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any]) ?? [:]
        var cleanProps: [String: Any] = [
            kCGImageDestinationLossyCompressionQuality as String: quality,
        ]
        for key in [
            kCGImagePropertyExifDictionary as String,
            kCGImagePropertyTIFFDictionary as String,
            kCGImagePropertyGPSDictionary as String,
            kCGImagePropertyOrientation as String,
            kCGImagePropertyDPIWidth as String,
            kCGImagePropertyDPIHeight as String,
        ] {
            if let value = srcProps[key] {
                cleanProps[key] = value
            }
        }

        // Android galleries sort by these dates. With the old ones, a photo that was just sent is hidden between old ones.
        // Only the copy changes; the Live Photo on this iPhone keeps its date.
        let now = Date()
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy:MM:dd HH:mm:ss"
        let date = format.string(from: now)
        format.dateFormat = "xxx"
        let offset = format.string(from: now)
        var exif = cleanProps[kCGImagePropertyExifDictionary as String] as? [String: Any] ?? [:]
        for key in [kCGImagePropertyExifDateTimeOriginal, kCGImagePropertyExifDateTimeDigitized] { exif[key as String] = date }
        for key in [kCGImagePropertyExifOffsetTime, kCGImagePropertyExifOffsetTimeOriginal, kCGImagePropertyExifOffsetTimeDigitized] {
            exif[key as String] = offset
        }
        var tiff = cleanProps[kCGImagePropertyTIFFDictionary as String] as? [String: Any] ?? [:]
        tiff[kCGImagePropertyTIFFDateTime as String] = date
        cleanProps[kCGImagePropertyExifDictionary as String] = exif
        cleanProps[kCGImagePropertyTIFFDictionary as String] = tiff

        CGImageDestinationAddImage(dest, cgImage, cleanProps as CFDictionary)
        guard CGImageDestinationFinalize(dest), mutableData.length >= 4 else {
            throw CompanionError.writeFailed("Could not finalize JPEG cover photo")
        }
        return mutableData as Data
    }

    // MARK: - Preview Thumbnail Downsampling

    /// Produces a display-oriented JPEG preview thumbnail bounded by `maxPixelSize`.
    static func makePreviewJPEG(from sourceURL: URL, maxPixelSize: Int) -> Data? {
        guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil) else { return nil }
        return makePreviewJPEG(from: source, maxPixelSize: maxPixelSize)
    }

    /// Produces a display-oriented JPEG preview thumbnail bounded by `maxPixelSize` from image bytes.
    static func makePreviewJPEG(from data: Data, maxPixelSize: Int) -> Data? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return makePreviewJPEG(from: source, maxPixelSize: maxPixelSize)
    }

    private static func makePreviewJPEG(from source: CGImageSource, maxPixelSize: Int) -> Data? {
        let thumbOpts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOpts as CFDictionary) else {
            return nil
        }
        let mutableData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            mutableData as CFMutableData,
            UTType.jpeg.identifier as CFString,
            1,
            nil
        ) else {
            return nil
        }
        let opts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.85]
        CGImageDestinationAddImage(dest, cgImage, opts as CFDictionary)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return mutableData as Data
    }

    // MARK: - Live Photo Cover Still (Apple MakerNote "17")

    /// Writes a HEIC (or JPEG fallback) still image carrying the Apple Live Photo asset identifier
    /// under `MakerApple["17"]`.
    static func writeStillWithAssetId(
        jpegData: Data,
        assetId: String,
        outputDir: URL
    ) throws -> URL {
        guard let source = CGImageSourceCreateWithData(jpegData as CFData, nil) else {
            throw CompanionError.invalidJPEG
        }
        let existingProps = (CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any]) ?? [:]
        var makerApple = (existingProps[kCGImagePropertyMakerAppleDictionary as String] as? [String: Any]) ?? [:]
        makerApple["17"] = assetId

        let overrideProps: [String: Any] = [
            kCGImagePropertyMakerAppleDictionary as String: makerApple,
            kCGImageDestinationLossyCompressionQuality as String: 0.96,
        ]

        let heicURL = outputDir.appendingPathComponent("cover.heic")
        if let dest = CGImageDestinationCreateWithURL(heicURL as CFURL, UTType.heic.identifier as CFString, 1, nil) {
            CGImageDestinationAddImageFromSource(dest, source, 0, overrideProps as CFDictionary)
            if CGImageDestinationFinalize(dest) {
                return heicURL
            }
        }

        // Fallback to JPEG with Apple MakerNote asset ID.
        let jpgURL = outputDir.appendingPathComponent("cover.jpg")
        guard let dest = CGImageDestinationCreateWithURL(jpgURL as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw CompanionError.writeFailed("Could not create still image destination")
        }
        CGImageDestinationAddImageFromSource(dest, source, 0, overrideProps as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw CompanionError.writeFailed("Could not finalize still image")
        }
        return jpgURL
    }

    /// Extracts an exact video frame at `timeSec` and writes it as a HEIC/JPEG cover still carrying
    /// Apple MakerNote `"17"` = `assetId`.
    static func writeVideoFrameStillWithAssetId(
        asset: AVURLAsset,
        timeSec: Double,
        assetId: String,
        info: SourceInfo,
        outputDir: URL
    ) async throws -> URL {
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        let targetTime = CMTime(seconds: max(0.0, timeSec), preferredTimescale: 600)
        let cgImage = try await generator.image(at: targetTime).image
        return try writeStill(cgImage, assetId: assetId, info: info, outputDir: outputDir)
    }

    /// Writes a decoded frame as the HEIC/JPEG cover still carrying Apple MakerNote `"17"` = `assetId`.
    static func writeStill(_ cgImage: CGImage, assetId: String, info: SourceInfo, outputDir: URL) throws -> URL {
        let heicURL = outputDir.appendingPathComponent("cover.heic")
        var props = info.photoProperties
        props[kCGImageDestinationLossyCompressionQuality] = 0.96
        props[kCGImagePropertyMakerAppleDictionary] = ["17": assetId]
        if let dest = CGImageDestinationCreateWithURL(heicURL as CFURL, UTType.heic.identifier as CFString, 1, nil) {
            CGImageDestinationAddImage(dest, cgImage, props as CFDictionary)
            if CGImageDestinationFinalize(dest) {
                return heicURL
            }
        }
        let jpgURL = outputDir.appendingPathComponent("cover.jpg")
        guard let dest = CGImageDestinationCreateWithURL(jpgURL as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw CompanionError.writeFailed("Could not create cover still")
        }
        CGImageDestinationAddImage(dest, cgImage, props as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw CompanionError.writeFailed("Could not finalize cover still")
        }
        return jpgURL
    }
}
