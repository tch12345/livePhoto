import AVFoundation
import CoreImage
import VideoToolbox

// The Mac app compiles this file too (`crates/macos-bridge/build.rs`), so both apps read their videos the same way.
// Each app has its own `frameReadFailure`, which makes the error it shows.

/// Decodes the frames of a clip one at a time, in the order they are shown.
///
/// `AVAssetReader` decodes ahead and keeps about 19 pictures of a video: 480 MB for 4K HDR, three times that for a collage.
/// On a Mac they lie in another process (`VTDecoderXPCService`), where they are easily missed. Here the reader only
/// hands out the compressed frames, and a decoded one is given to `keep` at once, which should make it small.
final class FrameDecoder<Picture> {
    typealias Frame = (time: CMTime, picture: Picture)

    /// No H.264 or HEVC frame is stored more than 16 places away from where it is shown.
    private static var lookAhead: Int { 17 }

    private let range: CMTimeRange
    private let reader: AVAssetReader
    private let output: AVAssetReaderTrackOutput
    private let pictureSettings: [String: Any]
    private let keep: (CVPixelBuffer) throws -> Picture
    /// A video cut together with an edit list is left to `AVAssetReader`, which knows how to join the parts.
    private let readerDecodes: Bool
    private var session: VTDecompressionSession?
    private var coded: [(time: CMTime, sample: CMSampleBuffer)] = []
    private var decoded: [Frame] = []
    private var allRead = false
    /// Everything above is used on this queue only, once the decoder is made.
    private let queue = DispatchQueue(label: "frame-decoder", qos: .userInitiated)
    private var prepared: DispatchWorkItem?
    private var result: Result<Frame?, Error> = .success(nil)

    init(
        asset: AVAsset, track: AVAssetTrack, range: CMTimeRange, pictureSettings: [String: Any],
        keep: @escaping (CVPixelBuffer) throws -> Picture
    ) throws {
        self.range = range
        self.pictureSettings = pictureSettings
        self.keep = keep
        readerDecodes = track.segments.filter { !$0.isEmpty }.count > 1
        reader = try AVAssetReader(asset: asset)
        reader.timeRange = range
        output = AVAssetReaderTrackOutput(track: track, outputSettings: readerDecodes ? pictureSettings : nil)
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { throw frameReadFailure("Could not read the video track") }
        reader.add(output)
        guard reader.startReading() else { throw failure }
    }

    deinit { close() }

    func cancel() {
        // Work that has begun still needs the reader and the session.
        prepared?.wait()
        prepared = nil
        close()
    }

    private func close() {
        reader.cancelReading()
        if let session { VTDecompressionSessionInvalidate(session) }
        session = nil
    }

    private var failure: Error {
        frameReadFailure(reader.error?.localizedDescription ?? "The source could not be read completely")
    }

    /// The next frame and when it is shown, nil after the last one. A video that ends too early is an error.
    /// The one after it is prepared meanwhile, so the videos of a collage are decoded side by side.
    func next() throws -> Frame? {
        if prepared == nil { prepare() }
        prepared?.wait()
        let result = result
        prepared = nil
        guard let frame = try result.get() else { return nil }
        prepare()
        return frame
    }

    private func prepare() {
        let work = DispatchWorkItem { [self] in result = Result { try autoreleasepool { try decodeNext() } } }
        prepared = work
        queue.async(execute: work)
    }

    private func decodeNext() throws -> Frame? {
        if readerDecodes { return try nextFromReader() }
        while true {
            try readAhead()
            let first = decoded.indices.min { decoded[$0].time < decoded[$1].time }
            if let first, !coded.contains(where: { $0.time < decoded[first].time }) {
                return decoded.remove(at: first)
            }
            guard !coded.isEmpty else { return nil }
            let (time, sample) = coded.removeFirst()
            // Decoding starts at an earlier key frame. Of the frames before the clip only the last one is still on screen.
            let isShown = time < range.end
                && (time >= range.start || !(coded.contains { $0.time > time && $0.time <= range.start }
                    || decoded.contains { $0.time > time && $0.time <= range.start }))
            try autoreleasepool {
                if let picture = try decode(sample, isShown: isShown) { decoded.append((time, picture)) }
            }
        }
    }

    private func readAhead() throws {
        while !allRead, coded.count < Self.lookAhead {
            guard let sample = output.copyNextSampleBuffer() else {
                // nil means "finished" or "failed"; only the status tells them apart.
                guard reader.status == .completed else { throw failure }
                allRead = true
                return
            }
            // When the frame is shown. Its stored time can be later, because of an edit list.
            let time = CMSampleBufferGetOutputPresentationTimeStamp(sample)
            if CMSampleBufferGetNumSamples(sample) > 0, time.isNumeric { coded.append((time, sample)) }
        }
    }

