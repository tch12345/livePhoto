import SwiftUI
import UIKit

/// Tactile 2D (X / Y) Live Photo animation control pad.
///
/// - **X-axis**: Cover frame landing position inside the clip (`0%` → `100%`), with the right
///   FRC lead-in safe region (`>= 14 frames`) shaded green.
/// - **Y-axis**: Live animation duration (`minDuration` → `maxDuration`), with the `1.5–3.0s`
///   Lock Screen golden band shaded green.
///
/// The intersection of both bands highlights the exact green Lock Screen PASS target zone so
/// users can drag one handle directly into the safe zone without juggling separate sliders.
struct LiveAnimationXYPad: View {
    let durationSec: Double
    let minDurationSec: Double
    let maxDurationSec: Double
    let keyframeOffsetSec: Double
    let fps: Double
    let onDragChanged: (Double, Double) -> Void
    let onApplyPreset: (Double, Double) -> Void

    @State private var wasInPassZone = false

    private var safeMinDur: Double { max(0.5, minDurationSec) }
    private var safeMaxDur: Double { max(safeMinDur + 0.1, min(3.5, maxDurationSec)) }

    private var xRatio: Double {
        guard durationSec > 0.01 else { return 0.75 }
        return min(1.0, max(0.0, keyframeOffsetSec / durationSec))
    }

    private var yRatio: Double {
        let span = safeMaxDur - safeMinDur
        guard span > 0.01 else { return 0.5 }
        return min(1.0, max(0.0, (durationSec - safeMinDur) / span))
    }

    private var minSafeLeadinSec: Double {
        14.0 / max(1.0, fps)
    }

