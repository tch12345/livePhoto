import SwiftUI
import UIKit

/// Standalone on-device Video -> Lock Screen Live Photo Studio workspace.
///
/// Adapts natively to size classes:
/// - `.regular` (iPad): Two-column Studio layout (left: Preview Stage + Timeline Trimmer; right: Lock Screen Readiness Inspector + CTA)
/// - `.compact` (iPhone & iPad Slide Over): Streamlined vertical Studio flow
struct StudioView: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var recentStore: RecentStore
    let onSendToAndroid: (URL, URL, String) -> Void

    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isShowingFullscreen = false
    @State private var showSafeAreaGuides = false
    @GestureState private var isComparingOriginal = false
    /// The page must not scroll away under a finger that is trimming.
    @State private var isHoldingTimeline = false

    var body: some View {
        Group {
            if let meta = viewModel.metadata {
                loadedWorkspace(meta: meta)
            } else {
                emptyLandingView
            }
        }
        .background(Color(uiColor: .systemGroupedBackground))
        .navigationTitle("LivePhoto Studio")
        .navigationBarTitleDisplayMode(horizontalSizeClass == .regular ? .inline : .large)
        .toolbar {
            if viewModel.metadata != nil {
                ToolbarItemGroup(placement: .navigationBarLeading) {
                    stepButton("edit.undo", "arrow.uturn.backward", shortcut: .command, viewModel.undo)
                        .disabled(!viewModel.canUndo || viewModel.isCreating)
                    stepButton("edit.redo", "arrow.uturn.forward", shortcut: [.command, .shift], viewModel.redo)
                        .disabled(!viewModel.canRedo || viewModel.isCreating)
                }
                ToolbarItemGroup(placement: .navigationBarTrailing) {
                    Button(role: .destructive) {
                        viewModel.resetWorkspace()
                    } label: {
                        Label(L10n.tr("studio.menu.close"), systemImage: "xmark.circle")
                    }
                    .accessibilityLabel(L10n.tr("studio.menu.close"))

                    Menu {
                        Button {
                            viewModel.pickMainVideo(fromPhotos: true)
                        } label: {
                            Label(L10n.tr("studio.menu.photos"), systemImage: "photo.on.rectangle")
                        }
                        Button {
                            viewModel.pickMainVideo(fromPhotos: false)
                        } label: {
                            Label(L10n.tr("studio.menu.files"), systemImage: "folder")
                        }
                        Button {
                            viewModel.openBatch()
                        } label: {
                            Label(L10n.tr("batch.chooseVideos"), systemImage: "square.stack")
                        }
                        .disabled(viewModel.isCreating)
                    } label: {
                        Label(L10n.tr("studio.menu.switch"), systemImage: "video.badge.plus")
                    }
                    .accessibilityLabel(L10n.tr("studio.menu.switchA11y"))
                }
            }
        }
        .sheet(isPresented: $viewModel.isPickingFromPhotos) {
            StudioVideoPicker(
                onPicked: { result in
                    viewModel.isPickingFromPhotos = false
                    switch result {
                    case .success(let payload):
                        Task { await viewModel.usePickedVideo(from: payload.url, displayTitle: payload.title) }
                    case .failure(let error):
                        viewModel.handlePickFailure(error.localizedDescription)
                    }
                },
                onCancel: {
                    viewModel.isPickingFromPhotos = false
                }
            )
        }
        .sheet(isPresented: $viewModel.isPickingFromFiles) {
            VideoDocumentPicker(
                onPicked: { result in
                    viewModel.isPickingFromFiles = false
                    switch result {
                    case .success(let payload):
                        Task { await viewModel.usePickedVideo(from: payload.url, displayTitle: payload.title) }
                    case .failure(let error):
                        viewModel.handlePickFailure(error.localizedDescription)
                    }
                },
                onCancel: {
                    viewModel.isPickingFromFiles = false
                }
            )
        }
        .sheet(isPresented: $viewModel.isShowingBatch) {
            BatchView(batch: viewModel.batch, recentStore: recentStore)
        }
        .onChange(of: viewModel.previewMode) { _ in viewModel.player.stop() }
        .onDisappear { viewModel.stopPlayback() }
        .fullScreenCover(isPresented: $isShowingFullscreen) {
            if let meta = viewModel.metadata {
                fullscreenInspectSheet(meta: meta)
            }
        }
    }

    private func stepButton(
        _ key: String, _ symbol: String, shortcut: EventModifiers, _ action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
        }
        .keyboardShortcut("z", modifiers: shortcut)
        .accessibilityLabel(L10n.tr(key))
    }

    // MARK: - Empty Landing State

    private var emptyLandingView: some View {
        ScrollView {
            VStack(spacing: 22) {
                Spacer(minLength: horizontalSizeClass == .regular ? 36 : 16)

                Image(systemName: "livephoto")
                    .font(.system(size: 52, weight: .light))
                    .foregroundStyle(Color.accentColor)
                    .accessibilityHidden(true)

                VStack(spacing: 8) {
                    Text(L10n.tr("studio.empty.title"))
                        .font(.title2.bold())
                        .multilineTextAlignment(.center)
                    Text(L10n.tr("studio.empty.subtitle"))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: 460)

                if viewModel.isProbing {
                    VStack(spacing: 10) {
                        ProgressView()
                            .controlSize(.large)
                        Text(L10n.tr("studio.empty.inspecting"))
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .padding(20)
                } else {
                    VStack(spacing: 12) {
                        Button {
                            viewModel.pickMainVideo(fromPhotos: true)
                        } label: {
                            Label(L10n.tr("studio.empty.choosePhotos"), systemImage: "video.badge.plus")
                                .font(.headline)
                                .frame(maxWidth: .infinity)
                                .frame(minHeight: 52)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.blue)

                        Button {
                            viewModel.pickMainVideo(fromPhotos: false)
                        } label: {
                            Label(L10n.tr("studio.empty.chooseFiles"), systemImage: "folder.badge.plus")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity)
                                .frame(minHeight: 48)
                        }
                        .buttonStyle(.bordered)

                        Button(L10n.tr("batch.chooseVideos")) { viewModel.openBatch() }
                            .font(.subheadline)
                            .frame(minHeight: 44)
                    }
                    .frame(maxWidth: 420)
                }

                if let errorMessage = viewModel.errorMessage {
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(Color.red)
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(Color.red)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(14)
                    .frame(maxWidth: 460)
                    .background(Color(uiColor: .secondarySystemGroupedBackground))
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                }

                DisclosureGroup {
                    VStack(alignment: .leading, spacing: 12) {
                        featureRow(icon: "sparkles", title: "studio.feature.lossless.title", detail: "studio.feature.lossless.detail")
                        featureRow(icon: "lock.iphone", title: "studio.feature.metadata.title", detail: "studio.feature.metadata.detail")
                        featureRow(icon: "qrcode", title: "studio.feature.android.title", detail: "studio.feature.android.detail")
                    }
                    .padding(.top, 10)
                } label: {
                    Text(L10n.tr("studio.empty.more"))
                        .font(.subheadline)
                        .foregroundStyle(Color.primary)
                        .frame(minHeight: 32)
                }
                .quietCard()
                .frame(maxWidth: 420)

                Spacer(minLength: 24)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            .frame(maxWidth: .infinity)
        }
    }

    private func featureRow(icon: String, title: String, detail: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: icon)
                .foregroundStyle(.secondary)
                .frame(width: 24)
            VStack(alignment: .leading, spacing: 2) {
                Text(L10n.tr(title))
                    .font(.subheadline.weight(.medium))
                Text(L10n.tr(detail))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    // MARK: - Loaded Workspace (Adaptive Width-Driven Layout for iPadOS & iOS)

    private func loadedWorkspace(meta: StudioVideoMetadata) -> some View {
        GeometryReader { geo in
            // Follow real available detail-pane width (HIG layout.md), not device idiom or size class,
            // so iPad Portrait + open sidebar or Split View never squishes the preview stage.
            let useTwoColumns = geo.size.width >= 760
            let inspectorWidth = min(372, max(312, geo.size.width * 0.37))
            let previewMaxHeight = useTwoColumns
                ? min(400, max(260, geo.size.height * 0.46))
                : min(350, max(230, geo.size.height * 0.40))

            if useTwoColumns {
                HStack(alignment: .top, spacing: 16) {
                    ScrollView {
                        VStack(spacing: 12) {
                            stageViewportCard(meta: meta, maxStageHeight: previewMaxHeight)
                            toolsCard(meta: meta)
                        }
                        .padding(.vertical, 16)
                        .padding(.leading, 20)
                    }
                    .scrollDisabled(isHoldingTimeline)
                    .frame(maxWidth: .infinity)

                    scrollsToResult {
                        inspector
                            .padding(.vertical, 16)
                            .padding(.trailing, 20)
                    }
                    .safeAreaInset(edge: .bottom, spacing: 0) { createBar }
                    .frame(width: inspectorWidth)
                }
            } else {
                scrollsToResult {
                    VStack(spacing: 12) {
                        stageViewportCard(meta: meta, maxStageHeight: previewMaxHeight)
                        toolsCard(meta: meta)
                        inspector
                    }
                    .frame(maxWidth: 680)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                    .frame(maxWidth: .infinity)
                }
                .safeAreaInset(edge: .bottom, spacing: 0) { createBar }
            }
        }
    }

    private var inspector: some View {
        StudioInspectorView(viewModel: viewModel, onSendToAndroid: onSendToAndroid)
    }

    private var createBar: some View {
        StudioCreateBar(viewModel: viewModel, recentStore: recentStore)
    }

    /// Brings the finished Live Photo, or an error, into view.
    private func scrollsToResult<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        let content = content()
        return ScrollViewReader { proxy in
            ScrollView { content }
                .scrollDisabled(isHoldingTimeline)
                .onChange(of: viewModel.lastResult?.photoURL) { newValue in
                    guard newValue != nil else { return }
                    withAnimation(reduceMotion ? nil : .default) {
                        proxy.scrollTo(StudioInspectorView.resultID, anchor: .top)
                    }
                }
        }
    }

    // MARK: - Stage Viewport & Authentic Lock Screen Overlay

    private func stageViewportCard(meta: StudioVideoMetadata, maxStageHeight: CGFloat) -> some View {
        VStack(spacing: 12) {
            HStack(spacing: 10) {
                Picker(L10n.tr("studio.preview.mode"), selection: $viewModel.previewMode) {
                    Text(L10n.tr("studio.preview.original")).tag(StudioPreviewMode.original)
                    Text(L10n.tr("studio.preview.lockScreen")).tag(StudioPreviewMode.lockScreen)
                }
                .pickerStyle(.segmented)

                if viewModel.previewMode == .lockScreen {
                    Button {
                        showSafeAreaGuides.toggle()
                    } label: {
                        Image(systemName: "rectangle.dashed")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(showSafeAreaGuides ? Color.accentColor : Color.secondary)
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(L10n.tr("studio.preview.safeArea"))
                }

                Button {
                    isShowingFullscreen = true
                } label: {
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                        .font(.subheadline.weight(.semibold))
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel(L10n.tr("studio.fullscreen.open"))
            }

            ZStack {
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(Color(uiColor: .tertiarySystemGroupedBackground))

                ZStack {
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 30 : 14, style: .continuous)
                        .fill(Color.black)

                    if viewModel.previewImage != nil {
                        StudioStage(
                            viewModel: viewModel,
                            player: viewModel.player,
                            isAdjustable: viewModel.tool == .framing && !viewModel.losslessPassthrough,
                            showingOriginal: isComparingOriginal,
                            onHold: hold
                        )
                    } else {
                        VStack(spacing: 8) {
                            ProgressView()
                                .tint(.white)
                            Text(L10n.tr("studio.preview.loading"))
                                .font(.caption)
                                .foregroundStyle(Color.white.opacity(0.8))
                        }
                    }

                    if viewModel.previewMode == .lockScreen {
                        lockScreenClockOverlay
                        if showSafeAreaGuides { lockScreenSafeAreaOverlay }
                    }

                    if viewModel.isUpdatingPreview || viewModel.isPreparingPlayback {
                        VStack {
                            HStack {
                                Spacer()
                                ProgressView()
                                    .tint(.white)
                                    .padding(8)
                                    .background(Color.black.opacity(0.45))
                                    .clipShape(Circle())
                            }
                            Spacer()
                        }
                        .padding(12)
                    }
                }
                .aspectRatio(
                    viewModel.previewMode == .lockScreen ? (ClipEdit.canvas.width / ClipEdit.canvas.height) : min(max(shownRatio, 0.56), 1.85),
                    contentMode: .fit
                )
                .frame(maxHeight: maxStageHeight)
                .clipShape(RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 30 : 14, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 30 : 14, style: .continuous)
                        .stroke(
                            viewModel.previewMode == .lockScreen
                                ? Color.primary.opacity(0.22)
                                : Color.clear,
                            lineWidth: 1.5
                        )
                )
                .padding(.vertical, 10)
                .padding(.horizontal, 12)
            }
            .overlay(alignment: .bottomLeading) {
                if viewModel.isVisuallyEdited {
                    Label(L10n.tr("studio.preview.compareOriginal"), systemImage: "rectangle.lefthalf.inset.filled")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(isComparingOriginal ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.ultraThinMaterial))
                        .foregroundStyle(isComparingOriginal ? Color.white : Color.primary)
                        .clipShape(Capsule())
                        .padding(10)
                        .highPriorityGesture(
                            DragGesture(minimumDistance: 0)
                                .updating($isComparingOriginal) { _, active, _ in active = true }
                        )
                }
            }
            .frame(maxWidth: .infinity)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: viewModel.previewMode)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(
                viewModel.previewMode == .lockScreen
                    ? L10n.tr("studio.preview.a11yLockScreen", formatTime(viewModel.keyframeSec))
                    : L10n.tr("studio.preview.a11yOriginal", formatTime(viewModel.keyframeSec))
            )

            HStack(spacing: 4) {
                PreviewButtons(viewModel: viewModel, player: viewModel.player)
                Text(videoLine(meta))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .trailing)
            }
        }
        .quietCard()
    }

    private var lockScreenClockOverlay: some View {
        VStack(spacing: 0) {
            Capsule()
                .fill(Color.black.opacity(0.82))
                .frame(width: 68, height: 18)
                .padding(.top, 10)

            VStack(spacing: 2) {
                Text(Self.lockScreenDateString)
                    .font(.system(size: 13, weight: .semibold, design: .rounded))
                    .foregroundStyle(Color.white.opacity(0.92))
                    .shadow(color: .black.opacity(0.45), radius: 3, y: 1)

                Text(Self.lockScreenTimeString)
                    .font(.system(size: 46, weight: .bold, design: .rounded))
                    .minimumScaleFactor(0.45)
                    .lineLimit(1)
                    .foregroundStyle(Color.white)
                    .shadow(color: .black.opacity(0.45), radius: 5, y: 2)
                    .padding(.horizontal, 12)
            }
            .padding(.top, 14)

            Spacer()

            HStack {
                Image(systemName: "flashlight.off.fill")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Color.white)
                    .frame(width: 36, height: 36)
                    .background(Color.black.opacity(0.4))
                    .clipShape(Circle())
                Spacer()
                Image(systemName: "camera.fill")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Color.white)
                    .frame(width: 36, height: 36)
                    .background(Color.black.opacity(0.4))
                    .clipShape(Circle())
            }
            .padding(.horizontal, 26)
            .padding(.bottom, 16)

            Capsule()
                .fill(Color.white.opacity(0.88))
                .frame(width: 82, height: 4)
                .padding(.bottom, 8)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private var lockScreenSafeAreaOverlay: some View {
        GeometryReader { geo in
            VStack(spacing: 0) {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Color.yellow.opacity(0.08))
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(Color.yellow.opacity(0.75), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                    )
                    .frame(width: geo.size.width * 0.78, height: geo.size.height * 0.22)
                    .padding(.top, geo.size.height * 0.09)

                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(Color.white.opacity(0.06))
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(Color.white.opacity(0.55), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                    )
                    .frame(width: geo.size.width * 0.82, height: geo.size.height * 0.11)
                    .padding(.top, 8)

                Spacer()

                HStack {
                    Circle()
                        .fill(Color.white.opacity(0.08))
                        .overlay(Circle().strokeBorder(Color.white.opacity(0.65), style: StrokeStyle(lineWidth: 1, dash: [4, 3])))
                        .frame(width: 40, height: 40)
                    Spacer()
                    Circle()
                        .fill(Color.white.opacity(0.08))
                        .overlay(Circle().strokeBorder(Color.white.opacity(0.65), style: StrokeStyle(lineWidth: 1, dash: [4, 3])))
                        .frame(width: 40, height: 40)
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 26)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func fullscreenInspectSheet(meta: StudioVideoMetadata) -> some View {
        ZStack {
            Color.black.ignoresSafeArea()

            VStack(spacing: 14) {
                HStack(spacing: 12) {
                    if let report = viewModel.readiness {
                        Label("\(report.verdict.label) · \(report.score)", systemImage: report.verdict.symbolName)
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(report.verdict.color)
                    }

                    Spacer(minLength: 8)

                    Button {
                        isShowingFullscreen = false
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.title2)
                            .foregroundStyle(Color.white.opacity(0.85))
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(L10n.tr("studio.fullscreen.close"))
                }
                .padding(.horizontal, 18)

                Picker(L10n.tr("studio.preview.mode"), selection: $viewModel.previewMode) {
                    Text(L10n.tr("studio.preview.original")).tag(StudioPreviewMode.original)
                    Text(L10n.tr("studio.preview.lockScreen")).tag(StudioPreviewMode.lockScreen)
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 320)
                .padding(.horizontal, 18)

                Spacer(minLength: 4)

                ZStack {
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 36 : 16, style: .continuous)
                        .fill(Color.black)

                    if viewModel.previewImage != nil {
                        StudioStage(viewModel: viewModel, player: viewModel.player)
                    } else {
                        ProgressView().tint(.white)
                    }

                    if viewModel.previewMode == .lockScreen {
                        lockScreenClockOverlay
                        if showSafeAreaGuides { lockScreenSafeAreaOverlay }
                    }
                }
                .aspectRatio(
                    viewModel.previewMode == .lockScreen ? (ClipEdit.canvas.width / ClipEdit.canvas.height) : min(max(shownRatio, 0.56), 1.85),
                    contentMode: .fit
                )
                .clipShape(RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 36 : 16, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 36 : 16, style: .continuous)
                        .stroke(Color.white.opacity(viewModel.previewMode == .lockScreen ? 0.28 : 0.1), lineWidth: 1.5)
                )
                .padding(.horizontal, 20)

                Spacer(minLength: 4)

                Text("\(viewModel.shownSize.width)×\(viewModel.shownSize.height) · \(L10n.tr("studio.meta.fps", meta.fps)) · \(formatTime(viewModel.durationSec)) · \(formatTime(viewModel.keyframeSec))")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Color.white.opacity(0.75))
                    .padding(.bottom, 14)
            }
        }
        .preferredColorScheme(.dark)
    }

    private var shownRatio: CGFloat { CGFloat(viewModel.shownSize.width) / CGFloat(max(1, viewModel.shownSize.height)) }

    private func videoLine(_ meta: StudioVideoMetadata) -> String {
        var parts = [
            "\(viewModel.shownSize.width)×\(viewModel.shownSize.height)",
            L10n.tr("studio.meta.fps", meta.fps),
            meta.codec.uppercased(),
            formatTime(meta.durationSec)
        ]
        if meta.isHDR { parts.append("HDR") }
        if meta.hasAudio { parts.append(L10n.tr("studio.meta.audio")) }
        return parts.joined(separator: " · ")
    }

    // MARK: - Timeline Trimmer Card

    private func toolsCard(meta: StudioVideoMetadata) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 0) {
                Picker(L10n.tr("studio.tool.title"), selection: $viewModel.tool) {
                    Text(L10n.tr("studio.timeline.title")).tag(StudioTool.timeline)
                    Text(L10n.tr("studio.tool.framing")).tag(StudioTool.framing)
                    Text(L10n.tr("studio.tool.motion")).tag(StudioTool.motion)
                }
                .pickerStyle(.segmented)
                switch viewModel.tool {
                case .timeline: HelpTip("xypad.help")
                case .framing: HelpTip("studio.tool.framingHelp")
                case .motion: HelpTip("studio.tool.motionHelp")
                }
            }

            switch viewModel.tool {
            case .timeline:
                timelineTools(meta: meta)
            case .framing:
                adjustments { StudioFramingView(viewModel: viewModel, onHold: hold) }
            case .motion:
                adjustments {
                    StudioMotionView(viewModel: viewModel, player: viewModel.player, onHold: hold)
                }
            }
        }
        .quietCard()
    }

    private func hold(_ isHeld: Bool) {
        isHoldingTimeline = isHeld
        viewModel.setHolding(isHeld)
    }

    /// "Keep original video" copies the video as it is, so nothing here applies to it.
    private func adjustments<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if viewModel.losslessPassthrough {
                Text(L10n.tr("studio.tool.keepsOriginal"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            content()
                .disabled(viewModel.losslessPassthrough || viewModel.isCreating)
                .opacity(viewModel.losslessPassthrough ? 0.45 : 1)
        }
    }

    private func timelineTools(meta: StudioVideoMetadata) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            // 1. Start and end, right below the picture so the live frame stays in sight
            ClipTrimmer(
                trim: ClipTrim(
                    total: viewModel.totalDurationSec,
                    minLength: viewModel.minClipDurationSec,
                    maxLength: viewModel.maxClipDurationSec,
                    fps: meta.fps
                ),
                span: ClipTrim.Span(start: viewModel.startSec, end: viewModel.startSec + viewModel.durationSec),
                coverSec: viewModel.keyframeSec,
                filmstrip: viewModel.filmstrip,
                waveform: viewModel.removesSound ? [] : viewModel.waveform,
                isIdeal: viewModel.isDurationIdeal,
                onChange: { viewModel.updateRange($0, moving: $1) },
                onHold: holdTimeline
            )

            if viewModel.canFindMoment { momentRow }

            // 2. Cover Frame slider with single-frame step buttons
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(L10n.tr("studio.timeline.cover"))
                        .font(.subheadline.weight(.medium))
                    Spacer()
                    Button { viewModel.stepMainFrame(by: -1) } label: {
                        Image(systemName: "chevron.left")
                            .font(.caption.weight(.bold))
                            .frame(width: 32, height: 28)
                            .background(Color(uiColor: .tertiarySystemGroupedBackground))
                            .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.accentColor)
                    .accessibilityLabel(L10n.tr("studio.timeline.framePrev"))
                    Text("\(formatTime(viewModel.keyframeSec)) (+\(String(format: "%.2fs", max(0, viewModel.keyframeSec - viewModel.startSec))))")
                        .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                        .foregroundStyle(.secondary)
                    Button { viewModel.stepMainFrame(by: 1) } label: {
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.bold))
                            .frame(width: 32, height: 28)
                            .background(Color(uiColor: .tertiarySystemGroupedBackground))
                            .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.accentColor)
                    .accessibilityLabel(L10n.tr("studio.timeline.frameNext"))
                }
                Slider(
                    value: Binding(
                        get: { viewModel.keyframeSec },
                        set: { viewModel.updateKeyframe($0) }
                    ),
                    in: viewModel.startSec...max(viewModel.startSec + 0.05, viewModel.startSec + viewModel.durationSec),
                    onEditingChanged: holdTimeline
                )
                .tint(Color(uiColor: .systemYellow))
                .accessibilityLabel(L10n.tr("studio.timeline.coverA11y"))
                .accessibilityValue(formatTime(viewModel.keyframeSec))
            }

            // 3. 2D X-Y Live Animation Pad (one-finger Duration + Cover Frame control)
            LiveAnimationXYPad(
                durationSec: viewModel.durationSec,
                minDurationSec: viewModel.minClipDurationSec,
                maxDurationSec: min(3.5, viewModel.maxClipDurationSec),
                keyframeOffsetSec: max(0, viewModel.keyframeSec - viewModel.startSec),
                fps: meta.fps,
                onDragChanged: { nextDur, nextOffset in
                    viewModel.updateDurationAndKeyframe(duration: nextDur, keyframeOffset: nextOffset)
                },
                onApplyPreset: { nextDur, nextOffset in
                    viewModel.updateDurationAndKeyframe(duration: nextDur, keyframeOffset: nextOffset)
                },
                onHold: holdTimeline
            )
        }
    }

    /// Always as high as its button, so the note can come and go without moving the page.
    private var momentRow: some View {
        HStack(spacing: 0) {
            Button {
                viewModel.findBestMoment()
            } label: {
                Text(L10n.tr(viewModel.isFindingMoment ? "studio.moment.searching" : "studio.moment.find"))
                    .font(.subheadline)
                    .fixedSize()
                    .frame(minHeight: 44)
            }
            .disabled(viewModel.isFindingMoment || viewModel.isCreating)
            HelpTip("studio.moment.help")
            Text(viewModel.momentNote ?? "")
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .frame(height: 44)
    }

    private func holdTimeline(_ isHeld: Bool) {
        hold(isHeld)
        viewModel.setScrubbing(isHeld)
    }

    // MARK: - Formatting Helpers

    private func formatTime(_ seconds: Double) -> String {
        ClipTrim.timeText(seconds)
    }

    private static var lockScreenTimeString: String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm"
        return formatter.string(from: Date())
    }

    private static var lockScreenDateString: String {
        let formatter = DateFormatter()
        formatter.setLocalizedDateFormatFromTemplate("MMMMdEEEE")
        return formatter.string(from: Date())
    }
}

/// Play and loop, below the stage.
private struct PreviewButtons: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var player: StudioPlayer

    private var isPlaying: Bool { player.isPlaying || viewModel.isPreparingPlayback }

    var body: some View {
        HStack(spacing: 0) {
            Button { viewModel.togglePlayback() } label: {
                Image(systemName: isPlaying ? "stop.fill" : "play.fill")
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel(L10n.tr(isPlaying ? "preview.stop" : "preview.play"))
            Button { viewModel.toggleLoop() } label: {
                Image(systemName: "repeat")
                    .foregroundStyle(player.loops ? Color.accentColor : Color.secondary)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel(L10n.tr("preview.loop"))
            .accessibilityAddTraits(player.loops ? .isSelected : [])
        }
        .disabled(viewModel.isCreating)
    }
}
