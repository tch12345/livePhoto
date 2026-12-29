import Foundation

/// What a video says about where, when and with what it was filmed. It is copied into the Live Photo when the video has
/// it, and never made up. The same rules as `source_info.rs` of the desktop app.
struct SourceInfo: Equatable, Sendable {
    struct Moment: Equatable, Sendable {
        let date: Date
        /// `2026:05:01 18:30:00`, the local time of the place.
        let exifDate: String
        /// `+08:00`
        let exifOffset: String
        /// `2026-05-01T18:30:00+0800`
        let movieDate: String
    }

    struct Place: Equatable, Sendable {
        /// ISO 6709, such as `+35.6595+139.7005+040.000/`.
        let text: String
        let latitude: Double
        let longitude: Double
        let altitude: Double?
    }

    let moment: Moment?
    let place: Place?
    let make: String?
    let model: String?

    init(created: String? = nil, location: String? = nil, make: String? = nil, model: String? = nil, now: Date = Date()) {
        func text(_ value: String?) -> String? {
            let trimmed = value?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return trimmed.isEmpty ? nil : trimmed
        }
        moment = created.flatMap { Self.moment($0, now: now) }
        place = location.flatMap(Self.place)
        self.make = text(make)
        self.model = text(model)
    }

    var hasDateOrPlace: Bool { moment != nil || place != nil }

    /// What goes into the Live Photo. A camera alone is not offered as a choice, so it is not written either.
    func kept(_ isWanted: Bool) -> SourceInfo { isWanted && hasDateOrPlace ? self : SourceInfo() }

    /// An unset clock (1904, 1970) or a date in the future says nothing about the video.
    private static func moment(_ text: String, now: Date) -> Moment? {
        let form = #/(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)(?:\.\d+)?(?:Z|([+-])(\d\d):?(\d\d))/#
        guard let found = try? form.wholeMatch(in: text.trimmingCharacters(in: .whitespacesAndNewlines))?.output else { return nil }
        let sign = found.7 ?? "+", hours = found.8 ?? "00", minutes = found.9 ?? "00"
        let offset = (Int(hours)! * 60 + Int(minutes)!) * 60
        guard let zone = TimeZone(secondsFromGMT: sign == "-" ? -offset : offset) else { return nil }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let parts = DateComponents(
            year: Int(found.1), month: Int(found.2), day: Int(found.3), hour: Int(found.4), minute: Int(found.5), second: Int(found.6)
        )
        guard parts.isValidDate(in: calendar), let date = calendar.date(from: parts),
              date > Date(timeIntervalSince1970: 631_152_000), // 1990
              date < now.addingTimeInterval(86400) else { return nil } // a clock may be some hours ahead
        return Moment(
            date: date,
            exifDate: "\(found.1):\(found.2):\(found.3) \(found.4):\(found.5):\(found.6)",
            exifOffset: "\(sign)\(hours):\(minutes)",
            movieDate: "\(found.1)-\(found.2)-\(found.3)T\(found.4):\(found.5):\(found.6)\(sign)\(hours)\(minutes)"
        )
    }

    /// Latitude, longitude and height in metres. 0, 0 is what an unset receiver writes.
    private static func place(_ text: String) -> Place? {
        let numbers = text.prefix { $0 != "/" && $0 != "C" }
        let starts = numbers.indices.filter { numbers[$0] == "+" || numbers[$0] == "-" }
        let ends = starts.dropFirst() + [numbers.endIndex]
        let parts = zip(starts, ends).map { numbers[$0..<$1] }
        // More digits before the point mean degrees and minutes written together, which nothing we read uses.
        func wholeDigits(_ part: Substring) -> Int { part.dropFirst().prefix { $0 != "." }.count }
        guard parts.count >= 2, wholeDigits(parts[0]) <= 2, wholeDigits(parts[1]) <= 3 else { return nil }
        let values = parts.map { Double($0) }
        guard !values.contains(nil), let latitude = values[0], let longitude = values[1],
              abs(latitude) <= 90, abs(longitude) <= 180, latitude != 0 || longitude != 0 else { return nil }
        return Place(text: text, latitude: latitude, longitude: longitude, altitude: values.count > 2 ? values[2] : nil)
    }
}
