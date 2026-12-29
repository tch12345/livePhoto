@preconcurrency import AVFoundation
import CoreImage
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// What can be done with a finished Live Photo: take it apart, or give it another cover. The original is only read.
enum LivePhotoTools {
    static let gifFPS = 15.0, gifLongestSide = 640.0
    /// As large as the photos of an iPhone, so a huge picture does not fill the memory.
    private static let longestCover = 4032.0

    // MARK: - Files for sharing

    private static let shareRoot = FileManager.default.temporaryDirectory.appendingPathComponent("lp-share", isDirectory: true)

    /// Deletes everything that was written for sharing.
    static func clearShared() { try? FileManager.default.removeItem(at: shareRoot) }

    private static func newShareFolder() throws -> URL {
        clearShared()
        try FileManager.default.createDirectory(at: shareRoot, withIntermediateDirectories: true)
        return shareRoot
    }

    /// The title as a file name.
    private static func fileName(_ title: String) -> String {
        let clean = title.components(separatedBy: CharacterSet(charactersIn: "/\\:").union(.controlCharacters)).joined(separator: "-")
        let short = String(clean.prefix(80)).trimmingCharacters(in: .whitespaces)
        return short.isEmpty || short.hasPrefix(".") ? "LivePhoto" : short
    }

    /// The photo and the video as two ordinary files.
    static func files(photoURL: URL, movieURL: URL, title: String) throws -> [URL] {
        let folder = try newShareFolder()
        return try [photoURL, movieURL].map { source in
            let copy = folder.appendingPathComponent("\(fileName(title)).\(source.pathExtension)")
            try FileManager.default.copyItem(at: source, to: copy)
            return copy
        }
    }

