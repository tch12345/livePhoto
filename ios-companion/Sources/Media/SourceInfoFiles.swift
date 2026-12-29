@preconcurrency import AVFoundation
import CoreLocation
import Foundation
import ImageIO

// Reads what a video says about itself, and gives it the form that photos, movies and the Photos library store.

extension SourceInfo {
    /// `usesClock` accepts the clock of the movie itself. In a movie made by this app it only tells when it was made.
    static func read(from asset: AVURLAsset, usesClock: Bool = true) async throws -> SourceInfo {
        let common = try await asset.load(.commonMetadata)
        let all = try await asset.load(.metadata)
        func text(_ identifier: AVMetadataIdentifier, android: String? = nil) async throws -> String? {
            if let item = AVMetadataItem.metadataItems(from: common, filteredByIdentifier: identifier).first {
                return try await item.load(.stringValue)
            }
            guard let android else { return nil }
            return try await all.first { $0.identifier?.rawValue == "mdta/\(android)" }?.load(.stringValue)
        }
        var created = try await text(.commonIdentifierCreationDate)
        // Android phones only set the clock of the movie itself.
        if usesClock, created == nil, let date = try await asset.load(.creationDate)?.load(.dateValue) {
            let format = ISO8601DateFormatter()
            format.timeZone = .current
            created = format.string(from: date)
        }
        return SourceInfo(
            created: created,
            location: try await text(.commonIdentifierLocation),
            make: try await text(.commonIdentifierMake, android: "com.android.manufacturer"),
            model: try await text(.commonIdentifierModel, android: "com.android.model")
        )
    }

    /// The date, place and camera of a cover photo. Without a known date it gets today's.
    var photoProperties: [CFString: Any] {
        let now = Date()
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy:MM:dd HH:mm:ss"
        let date = moment?.exifDate ?? format.string(from: now)
        format.dateFormat = "xxx"
        let offset = moment?.exifOffset ?? format.string(from: now)
        var tiff: [CFString: Any] = [kCGImagePropertyTIFFDateTime: date]
        tiff[kCGImagePropertyTIFFMake] = make
        tiff[kCGImagePropertyTIFFModel] = model
        var properties: [CFString: Any] = [
            kCGImagePropertyTIFFDictionary: tiff,
            kCGImagePropertyExifDictionary: [
                kCGImagePropertyExifDateTimeOriginal: date,
                kCGImagePropertyExifDateTimeDigitized: date,
                kCGImagePropertyExifOffsetTime: offset,
                kCGImagePropertyExifOffsetTimeOriginal: offset,
                kCGImagePropertyExifOffsetTimeDigitized: offset,
            ],
        ]
        if let place {
            var gps: [CFString: Any] = [
                kCGImagePropertyGPSLatitude: abs(place.latitude),
                kCGImagePropertyGPSLatitudeRef: place.latitude < 0 ? "S" : "N",
                kCGImagePropertyGPSLongitude: abs(place.longitude),
                kCGImagePropertyGPSLongitudeRef: place.longitude < 0 ? "W" : "E",
            ]
            if let altitude = place.altitude {
                gps[kCGImagePropertyGPSAltitude] = abs(altitude)
                gps[kCGImagePropertyGPSAltitudeRef] = altitude < 0 ? 1 : 0
            }
            properties[kCGImagePropertyGPSDictionary] = gps
        }
        return properties
    }

    var movieItems: [AVMetadataItem] {
        [
            ("com.apple.quicktime.creationdate", moment?.movieDate),
            ("com.apple.quicktime.location.ISO6709", place?.text),
            ("com.apple.quicktime.make", make),
            ("com.apple.quicktime.model", model),
        ].compactMap { key, value in
            value.map { LockScreenMetadata.makeMovieItem(key, $0) }
        }
    }

    /// For the Photos library, which keeps its own date and place.
    var libraryLocation: CLLocation? {
        guard let place else { return nil }
        return CLLocation(
            coordinate: CLLocationCoordinate2D(latitude: place.latitude, longitude: place.longitude),
            altitude: place.altitude ?? 0,
            horizontalAccuracy: 0,
            verticalAccuracy: place.altitude == nil ? -1 : 0, // negative means "not known"
            timestamp: moment?.date ?? Date()
        )
    }
}