    private func nextFromReader() throws -> Frame? {
        while let sample = output.copyNextSampleBuffer() {
            guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
            return (CMSampleBufferGetOutputPresentationTimeStamp(sample), try autoreleasepool { try keep(buffer) })
        }
        guard reader.status == .completed else { throw failure }
        return nil
    }

    private func decode(_ sample: CMSampleBuffer, isShown: Bool) throws -> Picture? {
        guard let format = CMSampleBufferGetFormatDescription(sample) else { throw failure }
        let session = try session(for: format)
        var picture: Result<Picture, Error>?
        var problem: OSStatus = noErr
        // Without the asynchronous flag the handler is called before this returns.
        let status = VTDecompressionSessionDecodeFrame(
            session, sampleBuffer: sample, flags: isShown ? [] : ._DoNotOutputFrame, infoFlagsOut: nil
        ) { [keep] status, _, buffer, _, _ in
            problem = status
            if isShown, let buffer { picture = Result { try keep(buffer) } }
        }
        guard isShown else { return nil }
        guard status == noErr, problem == noErr, let picture else {
            throw frameReadFailure("A frame could not be decoded (\(status == noErr ? problem : status))")
        }
        return try picture.get()
    }

    private func session(for format: CMFormatDescription) throws -> VTDecompressionSession {
        if let session {
            if VTDecompressionSessionCanAcceptFormatDescription(session, formatDescription: format) { return session }
            VTDecompressionSessionInvalidate(session)
        }
        var made: VTDecompressionSession?
        let status = VTDecompressionSessionCreate(
            allocator: nil, formatDescription: format, decoderSpecification: nil,
            imageBufferAttributes: pictureSettings as CFDictionary, outputCallback: nil, decompressionSessionOut: &made
        )
        guard status == noErr, let made else { throw frameReadFailure("The video cannot be decoded (\(status))") }
        session = made
        return made
    }
}

/// How a frame is made small as soon as it is decoded: drawn once, where and as large as the finished movie shows it.
struct FrameDrawing {
    let context: CIContext
    let size: CGSize
    let draw: (CIImage) -> CIImage

    /// Core Image's own working format, so nothing is lost before the picture is written.
    private static let space = CGColorSpace(name: CGColorSpace.extendedLinearSRGB)!

    fileprivate func drawn(_ image: CIImage, from pool: CVPixelBufferPool) throws -> CIImage {
        var buffer: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer)
        guard let buffer else { throw frameReadFailure("Could not create a video frame") }
        context.render(draw(image), to: buffer, bounds: CGRect(origin: .zero, size: size), colorSpace: Self.space)
        return CIImage(cvPixelBuffer: buffer, options: [.colorSpace: Self.space])
    }

    fileprivate func pool() throws -> CVPixelBufferPool {
        var pool: CVPixelBufferPool?
        CVPixelBufferPoolCreate(nil, nil, [
            kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_64RGBAHalf,
            kCVPixelBufferWidthKey: Int(size.width),
            kCVPixelBufferHeightKey: Int(size.height),
            kCVPixelBufferIOSurfacePropertiesKey: [:] as [String: Any],
        ] as CFDictionary, &pool)
        guard let pool else { throw frameReadFailure("Could not create a video frame") }
        return pool
    }
}

/// Hands out the picture on screen at a moment. Moments must not go back.
final class FrameSource {
    /// One video, the part of it that is used, and how a decoded frame becomes an upright picture.
    struct Clip {
        let asset: AVAsset
        let track: AVAssetTrack
        let range: CMTimeRange
        let isHDR: Bool
        /// 2 reads half of the width and height.
        let divider: Int
        let picture: (CVPixelBuffer) -> CIImage
        /// Set when repeated frames are left out: the new time of a frame, nil for one that is left out.
        var newTime: ((Double) -> Double?)?
        /// nil keeps the frames as large as they were read.
        var drawing: FrameDrawing?
    }

    /// Another order than that of the video: the moment in the clip and the moment at which it is shown.
    typealias Plan = [(source: Double, shown: Double)]

    private struct Frame {
        let time: Double
        let image: CIImage
    }

    private let clip: Clip
    private let pool: CVPixelBufferPool?
    private let plan: Plan?
    private var decoder: FrameDecoder<CIImage>?
    private var nextPlanned = 0
    private var ready: [Frame] = []
    private var current: Frame
    private var upcoming: Frame?
    /// The latest moment of the clip that was read.
    private(set) var lastRead = 0.0

    init(_ clip: Clip, plan: Plan? = nil) throws {
        self.clip = clip
        self.plan = plan
        pool = try clip.drawing?.pool()
        current = Frame(time: 0, image: CIImage.empty())
        if plan == nil { decoder = try open(clip.range) }
        guard let first = try read() else { throw frameReadFailure("The source could not be read completely") }
        current = first
        upcoming = try read()
    }