    /// A GIF that repeats for ever. GIF times count in hundredths of a second.
    static func gif(of movieURL: URL, title: String) async throws -> URL {
        let output = try newShareFolder().appendingPathComponent("\(fileName(title)).gif")
        var pictures: [(image: CGImage, time: Double)] = []
        let length = try await forEachPicture(of: movieURL, fps: gifFPS, longestSide: gifLongestSide) { pictures.append(($0, $1)) }
        guard !pictures.isEmpty,
              let gif = CGImageDestinationCreateWithURL(output as CFURL, UTType.gif.identifier as CFString, pictures.count, nil) else {
            throw CompanionError.writeFailed("Could not create the GIF")
        }
        CGImageDestinationSetProperties(gif, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFLoopCount: 0]] as CFDictionary)
        for (index, picture) in pictures.enumerated() {
            let end = index + 1 < pictures.count ? pictures[index + 1].time : max(length, picture.time + 1 / gifFPS)
            // Rounded as moments, not as lengths, so the errors do not add up.
            let delay = max(0.02, ((end * 100).rounded() - (picture.time * 100).rounded()) / 100)
            CGImageDestinationAddImage(gif, picture.image, [kCGImagePropertyGIFDictionary: [
                kCGImagePropertyGIFDelayTime: delay, kCGImagePropertyGIFUnclampedDelayTime: delay,
            ]] as CFDictionary)
        }
        guard CGImageDestinationFinalize(gif) else { throw CompanionError.writeFailed("Could not write the GIF") }
        return output
    }

    /// Every frame as `frame_001.jpg`, …
    static func frames(of movieURL: URL) async throws -> [URL] {
        let folder = try newShareFolder()
        var files: [URL] = []
        _ = try await forEachPicture(of: movieURL, fps: 0, longestSide: 0) { picture, _ in
            let file = folder.appendingPathComponent(String(format: "frame_%03d.jpg", files.count + 1))
            guard let jpeg = CGImageDestinationCreateWithURL(file as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
                throw CompanionError.writeFailed(file.lastPathComponent)
            }
            CGImageDestinationAddImage(jpeg, picture, [kCGImageDestinationLossyCompressionQuality: 0.95] as CFDictionary)
            guard CGImageDestinationFinalize(jpeg) else { throw CompanionError.writeFailed(file.lastPathComponent) }
            files.append(file)
        }
        guard !files.isEmpty else { throw CompanionError.invalidMedia(L10n.tr("error.noVideoFrames")) }
        return files
    }

    /// Calls `use` for each picture on screen, at most `fps` a second (0 means every frame), turned the right way up.
    /// Returns the length of the movie.
    private static func forEachPicture(
        of movieURL: URL, fps: Double, longestSide: Double, use: (CGImage, Double) throws -> Void
    ) async throws -> Double {
        let meta = try await VideoStudioEngine().probeVideo(url: movieURL)
        let asset = AVURLAsset(url: movieURL)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }
        let orientation = VideoStudioEngine.orientation(from: try await track.load(.preferredTransform))
        let reader = try AVAssetReader(asset: asset)
        let format = meta.isHDR ? kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange : kCVPixelFormatType_32BGRA
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: Int(format)])
        guard reader.canAdd(output) else { throw CompanionError.exportFailed("Could not read the video track") }
        reader.add(output)
        guard reader.startReading() else { throw reader.error ?? CompanionError.exportFailed("Could not start reading") }
        defer { reader.cancelReading() }

        let context = CIContext(options: [.cacheIntermediates: false])
        var next = 0.0
        while let sample = output.copyNextSampleBuffer() {
            try Task.checkCancellation()
            try autoreleasepool {
                let time = CMSampleBufferGetOutputPresentationTimeStamp(sample).seconds
                guard let buffer = CMSampleBufferGetImageBuffer(sample), fps == 0 || time >= next - 0.002 else { return }
                if fps > 0 { while next <= time + 0.002 { next += 1 / fps } }
                var image = VideoStudioEngine.picture(in: buffer, isHDR: meta.isHDR).oriented(orientation)
                let scale = longestSide / max(image.extent.width, image.extent.height)
                if longestSide > 0, scale < 1 {
                    image = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale), highQualityDownsample: true)
                }
                guard let picture = context.createCGImage(image, from: image.extent.integral, format: .RGBA8, colorSpace: sRGB) else {
                    throw CompanionError.exportFailed("Could not draw a frame")
                }
                try use(picture, time)
            }
        }
        guard reader.status == .completed else {
            throw reader.error ?? CompanionError.exportFailed("The video could not be read completely")
        }
        return meta.durationSec
    }

    private static let sRGB = CGColorSpace(name: CGColorSpace.sRGB)!

    // MARK: - Another cover

    /// Makes a copy with another cover: the picture is cut to the shape of the movie from its centre and gets the same
    /// asset ID. The movie is copied unchanged. A failure leaves nothing behind.
    static func copy(movieURL: URL, withCover pictureURL: URL, to directory: URL) async throws -> (photoURL: URL, videoURL: URL) {
        let meta = try await VideoStudioEngine().probeVideo(url: movieURL)
        let asset = AVURLAsset(url: movieURL)
        let ids = AVMetadataItem.metadataItems(from: try await asset.load(.metadata), filteredByIdentifier: .quickTimeMetadataContentIdentifier)
        guard let assetId = try await ids.first?.load(.stringValue) else {
            throw CompanionError.invalidMedia(L10n.tr("error.missingContentIdentifier"))
        }
        let info = try await SourceInfo.read(from: asset, usesClock: false)

        let staging = FileManager.default.temporaryDirectory.appendingPathComponent("lp-cover-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: staging, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: staging) }
        let cover = try ImageEncoder.writeStill(
            try cutPicture(pictureURL, width: meta.width, height: meta.height), assetId: assetId, info: info, outputDir: staging
        )
        let report = try await LivePhotoChecker.check(photoURL: cover, movieURL: movieURL)
        guard !report.checks.contains(where: { $0.id == .metadata && $0.status == .fail }) else {
            throw CompanionError.writeFailed(L10n.tr("check.metadata.otherID"))
        }

        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let stem = "studio-\(UUID().uuidString.lowercased())"
        let photoURL = directory.appendingPathComponent("\(stem).\(cover.pathExtension)")
        let videoURL = directory.appendingPathComponent("\(stem).mov")
        do {
            try FileManager.default.copyItem(at: movieURL, to: videoURL)
            try FileManager.default.moveItem(at: cover, to: photoURL)
        } catch {
            try? FileManager.default.removeItem(at: videoURL)
            throw error
        }
        return (photoURL, videoURL)
    }

    /// The largest part in the wanted shape, from the centre. Never enlarged.
    private static func cutPicture(_ url: URL, width: Int, height: Int) throws -> CGImage {
        guard let picture = CIImage(contentsOf: url, options: [.applyOrientationProperty: true]) else {
            throw CompanionError.invalidMedia(L10n.tr("error.pictureUnreadable"))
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
        var image = picture.cropped(to: area)
        let scale = longestCover / max(area.width, area.height)
        if scale < 1 { image = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale), highQualityDownsample: true) }
        // The colours of the movie, so the picture does not change its look when it starts to move.
        let drawn = scale < 1 ? CGRect(x: image.extent.minX.rounded(.up), y: image.extent.minY.rounded(.up),
                                       width: image.extent.width.rounded(.down) - 1, height: image.extent.height.rounded(.down) - 1) : area
        guard let cut = CIContext(options: [.cacheIntermediates: false]).createCGImage(image, from: drawn, format: .RGBA8, colorSpace: sRGB) else {
            throw CompanionError.invalidMedia(L10n.tr("error.pictureUnreadable"))
        }
        return cut
    }
}
