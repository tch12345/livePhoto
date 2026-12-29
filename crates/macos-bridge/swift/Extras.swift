import AppKit
import AVFoundation
import CoreImage
import Foundation
import ImageIO
import UniformTypeIdentifiers

// Taking a finished Live Photo apart: a GIF, its frames as pictures, and another cover.

private struct FilesPayload: Encodable { let count: Int }

/// Calls `use` for each picture on screen, at most `fps` a second (0 means every frame), turned the right way up.
private func forEachPicture(
    of asset: AVURLAsset, fps: Double, longestSide: Double, use: (CGImage, Double) throws -> Void
) throws -> Double {
    let loaded = try loadAssetMetadata(asset)
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: loaded.videoTrack, outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA),
    ])
    guard reader.canAdd(output) else { throw BridgeFailure(code: "read_failed", detail: "Could not read the video track") }
    reader.add(output)
    guard reader.startReading() else {
        throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading the video")
    }
    let orientation: CGImagePropertyOrientation
    switch ((rotationDegrees(from: loaded.preferredTransform) % 360) + 360) % 360 {
    case 90: orientation = .right
    case 180: orientation = .down
    case 270: orientation = .left
    default: orientation = .up
    }
    let context = CIContext(options: [.cacheIntermediates: false])
    var next = 0.0
    while let sample = output.copyNextSampleBuffer() {
        try autoreleasepool {
            let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
            guard let buffer = CMSampleBufferGetImageBuffer(sample), fps == 0 || time >= next - 0.002 else { return }
            if fps > 0 { while next <= time + 0.002 { next += 1 / fps } }
            var image = CIImage(cvPixelBuffer: buffer).oriented(orientation)
            let scale = longestSide / max(image.extent.width, image.extent.height)
            if longestSide > 0, scale < 1 {
                image = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale), highQualityDownsample: true)
            }
            guard let picture = context.createCGImage(image, from: image.extent.integral) else {
                throw BridgeFailure(code: "frame_failed", detail: "Could not draw a frame")
            }
            try use(picture, time)
        }
    }
    guard reader.status == .completed else {
        throw BridgeFailure(code: "read_failed", detail: reader.error?.localizedDescription ?? "The video could not be read completely")
    }
    return loaded.durationSec
}

/// Writes a GIF that repeats for ever. GIF times count in hundredths of a second.
@_cdecl("lp_export_gif")
public func lp_export_gif(
    _ videoPtr: UnsafePointer<CChar>?, _ outputPtr: UnsafePointer<CChar>?, _ fps: Double, _ longestSide: Double
) -> UnsafeMutablePointer<CChar> {
    guard let videoPtr, let outputPtr else { return jsonError("internal", "Null argument") }
    let output = URL(fileURLWithPath: String(cString: outputPtr))
    do {
        var pictures: [(CGImage, Double)] = []
        let length = try forEachPicture(
            of: AVURLAsset(url: URL(fileURLWithPath: String(cString: videoPtr))), fps: fps, longestSide: longestSide
        ) { pictures.append(($0, $1)) }
        guard !pictures.isEmpty, let gif = CGImageDestinationCreateWithURL(
            output as CFURL, UTType.gif.identifier as CFString, pictures.count, nil
        ) else { throw BridgeFailure(code: "write_failed", detail: "Could not create the GIF") }
        CGImageDestinationSetProperties(gif, [
            kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFLoopCount: 0],
        ] as CFDictionary)
        for (index, picture) in pictures.enumerated() {
            let end = index + 1 < pictures.count ? pictures[index + 1].1 : max(length, picture.1 + 1 / fps)
            // Rounded as moments, not as lengths, so the errors do not add up.
            let delay = max(0.02, ((end * 100).rounded() - (picture.1 * 100).rounded()) / 100)
            CGImageDestinationAddImage(gif, picture.0, [kCGImagePropertyGIFDictionary: [
                kCGImagePropertyGIFDelayTime: delay, kCGImagePropertyGIFUnclampedDelayTime: delay,
            ]] as CFDictionary)
        }
        guard CGImageDestinationFinalize(gif) else { throw BridgeFailure(code: "write_failed", detail: "Could not write the GIF") }
        // ImageIO names the older version 87a, which knows neither pauses nor repeating.
        let file = try FileHandle(forWritingTo: output)
        try file.write(contentsOf: Data("GIF89a".utf8))
        try file.close()
        return jsonSuccess(FilesPayload(count: pictures.count))
    } catch {
        return jsonError(error, fallback: "write_failed")
    }
}

