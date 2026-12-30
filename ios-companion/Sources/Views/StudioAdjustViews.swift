import SwiftUI
import UIKit

/// Size, position and background of the picture, or the videos of a collage.
struct StudioFramingView: View {
    @ObservedObject var viewModel: StudioViewModel
    let onHold: (Bool) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            slots
            if viewModel.edit.isCollage {
                // Beside the videos, because they change the selected one.
                buttons {
                    actionButton("collage.resetPanel") { viewModel.resetPanel() }
                        .disabled(!viewModel.canResetPanel)
                    if viewModel.activePanel > 0 {
                        actionButton("collage.remove") { viewModel.removeCollageVideo(viewModel.activePanel) }
                    }
                    turnButtons
                }
                Picker(L10n.tr("collage.layout"), selection: Binding(get: { viewModel.edit.columns }, set: viewModel.setColumns)) {
                    Text(L10n.tr("collage.rows")).tag(false)
                    Text(L10n.tr("collage.columns")).tag(true)
                }
                .pickerStyle(.segmented)
            }
            sizeSlider
            if viewModel.edit.isCollage {
                coverFrameSlider
            } else {
                buttons {
                    actionButton("adjust.fill") { viewModel.setFraming(Framing()) }
                    actionButton("adjust.fit") { viewModel.setFraming(Framing(zoom: viewModel.fitZoom)) }
                    turnButtons
                }
                HStack {
                    Text(L10n.tr("adjust.background")).font(.subheadline)
                    Spacer(minLength: 12)
                    Picker(L10n.tr("adjust.background"), selection: Binding(get: { viewModel.edit.blurredBackground }, set: viewModel.setBlurredBackground)) {
                        Text(L10n.tr("adjust.blur")).tag(true)
                        Text(L10n.tr("adjust.black")).tag(false)
                    }
                    .pickerStyle(.segmented)
                    .frame(maxWidth: 200)
                }
                .disabled(!viewModel.showsBackground)
                .opacity(viewModel.showsBackground ? 1 : 0.45)
            }
        }
    }

    // MARK: - Collage videos

    private var slots: some View {
        HStack(spacing: 8) {
            ForEach(0..<viewModel.edit.panels.count, id: \.self) { index in
                Button { viewModel.selectPanel(index) } label: { filledSlot(index) }
                    .buttonStyle(.plain)
                    .accessibilityLabel(viewModel.panelName(index))
                    .accessibilityAddTraits(index == viewModel.activePanel && viewModel.edit.isCollage ? .isSelected : [])
            }
            if viewModel.edit.panels.count < 3 {
                Menu {
                    Button { viewModel.pickCollageVideo(fromPhotos: true) } label: {
                        Label(L10n.tr("studio.menu.photos"), systemImage: "photo.on.rectangle")
                    }
                    Button { viewModel.pickCollageVideo(fromPhotos: false) } label: {
                        Label(L10n.tr("studio.menu.files"), systemImage: "folder")
                    }
                } label: {
                    VStack(spacing: 4) {
                        Image(systemName: "plus")
                        Text(L10n.tr("collage.add")).font(.caption)
                    }
                    .frame(maxWidth: .infinity, minHeight: 60)
                    .background(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .strokeBorder(Color.secondary.opacity(0.45), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                    )
                    .contentShape(Rectangle())
                }
            }
        }
    }

    private func filledSlot(_ index: Int) -> some View {
        let isActive = viewModel.edit.isCollage && index == viewModel.activePanel
        return Color.black
            .frame(maxWidth: .infinity)
            .frame(height: 60)
            .overlay {
                if let image = viewModel.stillImage(index) {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                }
            }
            .overlay(alignment: .bottomLeading) {
                let custom = viewModel.edit.isCollage && viewModel.edit.panels.indices.contains(index)
                    ? viewModel.edit.panels[index].coverSec
                    : nil
                let label = custom.map { String(format: "%@ · %.2fs", viewModel.panelName(index), $0) }
                    ?? viewModel.panelName(index)
                Text(label)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.black.opacity(0.6), in: Capsule())
                    .padding(5)
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(isActive ? Color.accentColor : .clear, lineWidth: 2.5)
            }
            .contentShape(Rectangle())
    }

    // MARK: - Size

    /// Logarithmic, so each step changes the size by the same proportion.
    private var sizeSlider: some View {
        let range = viewModel.zoomRange
        let span = log(range.upperBound / range.lowerBound)
        return HStack(spacing: 10) {
            Text(L10n.tr("adjust.size")).font(.subheadline)
            Slider(
                value: Binding(
                    get: { log(viewModel.framing.zoom / range.lowerBound) / span },
                    set: { value in
                        var next = viewModel.framing
                        next.zoom = range.lowerBound * exp(value * span)
                        viewModel.setFraming(next)
                    }
                ),
                in: 0...1,
                onEditingChanged: onHold
            )
            .accessibilityLabel(L10n.tr("adjust.size"))
            .accessibilityValue(percent(viewModel.framing.zoom))
            Text(percent(viewModel.framing.zoom))
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(minWidth: 46, alignment: .trailing)
        }
        .frame(minHeight: 44)
    }

    /// Independent resting frame for the selected collage video while all panels play in full.
    private var coverFrameSlider: some View {
        let dur = viewModel.panelDuration(viewModel.activePanel)
        let current = viewModel.panelCoverSec(viewModel.activePanel)
        let valueText = String(format: "%.2fs", current)
        return HStack(spacing: 10) {
            Text(L10n.tr("collage.coverFrame")).font(.subheadline)
            Slider(
                value: Binding(
                    get: { current },
                    set: { viewModel.setPanelCover($0) }
                ),
                in: 0...dur,
                onEditingChanged: onHold
            )
            .accessibilityLabel(L10n.tr("collage.coverFrame"))
            .accessibilityValue(valueText)
            Text(valueText)
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(.orange)
                .frame(minWidth: 46, alignment: .trailing)
        }
        .frame(minHeight: 44)
    }

    private func buttons<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 8) { content() }
    }

    /// They turn the selected video.
    @ViewBuilder
    private var turnButtons: some View {
        iconButton("adjust.turn", "rotate.right", viewModel.turnRight)
        iconButton("adjust.mirror", "arrow.left.and.right.righttriangle.left.righttriangle.right", viewModel.flip)
    }

    private func iconButton(_ key: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.subheadline.weight(.medium)).frame(minWidth: 24, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .frame(minWidth: 44, minHeight: 44)
        .accessibilityLabel(L10n.tr(key))
    }

    private func actionButton(_ key: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(L10n.tr(key))
                .font(.subheadline.weight(.medium))
                .lineLimit(1)
                .minimumScaleFactor(0.8)
                .frame(maxWidth: .infinity, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .frame(minHeight: 44)
    }
}

