import SwiftUI
import UIKit

/// Trims the clip: two handles, the bar between them, and 0.1 s buttons for the last bit.
/// The strip is a close-up around the clip; the bar with pictures below it is the whole video.
struct ClipTrimmer: View {
    let trim: ClipTrim
    let span: ClipTrim.Span
    let coverSec: Double
    /// Pictures of the whole video, empty until the first one is read.
    let filmstrip: [UIImage]
    /// Normalized mono audio peaks (0...1), empty when silent or muted.
    let waveform: [Float]
    let isIdeal: Bool
    let onChange: (ClipTrim.Span, ClipTrim.Part) -> Void
    /// True while a finger holds the trimmer, so the page can stop scrolling.
    let onHold: (Bool) -> Void

    private struct Hold: Equatable {
        let part: ClipTrim.Part
        let span: ClipTrim.Span
        let view: ClipTrim.Span
    }

    // Gesture state resets by itself when iOS cancels a touch, so scrolling can never stay switched off.
    @GestureState private var hold: Hold?
    @GestureState private var isScrubbing = false
    @State private var ticks = FrameTicks()
    @State private var zoomLevel: Double = 1.0

    private let handleWidth: CGFloat = 14

    private var view: ClipTrim.Span {
        guard let hold else { return trim.closeUp(of: span, zoom: zoomLevel) }
        return ClipTrim.following(span, in: hold.view)
    }