/// Writes every frame as `frame_001.jpg`, … into an existing folder.
@_cdecl("lp_export_frames")
public func lp_export_frames(
    _ videoPtr: UnsafePointer<CChar>?, _ folderPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let videoPtr, let folderPtr else { return jsonError("internal", "Null argument") }
    let folder = URL(fileURLWithPath: String(cString: folderPtr), isDirectory: true)
    do {
        var count = 0
        _ = try forEachPicture(
            of: AVURLAsset(url: URL(fileURLWithPath: String(cString: videoPtr))), fps: 0, longestSide: 0
        ) { picture, _ in
            count += 1
            let file = folder.appendingPathComponent(String(format: "frame_%03d.jpg", count))
            guard let jpeg = CGImageDestinationCreateWithURL(file as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
                throw BridgeFailure(code: "write_failed", detail: file.lastPathComponent)
            }
            CGImageDestinationAddImage(jpeg, picture, [kCGImageDestinationLossyCompressionQuality: 0.95] as CFDictionary)
            guard CGImageDestinationFinalize(jpeg) else {
                throw BridgeFailure(code: "write_failed", detail: file.lastPathComponent)
            }
        }
        guard count > 0 else { throw BridgeFailure(code: "read_failed", detail: "No frame could be read") }
        return jsonSuccess(FilesPayload(count: count))
    } catch {
        return jsonError(error, fallback: "write_failed")
    }
}

/// Makes a cover from a picture of the user: filled into the shape `width` by `height` from its centre, never enlarged.
@_cdecl("lp_write_cover_from_picture")
public func lp_write_cover_from_picture(
    _ picturePtr: UnsafePointer<CChar>?, _ width: UInt32, _ height: UInt32, _ assetIdPtr: UnsafePointer<CChar>?,
    _ infoPtr: UnsafePointer<CChar>?, _ outputPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let picturePtr, let assetIdPtr, let outputPtr, width > 0, height > 0 else {
        return jsonError("internal", "Invalid argument")
    }
    let path = String(cString: picturePtr)
    guard let picture = CIImage(contentsOf: URL(fileURLWithPath: path), options: [.applyOrientationProperty: true]) else {
        return jsonError("picture_unreadable", path)
    }
    let size = picture.extent
    let shape = Double(width) / Double(height)
    let crop = size.width / size.height > shape
        ? CGSize(width: (size.height * shape).rounded(.down), height: size.height)
        : CGSize(width: size.width, height: (size.width / shape).rounded(.down))
    let area = CGRect(
        x: size.minX + ((size.width - crop.width) / 2).rounded(.down),
        y: size.minY + ((size.height - crop.height) / 2).rounded(.down),
        width: crop.width, height: crop.height
    )
    let output = URL(fileURLWithPath: String(cString: outputPtr))
    // The colours of the movie, so the picture does not change its look when it starts to move.
    let colours = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
    guard let image = CIContext(options: [.cacheIntermediates: false]).createCGImage(picture, from: area, format: .RGBA8, colorSpace: colours),
          let heic = CGImageDestinationCreateWithURL(output as CFURL, UTType.heic.identifier as CFString, 1, nil) else {
        return jsonError("write_failed", "Could not create the HEIC file")
    }
    CGImageDestinationAddImage(heic, image, coverProperties(assetIdentifier: String(cString: assetIdPtr), info: .decode(infoPtr)))
    guard CGImageDestinationFinalize(heic) else { return jsonError("write_failed", "Could not write the HEIC file") }
    return jsonSuccess(FilesPayload(count: 1))
}

/// Answers "Create Live Photo" in the menu of a video in Finder (NSServices in Info.plist).
private final class FinderService: NSObject {
    static let shared = FinderService()

    @objc func createLivePhoto(_ pasteboard: NSPasteboard, userData: String, error: AutoreleasingUnsafeMutablePointer<NSString>) {
        let files = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        guard !files.isEmpty else { return }
        NSApp.activate(ignoringOtherApps: true)
        // The same way in as "Open With".
        NSApp.delegate?.application?(NSApp, open: files)
    }
}

@_cdecl("lp_offer_finder_service")
public func lp_offer_finder_service() {
    DispatchQueue.main.async { NSApplication.shared.servicesProvider = FinderService.shared }
}
