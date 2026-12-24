#!/usr/bin/env swift
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

// Generates a crisp macOS squircle app icon for LivePhoto Studio using pure CoreGraphics + ImageIO:
// Deep obsidian-slate glass squircle with luminous amber-gold Apple Live Photo concentric rings.

let fileManager = FileManager.default
let scriptURL = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let repoRoot = scriptURL.deletingLastPathComponent().deletingLastPathComponent()
let iconsDir = repoRoot.appendingPathComponent("src-tauri/icons", isDirectory: true)
let iconsetDir = iconsDir.appendingPathComponent("AppIcon.iconset", isDirectory: true)

try fileManager.createDirectory(at: iconsDir, withIntermediateDirectories: true)
if fileManager.fileExists(atPath: iconsetDir.path) {
    try fileManager.removeItem(at: iconsetDir)
}
try fileManager.createDirectory(at: iconsetDir, withIntermediateDirectories: true)

func renderIconImage(size: Int) throws -> CGImage {
    let dim = CGFloat(size)
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let bitmapInfo = CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue)

    guard let ctx = CGContext(
        data: nil,
        width: size,
        height: size,
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: colorSpace,
        bitmapInfo: bitmapInfo.rawValue
    ) else {
        throw NSError(domain: "IconGen", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to create CGContext"])
    }

    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.interpolationQuality = .high

    // Standard macOS squircle inset (~9.8% margin for Big Sur / Sonoma / Sequoia grid)
    let inset = dim * 0.09765625
    let cardRect = CGRect(x: inset, y: inset, width: dim - inset * 2, height: dim - inset * 2)
    let cornerRadius = cardRect.width * 0.225
    let cardPath = CGPath(roundedRect: cardRect, cornerWidth: cornerRadius, cornerHeight: cornerRadius, transform: nil)

    // Soft ambient shadow beneath squircle
    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -dim * 0.018),
        blur: dim * 0.042,
        color: CGColor(colorSpace: colorSpace, components: [0.0, 0.0, 0.0, 0.42])!
    )
    ctx.addPath(cardPath)
    ctx.setFillColor(CGColor(colorSpace: colorSpace, components: [0.07, 0.08, 0.12, 1.0])!)
    ctx.fillPath()
    ctx.restoreGState()

    // Clip to squircle for layered glass background
    ctx.saveGState()
    ctx.addPath(cardPath)
    ctx.clip()

    // Deep slate-obsidian vertical gradient
    let bgColors = [
        CGColor(colorSpace: colorSpace, components: [0.13, 0.15, 0.22, 1.0])!,
        CGColor(colorSpace: colorSpace, components: [0.08, 0.09, 0.14, 1.0])!,
        CGColor(colorSpace: colorSpace, components: [0.05, 0.06, 0.09, 1.0])!,
    ] as CFArray
    if let bgGrad = CGGradient(colorsSpace: colorSpace, colors: bgColors, locations: [0.0, 0.55, 1.0]) {
        ctx.drawLinearGradient(
            bgGrad,
            start: CGPoint(x: dim * 0.5, y: cardRect.maxY),
            end: CGPoint(x: dim * 0.5, y: cardRect.minY),
            options: []
        )
    }

    // Warm golden ambient radial glow behind concentric rings
    let center = CGPoint(x: dim * 0.5, y: dim * 0.5)
    let glowColors = [
        CGColor(colorSpace: colorSpace, components: [1.0, 0.72, 0.18, 0.28])!,
        CGColor(colorSpace: colorSpace, components: [0.96, 0.58, 0.12, 0.08])!,
        CGColor(colorSpace: colorSpace, components: [0.96, 0.58, 0.12, 0.0])!,
    ] as CFArray
    if let glowGrad = CGGradient(colorsSpace: colorSpace, colors: glowColors, locations: [0.0, 0.48, 1.0]) {
        ctx.drawRadialGradient(
            glowGrad,
            startCenter: center,
            startRadius: 0,
            endCenter: center,
            endRadius: cardRect.width * 0.52,
            options: []
        )
    }

    // Subtle top liquid-glass specular sheen
    let sheenRect = CGRect(
        x: cardRect.minX - cardRect.width * 0.1,
        y: cardRect.midY + cardRect.height * 0.04,
        width: cardRect.width * 1.2,
        height: cardRect.height * 0.6
    )
    let sheenColors = [
        CGColor(colorSpace: colorSpace, components: [1.0, 1.0, 1.0, 0.11])!,
        CGColor(colorSpace: colorSpace, components: [1.0, 1.0, 1.0, 0.0])!,
    ] as CFArray
    if let sheenGrad = CGGradient(colorsSpace: colorSpace, colors: sheenColors, locations: [0.0, 1.0]) {
        ctx.saveGState()
        ctx.addEllipse(in: sheenRect)
        ctx.clip()
        ctx.drawLinearGradient(
            sheenGrad,
            start: CGPoint(x: dim * 0.5, y: cardRect.maxY),
            end: CGPoint(x: dim * 0.5, y: cardRect.midY),
            options: []
        )
        ctx.restoreGState()
    }

    // Apple Live Photo concentric rings motif in luminous amber-gold
    let goldBright = CGColor(colorSpace: colorSpace, components: [1.0, 0.85, 0.38, 1.0])!
    let goldCore = CGColor(colorSpace: colorSpace, components: [0.98, 0.71, 0.16, 1.0])!
    let goldDeep = CGColor(colorSpace: colorSpace, components: [0.94, 0.54, 0.08, 1.0])!

    func strokeWithGold(_ path: CGPath, lineWidth: CGFloat, alpha: CGFloat = 1.0) {
        ctx.saveGState()
        ctx.setAlpha(alpha)
        ctx.setShadow(
            offset: .zero,
            blur: dim * 0.018,
            color: CGColor(colorSpace: colorSpace, components: [1.0, 0.72, 0.18, 0.45])!
        )
        ctx.addPath(path)
        ctx.setLineWidth(lineWidth)
        ctx.setLineCap(.round)
        ctx.replacePathWithStrokedPath()
        ctx.clip()
        let ringColors = [goldBright, goldCore, goldDeep] as CFArray
        if let grad = CGGradient(colorsSpace: colorSpace, colors: ringColors, locations: [0.0, 0.52, 1.0]) {
            ctx.drawLinearGradient(
                grad,
                start: CGPoint(x: dim * 0.3, y: dim * 0.8),
                end: CGPoint(x: dim * 0.7, y: dim * 0.2),
                options: []
            )
        }
        ctx.restoreGState()
    }

    // 1. Outer dashed ring (24 crisp rounded dashes)
    let outerRadius = cardRect.width * 0.335
    let outerLineWidth = max(1.0, cardRect.width * 0.030)
    let dashCount = 24
    let step = (2.0 * CGFloat.pi) / CGFloat(dashCount)
    let dashArc = step * 0.44
    let cleanOuterPath = CGMutablePath()
    for i in 0..<dashCount {
        let startAngle = CGFloat(i) * step - dashArc * 0.5
        let endAngle = startAngle + dashArc
        let sub = CGMutablePath()
        sub.addArc(center: center, radius: outerRadius, startAngle: startAngle, endAngle: endAngle, clockwise: false)
        cleanOuterPath.addPath(sub)
    }
    strokeWithGold(cleanOuterPath, lineWidth: outerLineWidth, alpha: 0.92)

    // 2. Middle solid ring
    let midRadius = cardRect.width * 0.228
    let midLineWidth = max(1.2, cardRect.width * 0.036)
    let midPath = CGMutablePath()
    midPath.addEllipse(in: CGRect(x: center.x - midRadius, y: center.y - midRadius, width: midRadius * 2, height: midRadius * 2))
    strokeWithGold(midPath, lineWidth: midLineWidth, alpha: 1.0)

    // 3. Inner solid ring
    let innerRadius = cardRect.width * 0.132
    let innerLineWidth = max(1.0, cardRect.width * 0.028)
    let innerPath = CGMutablePath()
    innerPath.addEllipse(in: CGRect(x: center.x - innerRadius, y: center.y - innerRadius, width: innerRadius * 2, height: innerRadius * 2))
    strokeWithGold(innerPath, lineWidth: innerLineWidth, alpha: 0.95)

    // 4. Center radiant core
    let dotRadius = cardRect.width * 0.056
    let dotRect = CGRect(x: center.x - dotRadius, y: center.y - dotRadius, width: dotRadius * 2, height: dotRadius * 2)
    ctx.saveGState()
    ctx.setShadow(
        offset: .zero,
        blur: dim * 0.022,
        color: CGColor(colorSpace: colorSpace, components: [1.0, 0.80, 0.25, 0.65])!
    )
    ctx.addEllipse(in: dotRect)
    ctx.clip()
    let dotColors = [
        CGColor(colorSpace: colorSpace, components: [1.0, 0.95, 0.72, 1.0])!,
        goldBright,
        goldCore,
    ] as CFArray
    if let dotGrad = CGGradient(colorsSpace: colorSpace, colors: dotColors, locations: [0.0, 0.45, 1.0]) {
        ctx.drawRadialGradient(
            dotGrad,
            startCenter: CGPoint(x: center.x - dotRadius * 0.2, y: center.y + dotRadius * 0.2),
            startRadius: 0,
            endCenter: center,
            endRadius: dotRadius,
            options: []
        )
    }
    ctx.restoreGState()

    // Hairline glass border around squircle
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(cardPath)
    ctx.setStrokeColor(CGColor(colorSpace: colorSpace, components: [1.0, 1.0, 1.0, 0.16])!)
    ctx.setLineWidth(max(1.0, dim * 0.0025))
    ctx.strokePath()
    ctx.restoreGState()

    guard let cgImage = ctx.makeImage() else {
        throw NSError(domain: "IconGen", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to snapshot CGImage"])
    }
    return cgImage
}