    private var isInPassZone: Bool {
        durationSec >= WallpaperReadiness.idealMinDuration
            && durationSec <= WallpaperReadiness.idealMaxDuration
            && keyframeOffsetSec >= minSafeLeadinSec - 0.02
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Label(L10n.tr("xypad.title"), systemImage: "square.grid.2x2.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
                Spacer(minLength: 4)
                Text(
                    L10n.tr(
                        "xypad.readout",
                        Int((xRatio * 100.0).rounded()),
                        durationSec
                    )
                )
                .font(.caption.monospacedDigit().weight(.semibold))
                .foregroundStyle(isInPassZone ? Color.green : Color.orange)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background((isInPassZone ? Color.green : Color.orange).opacity(0.14))
                .clipShape(Capsule())
            }

            GeometryReader { geo in
                let w = max(1, geo.size.width)
                let h = max(1, geo.size.height)
                let pad: CGFloat = 14
                let innerW = max(1, w - pad * 2)
                let innerH = max(1, h - pad * 2)

                let handleX = pad + CGFloat(xRatio) * innerW
                // Y grows upward (shorter duration at bottom, longer duration at top)
                let handleY = pad + CGFloat(1.0 - yRatio) * innerH

                let goldenLowRatio = min(1.0, max(0.0, (1.5 - safeMinDur) / (safeMaxDur - safeMinDur)))
                let goldenHighRatio = min(1.0, max(0.0, (3.0 - safeMinDur) / (safeMaxDur - safeMinDur)))
                let safeXRatio = min(0.85, max(0.15, minSafeLeadinSec / max(1.5, durationSec)))

                let passRectX = pad + CGFloat(safeXRatio) * innerW
                let passRectW = max(12, innerW * CGFloat(1.0 - safeXRatio))
                let passRectTop = pad + CGFloat(1.0 - goldenHighRatio) * innerH
                let passRectBottom = pad + CGFloat(1.0 - goldenLowRatio) * innerH
                let passRectH = max(12, passRectBottom - passRectTop)

                ZStack(alignment: .topLeading) {
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(Color(uiColor: .tertiarySystemGroupedBackground))

                    // Subtle 4x4 reference grid
                    Path { path in
                        for step in 1..<4 {
                            let gx = pad + innerW * CGFloat(step) / 4.0
                            path.move(to: CGPoint(x: gx, y: pad))
                            path.addLine(to: CGPoint(x: gx, y: pad + innerH))
                            let gy = pad + innerH * CGFloat(step) / 4.0
                            path.move(to: CGPoint(x: pad, y: gy))
                            path.addLine(to: CGPoint(x: pad + innerW, y: gy))
                        }
                    }
                    .stroke(Color.primary.opacity(0.07), lineWidth: 1)

                    // Highlighted green PASS zone (1.5-3.0s duration x >=14-frame FRC lead-in)
                    if safeMaxDur >= 1.5 {
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Color.green.opacity(0.14))
                            .overlay(
                                RoundedRectangle(cornerRadius: 10, style: .continuous)
                                    .stroke(Color.green.opacity(0.45), style: StrokeStyle(lineWidth: 1.2, dash: [4, 3]))
                            )
                            .frame(width: passRectW, height: passRectH)
                            .offset(x: passRectX, y: passRectTop)

                        Text(L10n.tr("xypad.passZone"))
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(Color.green.opacity(0.9))
                            .offset(x: passRectX + 8, y: passRectTop + 6)
                    }

                    // Subtle motion settle curve preview leading into handle
                    Path { path in
                        let startPt = CGPoint(x: pad, y: pad + innerH * 0.88)
                        let ctrl1 = CGPoint(x: pad + (handleX - pad) * 0.45, y: pad + innerH * 0.85)
                        let ctrl2 = CGPoint(x: pad + (handleX - pad) * 0.78, y: handleY)
                        let endPt = CGPoint(x: handleX, y: handleY)
                        path.move(to: startPt)
                        path.addCurve(to: endPt, control1: ctrl1, control2: ctrl2)
                    }
                    .stroke(
                        (isInPassZone ? Color.green : Color.orange).opacity(0.55),
                        style: StrokeStyle(lineWidth: 2, lineCap: .round)
                    )

                    // Active crosshairs
                    Path { path in
                        path.move(to: CGPoint(x: handleX, y: pad))
                        path.addLine(to: CGPoint(x: handleX, y: pad + innerH))
                        path.move(to: CGPoint(x: pad, y: handleY))
                        path.addLine(to: CGPoint(x: pad + innerW, y: handleY))
                    }
                    .stroke(Color.accentColor.opacity(0.32), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

                    // Axis corner hints
                    Text(L10n.tr("xypad.axisY"))
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .offset(x: 10, y: 8)

                    Text(L10n.tr("xypad.axisX"))
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .frame(width: w - 20, alignment: .trailing)
                        .offset(x: 10, y: h - 22)

                    // Draggable handle puck
                    Circle()
                        .fill(isInPassZone ? Color.green : Color.orange)
                        .frame(width: 24, height: 24)
                        .overlay(
                            Circle()
                                .stroke(Color.white, lineWidth: 2.5)
                        )
                        .shadow(color: Color.black.opacity(0.25), radius: 4, y: 2)
                        .position(x: handleX, y: handleY)
                }
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { value in
                            let nx = min(1.0, max(0.0, Double((value.location.x - pad) / innerW)))
                            let ny = min(1.0, max(0.0, 1.0 - Double((value.location.y - pad) / innerH)))
                            let nextDur = safeMinDur + ny * (safeMaxDur - safeMinDur)
                            let nextOffset = nx * nextDur
                            onDragChanged(nextDur, nextOffset)

                            let nowPass = nextDur >= WallpaperReadiness.idealMinDuration
                                && nextDur <= WallpaperReadiness.idealMaxDuration
                                && nextOffset >= minSafeLeadinSec - 0.02
                            if nowPass && !wasInPassZone {
                                let haptics = UIImpactFeedbackGenerator(style: .light)
                                haptics.impactOccurred()
                            }
                            wasInPassZone = nowPass
                        }
                )
            }
            .frame(height: 158)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(L10n.tr("xypad.a11y"))

            // One-tap animation rhythm presets
            HStack(spacing: 8) {
                presetButton(title: L10n.tr("xypad.preset.snappy"), targetDur: 1.8, coverRatio: 0.72)
                presetButton(title: L10n.tr("xypad.preset.balanced"), targetDur: 2.5, coverRatio: 0.75)
                presetButton(title: L10n.tr("xypad.preset.cinema"), targetDur: 3.0, coverRatio: 0.80)
            }
        }
    }

    private func presetButton(title: String, targetDur: Double, coverRatio: Double) -> some View {
        let clampedDur = min(safeMaxDur, max(safeMinDur, targetDur))
        let isSelected = abs(durationSec - clampedDur) < 0.12 && abs(xRatio - coverRatio) < 0.08
        return Button {
            let haptics = UIImpactFeedbackGenerator(style: .light)
            haptics.impactOccurred()
            onApplyPreset(clampedDur, clampedDur * coverRatio)
        } label: {
            Text(title)
                .font(.caption.weight(.semibold))
                .frame(maxWidth: .infinity)
                .frame(minHeight: 34)
        }
        .buttonStyle(.bordered)
        .tint(isSelected ? .green : .secondary)
    }
}
