import SwiftUI
import UIKit

/// The one track of the timeline: the whole video as pictures and sound, the clip as a blue frame, the main frame as a
/// yellow line with a grip below the track, and in yellow what the Lock Screen plays.
///
/// The view stays where the user left it. It moves only with a finger, or just far enough to show a clip that something
/// else has moved.
struct ClipTrimmer<Accessory: View>: View {
    let range: TrimRange
    let clip: TrimClip
    /// What the Lock Screen plays before the main frame, in seconds.
    let wakeWindow: Double
    /// Pictures of the whole video, empty until the first one is read.
    let filmstrip: [UIImage]
    /// Normalized mono audio peaks (0...1), empty when silent or muted.
    let waveform: [Float]
    let feel: (TrimClip, TrimPart) -> TrimFeel
    let onChange: (TrimClip, TrimPart) -> Void
    /// True while a finger holds the trimmer, so the page can stop scrolling.
    let onHold: (Bool) -> Void
    @ViewBuilder let accessory: () -> Accessory

    private struct Hold: Equatable {
        /// Nothing: the finger scrolls the track.
        let part: TrimPart?
        let clip: TrimClip
        let view: TrimView
        let moment: Double
    }

    private struct Pinch: Equatable {
        let view: TrimView
        let moment: Double
    }

    // Gesture state resets by itself when iOS cancels a touch, so scrolling can never stay switched off.
    @GestureState private var hold: Hold?
    @GestureState private var pinch: Pinch?
    @State private var chosenView: TrimView?
    /// The part the frame buttons move.
    @State private var selected = TrimPart.cover
    @State private var wasHeld: TrimPart?
    @State private var movedHere = false
    @State private var taps = TrimTaps()

    private let trackHeight: CGFloat = 60
    private let gripHeight: CGFloat = 26
    private let handleWidth: CGFloat = 14
    /// Room on both sides keeps a handle's whole touch area on the track, away from the screen edge.
    private let inset: CGFloat = 22

    private var view: TrimView { chosenView ?? trimOpeningView(clip: clip, total: range.total) }

    var body: some View {
        VStack(spacing: 4) {
            header
            track
            stepRow
        }
        .onAppear { if chosenView == nil { chosenView = view } }
        .onChange(of: hold) { now in
            if let part = now?.part, part != wasHeld {
                selected = part
                taps.grab(feel(clip, part))
            }
            wasHeld = now?.part
            onHold(now != nil)
        }
        .onChange(of: clip) { now in
            // Undo, "Best Moment" and "Fix" can move the clip out of sight.
            if hold == nil, !movedHere { chosenView = trimViewShowingClip(view: view, clip: now, total: range.total) }
            movedHere = false
        }
        .onDisappear { onHold(false) }
    }

    // MARK: - Times