func writePNG(_ image: CGImage, to url: URL) throws {
    guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
        throw NSError(domain: "IconGen", code: 3, userInfo: [NSLocalizedDescriptionKey: "Failed to create PNG destination"])
    }
    CGImageDestinationAddImage(dest, image, nil)
    if !CGImageDestinationFinalize(dest) {
        throw NSError(domain: "IconGen", code: 4, userInfo: [NSLocalizedDescriptionKey: "Failed to finalize PNG"])
    }
}

let iconsetEntries: [(String, Int)] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
]

var renderedBySize: [Int: CGImage] = [:]
for px in Set(iconsetEntries.map { $0.1 }) {
    renderedBySize[px] = try renderIconImage(size: px)
}

for (name, px) in iconsetEntries {
    try writePNG(renderedBySize[px]!, to: iconsetDir.appendingPathComponent(name))
}

// Emit Tauri icons
try writePNG(renderedBySize[1024]!, to: iconsDir.appendingPathComponent("icon.png"))
try writePNG(renderedBySize[32]!, to: iconsDir.appendingPathComponent("32x32.png"))
try writePNG(renderedBySize[128]!, to: iconsDir.appendingPathComponent("128x128.png"))
try writePNG(renderedBySize[256]!, to: iconsDir.appendingPathComponent("128x128@2x.png"))

// Pack .iconset into .icns via macOS iconutil
let icnsURL = iconsDir.appendingPathComponent("icon.icns")
let proc = Process()
proc.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
proc.arguments = ["-c", "icns", iconsetDir.path, "-o", icnsURL.path]
try proc.run()
proc.waitUntilExit()

if proc.terminationStatus != 0 {
    fputs("iconutil failed with status \(proc.terminationStatus)\n", stderr)
    exit(proc.terminationStatus)
}

try fileManager.removeItem(at: iconsetDir)
print("Generated LivePhoto Studio icons at \(iconsDir.path)")
