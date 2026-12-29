/// What the galleries of Xiaomi, OPPO and vivo look for in a moving photo, besides Google's fields.
/// The same bytes as `brand_xmp` and `add_brand_exif` in crates/livephoto-core, tested with spec/android-brands.json,
/// which says where the names come from. No such phone has confirmed them yet.
enum AndroidBrands {
    /// For the `rdf:Description`, with a space at the end.
    static func xmp(ptsUs: Int64, videoLength: Int) -> String {
        "xmlns:OpCamera=\"http://ns.oplus.com/photos/1.0/camera/\" " +
            "xmlns:VCamera=\"http://ns.vivo.com/photos/1.0/camera/\" " +
            "OpCamera:MotionPhotoPrimaryPresentationTimestampUs=\"\(ptsUs)\" " +
            "OpCamera:MotionPhotoOwner=\"oplus\" " +
            "OpCamera:OLivePhotoVersion=\"2\" " +
            "OpCamera:VideoLength=\"\(videoLength)\" " +
            "VCamera:VMotionPhotoVersion=\"1\" " +
            "VCamera:VMotionPhotoSource=\"1\" " +
            "VCamera:VMediaKitVersion=\"1\" "
    }

    /// Adds the EXIF marks of Xiaomi (tag 0x8897) and OPPO (a comment) to a JPEG. A comment that is there stays.
    /// A photo whose EXIF cannot be read or would become too long is returned as it was.
    static func addExif(to jpeg: [UInt8]) -> [UInt8] {
        guard jpeg.count >= 4 else { return jpeg }
        var (from, to) = (2, 2)
        var tiff: [UInt8] = [0x4D, 0x4D, 0, 0x2A, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0]
        if let start = exifStart(jpeg) {
            let end = start - 8 + Int(jpeg[start - 8]) << 8 + Int(jpeg[start - 7])
            guard end >= start, end <= jpeg.count else { return jpeg }
            (from, to, tiff) = (start - 10, end, Array(jpeg[start..<end]))
        }
        guard let marked = addTags(to: tiff), marked.count + 8 <= Int(UInt16.max) else { return jpeg }
        let length = marked.count + 8
        return Array(jpeg[..<from]) + [0xFF, 0xE1, UInt8(length >> 8), UInt8(length & 0xFF)] + Array("Exif\0\0".utf8) + marked + jpeg[to...]
    }

    /// Where the TIFF data of the EXIF segment begins.
    private static func exifStart(_ jpeg: [UInt8]) -> Int? {
        var at = 2
        while at + 4 <= jpeg.count, jpeg[at] == 0xFF, jpeg[at + 1] != 0xDA {
            if jpeg[at + 1] == 0xE1, jpeg[(at + 4)...].starts(with: Array("Exif\0\0".utf8)) { return at + 10 }
            at += 2 + Int(jpeg[at + 2]) << 8 + Int(jpeg[at + 3])
        }
        return nil
    }

    /// Everything that is there keeps its place. Changed directories are written again at the end.
    private static func addTags(to original: [UInt8]) -> [UInt8]? {
        let (exifTag, xiaomi, comment) = (0x8769, 0x8897, 0x9286)
        let oppo = Array("ASCII\0\0\0oplus_8388608".utf8)
        var tiff = original
        let little = tiff.starts(with: [0x49, 0x49])

        func number(_ bytes: ArraySlice<UInt8>) -> Int {
            (little ? Array(bytes.reversed()) : Array(bytes)).reduce(0) { $0 << 8 | Int($1) }
        }
        func bytes(_ value: Int, _ size: Int) -> [UInt8] {
            let small = (0..<size).map { UInt8(truncatingIfNeeded: value >> (8 * $0)) }
            return little ? small : small.reversed()
        }
        func tag(_ entry: [UInt8]) -> Int { number(entry[0..<2]) }
        /// The entries of a directory, 12 bytes each, and the place of the next directory.
        func directory(at start: Int) -> (entries: [[UInt8]], next: [UInt8])? {
            guard start + 2 <= tiff.count else { return nil }
            let end = start + 2 + number(tiff[start..<start + 2]) * 12
            guard end + 4 <= tiff.count else { return nil }
            let entries = stride(from: start + 2, to: end, by: 12).map { Array(tiff[$0..<$0 + 12]) }
            return (entries, Array(tiff[end..<end + 4]))
        }
        func entry(_ tag: Int, kind: Int, count: Int, value: [UInt8]) -> [UInt8] {
            bytes(tag, 2) + bytes(kind, 2) + bytes(count, 4) + value
        }
        func written(_ entries: [[UInt8]], next: [UInt8]) -> [UInt8] {
            bytes(entries.count, 2) + entries.sorted { tag($0) < tag($1) }.flatMap { $0 } + next
        }

        guard tiff.count >= 8 else { return nil }
        let first = number(tiff[4..<8])
        guard var main = directory(at: first) else { return nil }
        let pointer = main.entries.firstIndex { tag($0) == exifTag }
        var exif: (entries: [[UInt8]], next: [UInt8]) = ([], [0, 0, 0, 0])
        if let pointer {
            guard let found = directory(at: number(main.entries[pointer][8..<12])) else { return nil }
            exif = found
        }
        if tiff.count % 2 == 1 { tiff.append(0) }
        if !exif.entries.contains(where: { tag($0) == xiaomi }) {
            exif.entries.append(entry(xiaomi, kind: 1, count: 1, value: [1, 0, 0, 0]))
        }
        if !exif.entries.contains(where: { tag($0) == comment }) {
            exif.entries.append(entry(comment, kind: 7, count: oppo.count, value: bytes(tiff.count, 4)))
            tiff += oppo
            if oppo.count % 2 == 1 { tiff.append(0) }
        }
        let exifAt = bytes(tiff.count, 4)
        tiff += written(exif.entries, next: exif.next)
        if let pointer {
            let value = first + 2 + pointer * 12 + 8
            tiff.replaceSubrange(value..<value + 4, with: exifAt)
        } else {
            main.entries.append(entry(exifTag, kind: 4, count: 1, value: exifAt))
            tiff.replaceSubrange(4..<8, with: bytes(tiff.count, 4))
            tiff += written(main.entries, next: main.next)
        }
        return tiff
    }
}