    private var header: some View {
        HStack(spacing: 4) {
            VStack(alignment: .leading, spacing: 1) {
                Text("\(ClipTrim.shortText(clip.start)) → \(ClipTrim.shortText(clip.end))")
                    .font(.subheadline.monospacedDigit().weight(.semibold))
                Text(String(format: "%.2fs", clip.length))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(feel(clip, .window).idealLength ? Color.secondary : Color.orange)
            }
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .accessibilityHidden(true)
            Spacer(minLength: 4)
            accessory()
            Button {
                let close = trimCloseView(clip: clip, total: range.total)
                chosenView = isClose ? trimOpeningView(clip: clip, total: range.total) : close
            } label: {
                Image(systemName: isClose ? "minus.magnifyingglass" : "plus.magnifyingglass")
                    .font(.subheadline.weight(.semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel(L10n.tr("studio.timeline.zoom"))
        }
        .frame(height: 44)
    }

    private var isClose: Bool {
        let opening = trimOpeningView(clip: clip, total: range.total)
        return view.end - view.start < (opening.end - opening.start) * 0.98
    }

    // MARK: - Track

    private var track: some View {
        GeometryReader { geo in
            let width = max(1, geo.size.width - inset * 2)
            let shown = view
            let secondsPerPoint = (shown.end - shown.start) / Double(width)
            let x = { (sec: Double) in inset + CGFloat((sec - shown.start) / secondsPerPoint) }
            let (startX, endX, coverX) = (x(clip.start), x(clip.end), x(clip.cover))

            ZStack(alignment: .topLeading) {
                ZStack(alignment: .topLeading) {
                    TrackPictures(pictures: filmstrip, waveform: waveform, total: range.total, view: shown, inset: inset)

                    Color.black.opacity(0.55).frame(width: max(0, startX - x(0))).offset(x: x(0))
                    Color.black.opacity(0.55).frame(width: max(0, x(range.total) - endX)).offset(x: endX)

                    let windowX = x(clip.cover - wakeWindow)
                    Color(uiColor: .systemYellow).opacity(0.3)
                        .overlay(alignment: .bottom) { Color(uiColor: .systemYellow).frame(height: 5) }
                        .frame(width: max(0, coverX - windowX))
                        .offset(x: windowX)

                    clipFrame(startX: startX, endX: endX)
                }
                .frame(width: geo.size.width, height: trackHeight, alignment: .topLeading)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

                coverHandle.offset(x: coverX - inset)

                if let hold, let part = hold.part {
                    bubble(for: part)
                        .position(x: min(max(x(clip.time(of: part)), 48), geo.size.width - 48), y: -24)
                }
            }
            .contentShape(Rectangle())
            .highPriorityGesture(
                drag(startX: startX, endX: endX, coverX: coverX, secondsPerPoint: secondsPerPoint)
                    .simultaneously(with: zoom)
            )
        }
        .frame(height: trackHeight + gripHeight)
        .zIndex(1) // the bubble lies over the times
        .accessibilityElement(children: .contain)
        .accessibilityLabel(L10n.tr("studio.timeline.clipA11y"))
    }

    private func drag(startX: CGFloat, endX: CGFloat, coverX: CGFloat, secondsPerPoint: Double) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .updating($hold) { value, hold, _ in
                guard hold == nil else { return }
                let place = value.startLocation
                let part = trimPartAt(
                    places: TrimPlaces(start: startX, end: endX, cover: coverX), x: place.x, onGrip: place.y > trackHeight
                )
                hold = Hold(part: part, clip: clip, view: view, moment: view.start + Double(place.x - inset) * secondsPerPoint)
            }
            .onChanged { value in
                guard let hold, pinch == nil else { return }
                let seconds = Double(value.translation.width) * secondsPerPoint
                guard let part = hold.part else {
                    chosenView = trimScrolledView(view: hold.view, by: -seconds, total: range.total)
                    return
                }
                let next = trimMoved(range: range, clip: hold.clip, part: part, by: seconds)
                chosenView = trimViewShowing(view: hold.view, moment: next.time(of: part), total: range.total)
                change(to: next, part)
            }
    }

    /// Two fingers. What the first one has moved until then goes back.
    private var zoom: some Gesture {
        MagnificationGesture()
            .updating($pinch) { _, pinch, _ in
                if pinch == nil { pinch = Pinch(view: hold?.view ?? view, moment: hold?.moment ?? (view.start + view.end) / 2) }
            }
            .onChanged { factor in
                guard let pinch else { return }
                if let hold, let part = hold.part, hold.clip != clip { onChange(hold.clip, part) }
                chosenView = trimZoomedView(view: pinch.view, factor: Double(factor), around: pinch.moment, total: range.total)
            }
    }

    private func change(to next: TrimClip, _ part: TrimPart) {
        guard next != clip else { return }
        taps.moved(feel(next, part))
        onChange(next, part)
    }

    private func clipFrame(startX: CGFloat, endX: CGFloat) -> some View {
        ZStack(alignment: .topLeading) {
            Color.clear
                .overlay(alignment: .top) { Color.accentColor.frame(height: 3) }
                .overlay(alignment: .bottom) { Color.accentColor.frame(height: 3) }
                .frame(width: max(1, endX - startX))
                .offset(x: startX)
            handle(.start, leading: true).offset(x: startX - handleWidth)
            handle(.end, leading: false).offset(x: endX)
        }
    }

    private func handle(_ part: TrimPart, leading: Bool) -> some View {
        UnevenHandle(leading: leading)
            .fill(Color.accentColor)
            .overlay { Capsule().fill(Color.white).frame(width: 3, height: hold?.part == part ? 34 : 22) }
            .frame(width: handleWidth)
            .modifier(AdjustableTime(title: name(of: part), value: clip.time(of: part)) { step(part, $0) })
    }

    private var coverHandle: some View {
        VStack(spacing: 0) {
            Rectangle().frame(width: 3, height: trackHeight)
            Capsule()
                .frame(width: 30, height: 18)
                .overlay {
                    Image(systemName: "photo.fill").font(.system(size: 9, weight: .bold)).foregroundStyle(Color.black.opacity(0.75))
                }
                .scaleEffect(hold?.part == .cover ? 1.15 : 1)
        }
        .foregroundStyle(Color(uiColor: .systemYellow))
        .shadow(color: .black.opacity(0.35), radius: 1.5)
        .frame(width: inset * 2)
        .modifier(AdjustableTime(title: name(of: .cover), value: clip.cover) { step(.cover, $0) })
    }

    private func bubble(for part: TrimPart) -> some View {
        Text(ClipTrim.timeText(clip.time(of: part)))
            .font(.subheadline.monospacedDigit().weight(.semibold))
            .foregroundStyle(part == .cover ? Color.black : Color.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(part == .cover ? Color(uiColor: .systemYellow) : Color.accentColor, in: Capsule())
            .shadow(color: .black.opacity(0.25), radius: 4, y: 2)
            .fixedSize()
            .accessibilityHidden(true)
    }

    // MARK: - One frame

    private var stepRow: some View {
        HStack(spacing: 8) {
            stepButton(-1)
            VStack(spacing: 0) {
                Text(name(of: selected))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                Text(ClipTrim.shortText(clip.time(of: selected)))
                    .font(.subheadline.monospacedDigit().weight(.semibold))
            }
            .lineLimit(1)
            .minimumScaleFactor(0.8)
            .frame(maxWidth: .infinity)
            .accessibilityHidden(true)
            stepButton(1)
        }
    }

    private func stepButton(_ frames: Int) -> some View {
        Button { step(selected, frames) } label: {
            Text(L10n.tr(frames < 0 ? "studio.timeline.frameBack" : "studio.timeline.frameOn"))
                .font(.subheadline.weight(.medium))
                .lineLimit(1)
                .minimumScaleFactor(0.8)
                .padding(.horizontal, 10)
                .frame(minWidth: 96, minHeight: 44)
                .background(Color(uiColor: .tertiarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .foregroundStyle(Color.accentColor)
        .accessibilityLabel("\(name(of: selected)), \(L10n.tr(frames < 0 ? "studio.timeline.framePrev" : "studio.timeline.frameNext"))")
        .accessibilityValue(ClipTrim.timeText(clip.time(of: selected)))
    }

    private func step(_ part: TrimPart, _ frames: Int) {
        selected = part
        taps.step()
        let next = trimStepped(range: range, clip: clip, part: part, frames: Int32(frames))
        guard next != clip else { return }
        movedHere = true
        chosenView = trimViewShowing(view: view, moment: next.time(of: part), total: range.total)
        onChange(next, part)
    }

    private func name(of part: TrimPart) -> String {
        switch part {
        case .start: return L10n.tr("studio.timeline.start")
        case .end: return L10n.tr("studio.timeline.end")
        case .window: return L10n.tr("studio.timeline.clipA11y")
        case .cover: return L10n.tr("studio.timeline.cover")
        }
    }
}

/// Pictures and sound of the part of the video that is shown. A picture keeps its place in the video, so the track scrolls
/// and zooms like one long strip.
private struct TrackPictures: View {
    let pictures: [UIImage]
    let waveform: [Float]
    let total: Double
    let view: TrimView
    let inset: CGFloat

    var body: some View {
        Canvas { context, size in
            let perSecond = (size.width - inset * 2) / CGFloat(max(0.001, view.end - view.start))
            let x = { (sec: Double) in inset + CGFloat(sec - view.start) * perSecond }
            context.fill(
                Path(CGRect(x: x(0), y: 0, width: CGFloat(total) * perSecond, height: size.height)), with: .color(.primary.opacity(0.12))
            )
            if !pictures.isEmpty { drawPictures(context, size, x: x, perSecond: perSecond) }
            if !waveform.isEmpty { drawSound(context, size, x: x, perSecond: perSecond) }
        }
        .accessibilityHidden(true)
    }

    private func drawPictures(_ context: GraphicsContext, _ size: CGSize, x: (Double) -> CGFloat, perSecond: CGFloat) {
        // Halved or doubled only, so pictures do not slide past each other while two fingers zoom.
        var slot = total / Double(pictures.count)
        while CGFloat(slot) * perSecond > 72 { slot /= 2 }
        while CGFloat(slot) * perSecond < 34, slot < total { slot *= 2 }
        let images = pictures.map { context.resolve(Image(uiImage: $0)) }
        let count = Int((total / slot).rounded(.up))
        for index in 0..<count {
            let start = Double(index) * slot
            let rect = CGRect(x: x(start), y: 0, width: CGFloat(min(slot, total - start)) * perSecond, height: size.height)
            guard rect.maxX > 0, rect.minX < size.width else { continue }
            let image = images[min(images.count - 1, Int((start + slot / 2) / total * Double(images.count)))]
            let scale = max(rect.width / image.size.width, rect.height / image.size.height)
            let drawn = CGSize(width: image.size.width * scale, height: image.size.height * scale)
            var part = context
            part.clip(to: Path(rect))
            part.draw(image, in: CGRect(
                x: rect.midX - drawn.width / 2, y: rect.midY - drawn.height / 2, width: drawn.width, height: drawn.height
            ))
        }
    }

    private func drawSound(_ context: GraphicsContext, _ size: CGSize, x: (Double) -> CGFloat, perSecond: CGFloat) {
        let step = total / Double(waveform.count)
        let width = max(1.5, CGFloat(step) * perSecond * 0.6)
        var bars = Path()
        for (index, peak) in waveform.enumerated() {
            let middle = x((Double(index) + 0.5) * step)
            guard middle > 0, middle < size.width else { continue }
            let height = max(1.5, CGFloat(peak) * 16)
            bars.addRect(CGRect(x: middle - width / 2, y: size.height - 6 - height, width: width, height: height))
        }
        context.fill(bars, with: .color(.white.opacity(0.65)))
    }
}

/// VoiceOver moves a handle by one frame.
private struct AdjustableTime: ViewModifier {
    let title: String
    let value: Double
    let step: (Int) -> Void

    func body(content: Content) -> some View {
        content
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(title)
            .accessibilityValue(ClipTrim.timeText(value))
            .accessibilityAdjustableAction { step($0 == .increment ? 1 : -1) }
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

/// One tap for a grab, a wall or a line that was crossed. Nothing in between: a tap for every frame was a constant buzz.
@MainActor
private final class TrimTaps {
    private let soft = UIImpactFeedbackGenerator(style: .soft)
    private let wall = UIImpactFeedbackGenerator(style: .rigid)
    private let line = UIImpactFeedbackGenerator(style: .light)
    private let selection = UISelectionFeedbackGenerator()
    private var last: TrimFeel?

    nonisolated init() {}

    func grab(_ feel: TrimFeel) {
        soft.impactOccurred()
        wall.prepare()
        line.prepare()
        last = feel
    }

    func moved(_ feel: TrimFeel) {
        defer { last = feel }
        guard let last, last != feel else { return }
        if feel.atLimit && !last.atLimit {
            wall.impactOccurred()
        } else if feel.idealLength != last.idealLength || feel.enoughLeadIn != last.enoughLeadIn {
            line.impactOccurred()
        }
    }

    func step() { selection.selectionChanged() }
}
