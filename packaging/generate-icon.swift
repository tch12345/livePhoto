// Draws the LivePhoto Studio icon: video frames sliding into one finished portrait photo.
// Usage: swift generate-icon.swift <output folder>
//        swift generate-icon.swift --android android-companion/app/src/main/res
// Writes icon.png, 32x32.png, 128x128.png, 128x128@2x.png and icon.icns, the names Tauri expects. The iPhone app uses icon.png.
// With --android it writes the front layer of the Android icon. Its blue background is ic_launcher_background.xml.
import AppKit
import SwiftUI
import UniformTypeIdentifiers

let forAndroid = CommandLine.arguments.count == 3 && CommandLine.arguments[1] == "--android"
guard CommandLine.arguments.count == 2 || forAndroid else { fatalError("usage: generate-icon.swift [--android] <output folder>") }
let out = URL(fileURLWithPath: CommandLine.arguments.last!, isDirectory: true)
let srgb = CGColorSpace(name: CGColorSpace.sRGB)!

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(colorSpace: srgb, components: [
        CGFloat(hex >> 16 & 255) / 255, CGFloat(hex >> 8 & 255) / 255, CGFloat(hex & 255) / 255, alpha,
    ])!
}

func rounded(_ rect: CGRect, _ radius: CGFloat) -> CGPath {
    RoundedRectangle(cornerRadius: radius, style: .continuous).path(in: rect).cgPath
}

func fill(_ ctx: CGContext, _ path: CGPath, top: CGColor, bottom: CGColor) {
    let box = path.boundingBox
    ctx.saveGState()
    ctx.addPath(path)
    ctx.clip()
    let gradient = CGGradient(colorsSpace: srgb, colors: [top, bottom] as CFArray, locations: [0, 1])!
    ctx.drawLinearGradient(gradient, start: CGPoint(x: box.midX, y: box.minY),
                           end: CGPoint(x: box.midX, y: box.maxY), options: [])
    ctx.restoreGState()
}

/// All coordinates are on a 1024 grid with the origin at the top left.
/// The front layer for Android has no plate: Android shows the middle 72 of 108 units, which is where the plate would be.
func render(_ pixels: Int, androidFront: Bool = false) -> CGImage {
    let ctx = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
                        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let scale = androidFront ? CGFloat(pixels) / 108 * 72 / 824 : CGFloat(pixels) / 1024
    let margin = androidFront ? CGFloat(pixels) / 6 - 100 * scale : 0
    ctx.translateBy(x: margin, y: CGFloat(pixels) - margin)
    ctx.scaleBy(x: scale, y: -scale)
    let small = pixels <= 32

    // Base plate, on Apple's 824-point macOS icon grid.
    if !androidFront {
        let plate = rounded(CGRect(x: 100, y: 100, width: 824, height: 824), 186)
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -10 * scale), blur: 22 * scale, color: color(0x000000, 0.28))
        ctx.addPath(plate)
        ctx.setFillColor(color(0x007AFF))
        ctx.fillPath()
        ctx.restoreGState()
        fill(ctx, plate, top: color(0x47B0FF), bottom: color(0x0059DB))
        ctx.addPath(plate)
        ctx.clip()
    }

    // Earlier video frames, fading out to the left. Tiny sizes keep only one.
    let photo = small ? CGRect(x: 400, y: 212, width: 400, height: 600)
                      : CGRect(x: 430, y: 232, width: 372, height: 560)
    let radius: CGFloat = 74
    let trail: [(shift: CGFloat, inset: CGFloat, tint: UInt32)] =
        small ? [(-170, 60, 0x9CCEFF)] : [(-208, 84, 0x5CABFA), (-108, 42, 0x9CCEFF)]
    for frame in trail {
        let rect = photo.offsetBy(dx: frame.shift, dy: 0).insetBy(dx: frame.inset / 3, dy: frame.inset)
        ctx.addPath(rounded(rect, radius - frame.inset / 4))
        ctx.setFillColor(color(frame.tint))
        ctx.fillPath()
    }

    // The finished photo.
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14 * scale), blur: 44 * scale, color: color(0x002A6B, 0.45))
    ctx.addPath(rounded(photo, radius))
    ctx.setFillColor(color(0xFFFFFF))
    ctx.fillPath()
    ctx.restoreGState()

    let border: CGFloat = small ? 0 : 22
    let scene = photo.insetBy(dx: border, dy: border)
    let scenePath = rounded(scene, radius - border)
    fill(ctx, scenePath, top: color(0xFFF6DC), bottom: color(0xFFE0A0))
    ctx.saveGState()
    ctx.addPath(scenePath)
    ctx.clip()

    let sun: CGFloat = small ? 190 : 146
    let sunRect = CGRect(x: scene.midX - sun / 2, y: scene.minY + scene.height * 0.2, width: sun, height: sun)
    fill(ctx, CGPath(ellipseIn: sunRect, transform: nil), top: color(0xFFCC00), bottom: color(0xFF9F0A))

    func hill(_ left: CGFloat, _ c1: CGFloat, _ c2: CGFloat, _ right: CGFloat, _ top: UInt32, _ bottom: UInt32) {
        let y = { (f: CGFloat) in scene.minY + scene.height * f }
        let path = CGMutablePath()
        path.move(to: CGPoint(x: scene.minX, y: y(left)))
        path.addCurve(to: CGPoint(x: scene.maxX, y: y(right)),
                      control1: CGPoint(x: scene.minX + scene.width * 0.35, y: y(c1)),
                      control2: CGPoint(x: scene.minX + scene.width * 0.65, y: y(c2)))
        path.addLine(to: CGPoint(x: scene.maxX, y: scene.maxY))
        path.addLine(to: CGPoint(x: scene.minX, y: scene.maxY))
        path.closeSubpath()
        fill(ctx, path, top: color(top), bottom: color(bottom))
    }
    if !small { hill(0.70, 0.52, 0.56, 0.62, 0x7CC4FF, 0x4AA3FF) }
    hill(0.66, 0.66, 0.86, 0.74, 0x1E8BFF, 0x0059DB)
    ctx.restoreGState()
    return ctx.makeImage()!
}

func write(_ image: CGImage, _ url: URL) {
    let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else { fatalError("could not write \(url.path)") }
}

let files = FileManager.default
if forAndroid {
    let folder = out.appendingPathComponent("mipmap-xxxhdpi")
    try files.createDirectory(at: folder, withIntermediateDirectories: true)
    write(render(432, androidFront: true), folder.appendingPathComponent("ic_launcher_foreground.png"))
    print("wrote the Android icon to \(folder.path)")
    exit(0)
}
let iconset = files.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).iconset")
try files.createDirectory(at: out, withIntermediateDirectories: true)
try files.createDirectory(at: iconset, withIntermediateDirectories: true)
defer { try? files.removeItem(at: iconset) }

for points in [16, 32, 128, 256, 512] {
    write(render(points), iconset.appendingPathComponent("icon_\(points)x\(points).png"))
    write(render(points * 2), iconset.appendingPathComponent("icon_\(points)x\(points)@2x.png"))
}
for (name, pixels) in [("icon.png", 1024), ("32x32.png", 32), ("128x128.png", 128), ("128x128@2x.png", 256)] {
    write(render(pixels), out.appendingPathComponent(name))
}
let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", out.appendingPathComponent("icon.icns").path]
try iconutil.run()
iconutil.waitUntilExit()
guard iconutil.terminationStatus == 0 else { fatalError("iconutil failed") }
print("wrote icons to \(out.path)")
