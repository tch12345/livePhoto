// Writes a 3 s HDR test clip (1080x1920, 30 fps, HEVC with 10 bits, HLG) of moving colour bars.
// Usage: swift make-hdr-clip.swift <output.mov>
import AVFoundation

let url = URL(fileURLWithPath: CommandLine.arguments[1])
try? FileManager.default.removeItem(at: url)
let (width, height, fps) = (1080, 1920, 30)
let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
    AVVideoCodecKey: AVVideoCodecType.hevc, AVVideoWidthKey: width, AVVideoHeightKey: height,
    AVVideoColorPropertiesKey: [
        AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_2020,
        AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_2100_HLG,
        AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_2020,
    ],
    AVVideoCompressionPropertiesKey: [AVVideoProfileLevelKey: "HEVC_Main10_AutoLevel"],
])
let format = kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange
let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
    kCVPixelBufferPixelFormatTypeKey as String: format,
    kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height,
])
writer.add(input)
guard writer.startWriting() else { fatalError("start failed: \(String(describing: writer.error))") }
writer.startSession(atSourceTime: .zero)
// Luma, Cb and Cr of the bars, 10 bits: greys up to 75% (white paper in HLG), then muted colours.
let bars: [(UInt16, UInt16, UInt16)] = [(250, 512, 512), (430, 512, 512), (580, 512, 512), (721, 512, 512), (450, 430, 640), (500, 600, 440), (420, 640, 470)]
for frame in 0..<fps * 3 {
    while !input.isReadyForMoreMediaData { usleep(1000) }
    var made: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &made)
    let buffer = made!
    CVPixelBufferLockBaseAddress(buffer, [])
    for plane in 0...1 {
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, plane)!
        let (rows, stride) = (CVPixelBufferGetHeightOfPlane(buffer, plane), CVPixelBufferGetBytesPerRowOfPlane(buffer, plane))
        for y in 0..<rows {
            let line = (base + y * stride).assumingMemoryBound(to: UInt16.self)
            let bar = bars[((y << plane) + frame * 8) / 275 % bars.count]
            for x in 0..<width { line[x] = (plane == 0 ? bar.0 : x % 2 == 0 ? bar.1 : bar.2) << 6 }
        }
    }
    CVPixelBufferUnlockBaseAddress(buffer, [])
    guard adaptor.append(buffer, withPresentationTime: CMTime(value: Int64(frame), timescale: Int32(fps))) else { fatalError("append failed") }
}
input.markAsFinished()
let done = DispatchSemaphore(value: 0)
writer.finishWriting { done.signal() }
done.wait()
guard writer.status == .completed else { fatalError("write failed: \(String(describing: writer.error))") }
print("wrote \(url.path)")