/// How the speed changes on the way to the main frame.
struct StudioMotionView: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var player: StudioPlayer
    let onHold: (Bool) -> Void

    @GestureState private var isDraggingGraph = false

    private var choice: Binding<MotionCurve?> {
        Binding(
            get: { viewModel.edit.changesSpeed ? viewModel.edit.curve : nil },
            set: { viewModel.chooseCurve($0) }
        )
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker(L10n.tr("curve.title"), selection: choice) {
                Text(L10n.tr("curve.linear")).tag(MotionCurve?.none)
                Text(L10n.tr("curve.easeOut")).tag(MotionCurve?.some(.easeOut))
                Text(L10n.tr("curve.easeIn")).tag(MotionCurve?.some(.easeIn))
                Text(L10n.tr("curve.easeInOut")).tag(MotionCurve?.some(.easeInOut))
            }
            .pickerStyle(.segmented)

            graph

            HStack(spacing: 10) {
                Text(L10n.tr("adjust.settle")).font(.subheadline)
                Slider(
                    value: Binding(get: { viewModel.edit.settle }, set: viewModel.setSettle),
                    in: 0...ClipEdit.limits.maxStrength,
                    step: 0.05,
                    onEditingChanged: { held in
                        onHold(held)
                        if !held { viewModel.replayMotion() }
                    }
                )
                .accessibilityLabel(L10n.tr("adjust.settle"))
                .accessibilityValue(percent(viewModel.edit.settle))
                Text(percent(viewModel.edit.settle))
                    .font(.subheadline.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 46, alignment: .trailing)
            }
            .frame(minHeight: 44)

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 0) {
                    directionLabel
                    Spacer(minLength: 4)
                    directionPicker.fixedSize()
                }
                .frame(minHeight: 44)
                VStack(alignment: .leading, spacing: 0) {
                    directionLabel
                    directionPicker
                }
            }

            HStack(spacing: 6) {
                Text(L10n.tr("fitWake.title")).font(.subheadline).lineLimit(1)
                HelpTip("fitWake.hint")
                Spacer(minLength: 4)
                Picker(L10n.tr("fitWake.title"), selection: Binding(get: { viewModel.edit.wakeFit }, set: viewModel.setWakeFit)) {
                    Text(L10n.tr("fitWake.off")).tag(WakeFit.off)
                    Text(L10n.tr("fitWake.clip")).tag(WakeFit.clip)
                    Text(L10n.tr("fitWake.wake")).tag(WakeFit.wake)
                }
                .pickerStyle(.segmented)
                .fixedSize()
            }
            .frame(minHeight: 44)

            if viewModel.edit.wakeFit != .off {
                HStack(spacing: 10) {
                    Text(L10n.tr("fitWake.target")).font(.subheadline).lineLimit(1)
                    Slider(
                        value: Binding(get: { viewModel.edit.wakeTargetSec }, set: viewModel.setWakeTarget),
                        in: ClipEdit.limits.wakeMinTargetSec...ClipEdit.limits.wakeMaxTargetSec,
                        step: 0.1,
                        onEditingChanged: { held in
                            onHold(held)
                            if !held { viewModel.replayMotion() }
                        }
                    )
                    Text(String(format: "%.1fs", viewModel.edit.wakeTargetSec))
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .frame(minWidth: 42, alignment: .trailing)
                }
                .frame(minHeight: 44)
                Text(L10n.tr("fitWake.note"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.bottom, 12)
    }

    private var directionLabel: some View {
        HStack(spacing: 0) {
            Text(L10n.tr("playback.title")).font(.subheadline).lineLimit(1)
            HelpTip("playback.hint")
        }
    }

    /// A collage always plays forward.
    private var directionPicker: some View {
        Picker(L10n.tr("playback.title"), selection: Binding(get: { viewModel.edit.direction }, set: viewModel.setPlayback)) {
            Text(L10n.tr("playback.forward")).tag(Playback.forward)
            Text(L10n.tr("playback.reverse")).tag(Playback.reverse)
            Text(L10n.tr("playback.boomerang")).tag(Playback.boomerang)
        }
        .pickerStyle(.segmented)
        .disabled(viewModel.edit.isCollage)
        .opacity(viewModel.edit.isCollage ? 0.45 : 1)
    }

    private func axis(_ key: String, _ color: Color = .secondary) -> some View {
        Text(L10n.tr(key)).font(.caption2.weight(.medium)).foregroundStyle(color).accessibilityHidden(true)
    }

    /// Interactive 2D motion curve: drag X to move the main frame, Y to bend curve strength.
    private var graph: some View {
        let timing = viewModel.curveTiming
        let dur = max(0.1, timing.duration)
        let offset = max(0.0, min(timing.cover, dur))
        let xRatio = offset / dur
        let settle = max(0.0, min(viewModel.edit.settle, ClipEdit.limits.maxStrength))
        let yRatio = settle / ClipEdit.limits.maxStrength
        let safeRatio = viewModel.neededLeadIn
        let inSafe = viewModel.feel(of: viewModel.trimClip, moving: .cover).enoughLeadIn

        return GeometryReader { geo in
            let inset: CGFloat = 12
            let innerW = max(1, geo.size.width - inset * 2)
            let innerH = max(1, geo.size.height - inset * 2)
            let handleX = inset + CGFloat(xRatio) * innerW
            let handleY = inset + CGFloat(1.0 - yRatio) * innerH
            let safeX = inset + CGFloat(safeRatio) * innerW

            ZStack(alignment: .topLeading) {
                Canvas { context, size in
                    let area = CGRect(origin: .zero, size: size).insetBy(dx: inset, dy: inset)
                    // Subtle 4x4 reference grid
                    for step in 1..<4 {
                        let gx = area.minX + area.width * CGFloat(step) / 4
                        let gy = area.minY + area.height * CGFloat(step) / 4
                        context.stroke(Path { $0.move(to: CGPoint(x: gx, y: area.minY)); $0.addLine(to: CGPoint(x: gx, y: area.maxY)) },
                                       with: .color(.primary.opacity(0.07)), lineWidth: 1)
                        context.stroke(Path { $0.move(to: CGPoint(x: area.minX, y: gy)); $0.addLine(to: CGPoint(x: area.maxX, y: gy)) },
                                       with: .color(.primary.opacity(0.07)), lineWidth: 1)
                    }
                    // Green: enough frames before the main frame
                    let safeRect = CGRect(x: safeX, y: area.minY, width: max(0, area.maxX - safeX), height: area.height)
                    context.fill(Path(safeRect), with: .color(Color.green.opacity(0.14)))
                    context.stroke(Path { $0.move(to: CGPoint(x: safeX, y: area.minY)); $0.addLine(to: CGPoint(x: safeX, y: area.maxY)) },
                                   with: .color(Color.green.opacity(0.5)), style: StrokeStyle(lineWidth: 1.2, dash: [4, 3]))
                    // Crosshairs at handle
                    context.stroke(Path { $0.move(to: CGPoint(x: handleX, y: area.minY)); $0.addLine(to: CGPoint(x: handleX, y: area.maxY)) },
                                   with: .color(.accentColor.opacity(0.45)), style: StrokeStyle(lineWidth: 1.2, dash: [3, 3]))
                    context.stroke(Path { $0.move(to: CGPoint(x: area.minX, y: handleY)); $0.addLine(to: CGPoint(x: area.maxX, y: handleY)) },
                                   with: .color(.accentColor.opacity(0.35)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

                    func points(_ times: [Double]) -> [CGPoint] {
                        zip(times, sourceMoments(timing: timing, times: times)).map { time, source in
                            CGPoint(x: area.minX + area.width * time / dur, y: area.maxY - area.height * source / dur)
                        }
                    }
                    context.stroke(Path { path in
                        path.addLines(points((0...60).map { dur * Double($0) / 60 }))
                    }, with: .color(.accentColor), style: StrokeStyle(lineWidth: 2.5, lineCap: .round))

                    if let time = player.clipTime, let dot = points([min(time, dur)]).first {
                        context.fill(Path(ellipseIn: CGRect(x: dot.x - 5, y: dot.y - 5, width: 10, height: 10)), with: .color(.accentColor))
                        context.stroke(Path(ellipseIn: CGRect(x: dot.x - 5, y: dot.y - 5, width: 10, height: 10)), with: .color(.white), lineWidth: 1.5)
                    }
                }

                Group {
                    axis("curve.axisStrength").frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    axis("curve.axisCover").frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                    // Beside the other label, away from the end of the curve.
                    axis("curve.safeArea", .green).offset(x: max(safeX - inset, 72))
                }
                .padding(.horizontal, inset + 5)
                .padding(.vertical, inset + 3)
                .allowsHitTesting(false)

                // Draggable handle puck (X = main frame, Y = curve strength).
                // Only the puck's generous 52pt hit target captures drag so the rest of the pad lets the tool panel scroll freely.
                ZStack {
                    Color.clear.frame(width: 52, height: 52).contentShape(Circle())
                    Circle()
                        .fill(inSafe ? Color.green : Color.orange)
                        .frame(width: 24, height: 24)
                        .overlay(Circle().stroke(Color.white, lineWidth: 2.5))
                        .shadow(color: .black.opacity(0.28), radius: 3, y: 1)
                }
                .position(x: handleX, y: handleY)
                .highPriorityGesture(
                    DragGesture(minimumDistance: 0, coordinateSpace: .named("motionGraph"))
                        .updating($isDraggingGraph) { _, state, _ in state = true }
                        .onChanged { value in
                            let nx = max(0.0, min(1.0, Double((value.location.x - inset) / innerW)))
                            let ny = max(0.0, min(1.0, 1.0 - Double((value.location.y - inset) / innerH)))
                            let rawSettle = (ny * ClipEdit.limits.maxStrength * 20).rounded() / 20
                            let nextSettle = rawSettle < 0.04 ? 0.0 : min(ClipEdit.limits.maxStrength, max(0.0, rawSettle))
                            viewModel.setSettle(nextSettle)
                            viewModel.updateKeyframe(viewModel.startSec + nx * dur)
                        }
                        .onEnded { _ in
                            viewModel.replayMotion()
                        }
                )
            }
            .coordinateSpace(name: "motionGraph")
        }
        .frame(height: 112)
        .background(Color(uiColor: .tertiarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .onChange(of: isDraggingGraph) { onHold($0) }
        .onDisappear { onHold(false) }
    }
}

private func percent(_ value: Double) -> String { "\(Int((value * 100).rounded()))%" }