    var body: some View {
        VStack(spacing: 6) {
            range
            strip
            if trim.hasOverview { wholeVideo }
            if !waveform.isEmpty { waveformStrip }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    edge(.start, L10n.tr("studio.timeline.start"))
                    Spacer(minLength: 4)
                    edge(.end, L10n.tr("studio.timeline.end"))
                }
                VStack(spacing: 8) {
                    edge(.start, L10n.tr("studio.timeline.start"))
                    edge(.end, L10n.tr("studio.timeline.end"))
                }
            }
        }
        .onChange(of: hold?.part) { part in
            if part != nil { ticks.grab() }
            onHold(part != nil)
        }
        .onChange(of: isScrubbing) { active in
            if active { ticks.grab() }
            onHold(active)
        }
        .onDisappear { onHold(false) }
    }

    // MARK: - Range

    /// Above the strip, where the finger does not cover it. The buttons move the whole clip.
    private var range: some View {
        HStack(spacing: 8) {
            nudgeButton(.window, -1, L10n.tr("studio.timeline.clipA11y"))
            VStack(spacing: 1) {
                HStack(spacing: 6) {
                    time(span.start, isHeld: isScrubbing || hold?.part == .start || hold?.part == .window)
                    Text("→").foregroundStyle(.secondary)
                    time(span.end, isHeld: isScrubbing || hold?.part == .end || hold?.part == .window)
                }
                .font(.body.monospacedDigit().weight(.semibold))
                Text(String(format: "%.2fs", span.length))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(isIdeal ? Color.secondary : Color.orange)
            }
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .frame(maxWidth: .infinity)
            .accessibilityHidden(true)
            if trim.hasOverview {
                Button {
                    zoomLevel = zoomLevel == 1 ? 2 : (zoomLevel == 2 ? 4 : 1)
                } label: {
                    Text("\(Int(zoomLevel))×")
                        .font(.caption.monospacedDigit().weight(.semibold))
                        .frame(minWidth: 36, minHeight: 44)
                        .background(zoomLevel > 1 ? Color.accentColor.opacity(0.18) : Color(uiColor: .tertiarySystemGroupedBackground))
                        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.accentColor)
                .accessibilityLabel(L10n.tr("studio.timeline.zoom"))
            }
            nudgeButton(.window, 1, L10n.tr("studio.timeline.clipA11y"))
        }
    }

    private func time(_ seconds: Double, isHeld: Bool) -> some View {
        Text(ClipTrim.shortText(seconds))
            .foregroundStyle(isHeld ? Color.accentColor : Color.primary)
    }

    // MARK: - Close-up

    private var strip: some View {
        GeometryReader { geo in
            // Room on both sides keeps a handle's whole touch area inside the strip, away from the screen edge.
            let inset = ClipTrim.reach
            let width = max(1, geo.size.width - inset * 2)
            let shown = view
            let x = { (sec: Double) in inset + width * CGFloat((sec - shown.start) / max(0.01, shown.length)) }
            let startX = x(span.start), endX = x(span.end)

            ZStack(alignment: .topLeading) {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(Color(uiColor: .tertiarySystemGroupedBackground))
                    .padding(.horizontal, inset - handleWidth)

                Rectangle()
                    .fill(Color.accentColor.opacity(hold?.part == .window ? 0.34 : 0.2))
                    .overlay(alignment: .top) { Color.accentColor.frame(height: 3) }
                    .overlay(alignment: .bottom) { Color.accentColor.frame(height: 3) }
                    .overlay {
                        Image(systemName: "line.3.horizontal")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                    }
                    .frame(width: max(1, endX - startX))
                    .offset(x: startX)

                Capsule()
                    .fill(Color(uiColor: .systemYellow))
                    .frame(width: 3)
                    .padding(.vertical, 6)
                    .offset(x: min(max(x(coverSec), startX + 1), endX - 4))

                handle(leading: true, isHeld: hold?.part == .start).offset(x: startX - handleWidth)
                handle(leading: false, isHeld: hold?.part == .end).offset(x: endX)
            }
            .contentShape(Rectangle())
            .highPriorityGesture(
                DragGesture(minimumDistance: 0)
                    .updating($hold) { value, hold, _ in
                        guard hold == nil,
                              let part = ClipTrim.part(at: value.startLocation.x, startX: startX, endX: endX) else { return }
                        hold = Hold(part: part, span: span, view: shown)
                    }
                    .onChanged { value in
                        guard let hold else { return }
                        let seconds = Double(value.translation.width / width) * hold.view.length
                        change(to: trim.moved(hold.span, hold.part, by: seconds), hold.part)
                    }
            )
        }
        .frame(height: 56)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(L10n.tr("studio.timeline.clipA11y"))
        .accessibilityValue("\(ClipTrim.timeText(span.start)) – \(ClipTrim.timeText(span.end))")
        .accessibilityAdjustableAction { direction in
            nudge(.window, direction == .increment ? 1 : -1)
        }
    }

    private func handle(leading: Bool, isHeld: Bool) -> some View {
        UnevenHandle(leading: leading)
            .fill(Color.accentColor)
            .overlay { Capsule().fill(Color.white).frame(width: 3, height: 20) }
            .frame(width: handleWidth)
            .scaleEffect(y: isHeld ? 1.12 : 1)
    }

    // MARK: - Whole video

    private var wholeVideo: some View {
        GeometryReader { geo in
            let inset = ClipTrim.reach
            let width = max(1, geo.size.width - inset * 2)
            let clipWidth = max(12, width * CGFloat(span.length / trim.total))
            let clipX = inset + (width - clipWidth) * CGFloat(span.start / max(0.01, trim.total - span.length))
            ZStack(alignment: .leading) {
                FilmstripBar(pictures: filmstrip)
                    .frame(width: width, height: 32)
                    .offset(x: inset)
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(Color.accentColor.opacity(isScrubbing ? 0.34 : 0.2))
                    .overlay {
                        RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Color.accentColor, lineWidth: 3)
                    }
                    .frame(width: clipWidth, height: isScrubbing ? 40 : 36)
                    .offset(x: clipX)
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .highPriorityGesture(
                DragGesture(minimumDistance: 0)
                    .updating($isScrubbing) { _, active, _ in active = true }
                    .onChanged { value in
                        let middle = Double((value.location.x - inset) / width) * trim.total
                        change(to: trim.moved(span, .window, by: middle - span.length / 2 - span.start), .window)
                    }
            )
        }
        .frame(height: 44)
        .accessibilityHidden(true) // the strip above moves the same clip
    }

    private var waveformStrip: some View {
        let inset = ClipTrim.reach
        return Canvas { context, size in
            let width = max(1, size.width - inset * 2)
            let count = waveform.count
            guard count > 0, trim.total > 0 else { return }
            let step = width / CGFloat(count)
            let barWidth = max(1.5, step * 0.6)
            for (index, amp) in waveform.enumerated() {
                let t = (Double(index) + 0.5) / Double(count) * trim.total
                let inClip = t >= span.start && t <= span.end
                let h = max(2, CGFloat(amp) * (size.height - 4))
                let x = inset + CGFloat(index) * step + (step - barWidth) / 2
                let rect = CGRect(x: x, y: (size.height - h) / 2, width: barWidth, height: h)
                let color = inClip ? Color.accentColor.opacity(0.82) : Color.secondary.opacity(0.32)
                context.fill(Path(roundedRect: rect, cornerRadius: barWidth / 2), with: .color(color))
            }
            let coverX = inset + width * CGFloat(coverSec / trim.total)
            context.fill(
                Path(CGRect(x: coverX - 0.75, y: 1, width: 1.5, height: size.height - 2)),
                with: .color(Color(uiColor: .systemYellow).opacity(0.9))
            )
        }
        .frame(height: 18)
        .accessibilityHidden(true)
    }

    // MARK: - Buttons

    private func edge(_ part: ClipTrim.Part, _ title: String) -> some View {
        HStack(spacing: 6) {
            nudgeButton(part, -1, title)
            VStack(spacing: 1) {
                Text(title).font(.caption2).foregroundStyle(.secondary)
                time(part == .start ? span.start : span.end, isHeld: hold?.part == part)
                    .font(.caption.monospacedDigit().weight(.semibold))
            }
            .fixedSize()
            .frame(minWidth: 40)
            .accessibilityHidden(true)
            nudgeButton(part, 1, title)
        }
    }

    private func nudgeButton(_ part: ClipTrim.Part, _ direction: Double, _ title: String) -> some View {
        let label = direction < 0 ? "−0.1s" : "+0.1s"
        return Button {
            ticks.grab()
            nudge(part, direction)
        } label: {
            Text(label)
                .font(.caption.monospacedDigit().weight(.semibold))
                .fixedSize()
                .frame(minWidth: 48, minHeight: 44)
                .background(Color(uiColor: .tertiarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .foregroundStyle(Color.accentColor)
        .accessibilityLabel("\(title) \(label)")
        .accessibilityValue(ClipTrim.timeText(part == .end ? span.end : span.start))
    }

    private func nudge(_ part: ClipTrim.Part, _ direction: Double) {
        onChange(trim.moved(span, part, by: direction * ClipTrim.nudgeStep), part)
    }

    private func change(to next: ClipTrim.Span, _ part: ClipTrim.Part) {
        guard next != span else { return }
        ticks.frameChanged()
        onChange(next, part)
    }
}

/// Pictures of the whole video side by side. Its size never depends on them, so nothing moves when they arrive.
private struct FilmstripBar: View {
    let pictures: [UIImage]

    var body: some View {
        HStack(spacing: 0) {
            ForEach(pictures.indices, id: \.self) { index in
                Color.clear
                    .overlay { Image(uiImage: pictures[index]).resizable().aspectRatio(contentMode: .fill) }
                    .clipped()
            }
        }
        .opacity(0.8)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.primary.opacity(0.12))
        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
    }
}

/// Rounded on the outer side only, so handles and bar read as one frame.
private struct UnevenHandle: Shape {
    let leading: Bool

    func path(in rect: CGRect) -> Path {
        Path(UIBezierPath(
            roundedRect: rect,
            byRoundingCorners: leading ? [.topLeft, .bottomLeft] : [.topRight, .bottomRight],
            cornerRadii: CGSize(width: 8, height: 8)
        ).cgPath)
    }
}

/// Light taps. Frames can pass faster than a tap can be felt, so they are spaced out.
@MainActor
private final class FrameTicks {
    private let impact = UIImpactFeedbackGenerator(style: .light)
    private let selection = UISelectionFeedbackGenerator()
    private var last = Date.distantPast

    nonisolated init() {}

    func grab() {
        impact.impactOccurred()
        selection.prepare()
        last = Date()
    }

    func frameChanged() {
        guard Date().timeIntervalSince(last) > 0.06 else { return }
        last = Date()
        selection.selectionChanged()
        selection.prepare()
    }
}