    private func open(_ range: CMTimeRange) throws -> FrameDecoder<CIImage> {
        let format = Self.format(isHDR: clip.isHDR, isDrawn: clip.drawing != nil)
        var settings: [String: Any] = [
            kCVPixelBufferPixelFormatTypeKey as String: Int(format),
            kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
        ]
        if clip.divider > 1 {
            settings[kCVPixelBufferWidthKey as String] = Int(clip.track.naturalSize.width) / clip.divider / 2 * 2
            settings[kCVPixelBufferHeightKey as String] = Int(clip.track.naturalSize.height) / clip.divider / 2 * 2
        }
        let (clip, pool) = (clip, pool)
        return try FrameDecoder(asset: clip.asset, track: clip.track, range: range, pictureSettings: settings) { buffer in
            let image = clip.picture(buffer)
            guard let drawing = clip.drawing, let pool else { return image }
            return try drawing.drawn(image, from: pool)
        }
    }

    /// A drawn frame is let go at once, so it can stay in the decoder's own format. One that is kept needs a copy, or it
    /// would take a picture away from the decoder.
    private static func format(isHDR: Bool, isDrawn: Bool) -> OSType {
        guard isDrawn else { return isHDR ? kCVPixelFormatType_420YpCbCr10BiPlanarFullRange : kCVPixelFormatType_32BGRA }
        guard isHDR else { return kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange }
        // Packed, a 4K frame takes 17 MB instead of 25 MB.
        let packed = kCVPixelFormatType_Lossless_420YpCbCr10PackedBiPlanarVideoRange
        return CVIsCompressedPixelFormatAvailable(packed) ? packed : kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange
    }

    private func seconds(_ time: CMTime) -> Double { max(0, CMTimeSubtract(time, clip.range.start).seconds) }

    private func read() throws -> Frame? {
        if let plan { return try readPlanned(plan) }
        while let (time, image) = try decoder?.next() {
            let moment = seconds(time)
            lastRead = max(lastRead, moment)
            guard let newTime = clip.newTime else { return Frame(time: moment, image: image) }
            if let shown = newTime(moment) { return Frame(time: shown, image: image) }
        }
        return nil
    }

    /// A video can only be read forwards, so a few frames are read at a time and no more are kept.
    private func readPlanned(_ plan: Plan) throws -> Frame? {
        guard nextPlanned < plan.count else { return nil }
        let wanted = plan[nextPlanned]
        if found(wanted.source) == nil { try load(plan) }
        guard let image = found(wanted.source) else { throw frameReadFailure("The source could not be read completely") }
        nextPlanned += 1
        return Frame(time: wanted.shown, image: image)
    }

    /// The nearest one counts: a read can also return the end of the frame before the wanted ones.
    private func found(_ moment: Double) -> CIImage? {
        guard let nearest = ready.min(by: { abs($0.time - moment) < abs($1.time - moment) }),
              abs(nearest.time - moment) < 0.001 else { return nil }
        return nearest.image
    }

    private func load(_ plan: Plan) throws {
        ready = []
        // Drawn frames are small. A 4K frame that keeps its size takes 25 MB or more.
        let size = clip.track.naturalSize
        let isLarge = clip.drawing == nil && size.width * size.height / Double(clip.divider * clip.divider) > 3_000_000
        let moments = plan[nextPlanned..<min(nextPlanned + (isLarge ? 3 : 8), plan.count)].map(\.source)
        func time(_ seconds: Double) -> CMTime {
            CMTimeAdd(clip.range.start, CMTime(seconds: seconds, preferredTimescale: 60000))
        }
        let part = try open(CMTimeRange(
            start: CMTimeMaximum(.zero, time(moments.min()! - 0.002)), end: time(moments.max()! + 0.002)
        ))
        while let (time, image) = try part.next() { ready.append(Frame(time: seconds(time), image: image)) }
    }

    /// `blended` mixes the two frames around the moment.
    func picture(at time: Double, blended: Bool) throws -> CIImage {
        while let next = upcoming, next.time <= time + 0.001 {
            current = next
            upcoming = try read()
        }
        guard blended, let next = upcoming, next.time > current.time else { return current.image }
        let mix = max(0, min(1, (time - current.time) / (next.time - current.time)))
        guard mix > 0.02 else { return current.image }
        let blend = CIFilter(name: "CIDissolveTransition", parameters: [
            kCIInputImageKey: current.image, kCIInputTargetImageKey: next.image, kCIInputTimeKey: mix,
        ])
        return blend?.outputImage?.cropped(to: current.image.extent) ?? current.image
    }

    /// Reads to the end, which throws when a part of the video is missing.
    func finish() throws {
        while upcoming != nil { upcoming = try read() }
    }

    func cancel() { decoder?.cancel() }
}
