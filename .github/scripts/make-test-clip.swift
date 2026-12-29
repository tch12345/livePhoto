// Writes a 3.5 s, 1080x1920, 30 fps H.264 clip with AAC audio for the end-to-end conversion test.
// Usage: swift make-test-clip.swift <output.mov> [repeat every n-th frame | ntsc | heavy]
import AVFoundation
import CoreVideo

guard (2...3).contains(CommandLine.arguments.count) else { fatalError("usage: make-test-clip.swift <output.mov> [n]") }
// With n, every n-th frame shows the picture before it again, like a video stored at a higher frame rate.
let repeatEvery = CommandLine.arguments.count == 3 ? Int(CommandLine.arguments[2]) ?? 0 : 0
let url = URL(fileURLWithPath: CommandLine.arguments[1])
// "heavy" gives 1440x1920 with strong noise at 60 Mbit/s, more than iOS can use for the Lock Screen.
let heavy = CommandLine.arguments.last == "heavy"
let (width, height, fps, frames) = (heavy ? 1440 : 1080, 1920, 30, 105)
// "ntsc" gives 29.97 fps, whose frame times do not fit a clock of 600 units a second.
let ntsc = CommandLine.arguments.last == "ntsc"
func frameTime(_ frame: Int) -> CMTime {
    ntsc ? CMTime(value: Int64(frame * 1001), timescale: 30_000) : CMTime(value: Int64(frame), timescale: Int32(fps))
}
try? FileManager.default.removeItem(at: url)

let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
// Index first, so a file cut short still opens and then fails partway through.
writer.shouldOptimizeForNetworkUse = true
var settings: [String: Any] = [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height]
if heavy { settings[AVVideoCompressionPropertiesKey] = [AVVideoAverageBitRateKey: 60_000_000] }
let input = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
if ntsc { input.mediaTimeScale = 30_000 }
let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
    kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height,
])
writer.add(input)
let audio = AVAssetWriterInput(mediaType: .audio, outputSettings: [
    AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 44_100, AVNumberOfChannelsKey: 1,
])
writer.add(audio)
let pcm = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 44_100, channels: 1, interleaved: true)!

/// One video frame's worth (1470 samples) of a quiet 440 Hz tone.
func tone(_ frame: Int) -> CMSampleBuffer {
    let count = 44_100 / fps
    let samples = (0..<count).map { Int16(2000 * sin(Double(frame * count + $0) * 2 * .pi * 440 / 44_100)) }
    var block: CMBlockBuffer?
    CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: count * 2, blockAllocator: nil,
                                       customBlockSource: nil, offsetToData: 0, dataLength: count * 2,
                                       flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block)
    CMBlockBufferReplaceDataBytes(with: samples, blockBuffer: block!, offsetIntoDestination: 0, dataLength: count * 2)
    var sample: CMSampleBuffer?
    CMAudioSampleBufferCreateReadyWithPacketDescriptions(
        allocator: nil, dataBuffer: block!, formatDescription: pcm.formatDescription, sampleCount: count,
        presentationTimeStamp: CMTime(value: Int64(frame * count), timescale: 44_100),
        packetDescriptions: nil, sampleBufferOut: &sample)
    return sample!
}
guard writer.startWriting() else { fatalError("start failed: \(String(describing: writer.error))") }
writer.startSession(atSourceTime: .zero)

func picture(_ frame: Int) -> CVPixelBuffer {
    var buffer: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &buffer)
    let pixels = buffer!
    CVPixelBufferLockBaseAddress(pixels, [])
    defer { CVPixelBufferUnlockBaseAddress(pixels, []) }
    // Noise over a changing grey level: every frame is distinct and the file is a realistic size.
    let bytes = CVPixelBufferGetBaseAddress(pixels)!.assumingMemoryBound(to: UInt32.self)
    var seed = UInt32(frame + 1)
    var grey: UInt32 = 0
    for i in 0..<(CVPixelBufferGetDataSize(pixels) / 4) {
        if i % (heavy ? 2 : 16) == 0 {
            seed = seed &* 1_664_525 &+ 1_013_904_223
            grey = 0xFF00_0000 | (UInt32(40 + frame) + (seed >> (heavy ? 25 : 27))) * 0x0001_0101
        }
        bytes[i] = grey
    }
    return pixels
}

// Each input asks for data at its own pace; waiting for both at once can stall the writer.
var (videoFrame, audioFrame) = (0, 0)
let deadline = Date().addingTimeInterval(60)
while videoFrame < frames || audioFrame < frames {
    guard writer.status == .writing, Date() < deadline else {
        fatalError("writer stopped: \(String(describing: writer.error))")
    }
    if videoFrame < frames, input.isReadyForMoreMediaData {
        let time = frameTime(videoFrame)
        guard adaptor.append(picture(repeatEvery > 1 && videoFrame % repeatEvery == repeatEvery - 1 ? videoFrame - 1 : videoFrame), withPresentationTime: time) else { continue }
        videoFrame += 1
        if videoFrame == frames { input.markAsFinished() }
    } else if audioFrame < frames, audio.isReadyForMoreMediaData {
        guard audio.append(tone(audioFrame)) else { continue }
        audioFrame += 1
        if audioFrame == frames { audio.markAsFinished() }
    } else {
        usleep(1000)
    }
}
writer.endSession(atSourceTime: frameTime(frames))
let done = DispatchSemaphore(value: 0)
writer.finishWriting { done.signal() }
done.wait()
guard writer.status == .completed else { fatalError("finish failed: \(String(describing: writer.error))") }
print("wrote \(url.path)")
