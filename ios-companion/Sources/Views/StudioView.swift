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
                ToolbarItemGroup(placement: .navigationBarTrailing) {
                    Button(role: .destructive) {
                        viewModel.resetWorkspace()
                    } label: {
                        Label(L10n.tr("studio.menu.close"), systemImage: "xmark.circle")
                    }
                    .accessibilityLabel(L10n.tr("studio.menu.close"))

                    Menu {
                        Button {
                            viewModel.isPickingFromPhotos = true
                        } label: {
                            Label(L10n.tr("studio.menu.photos"), systemImage: "photo.on.rectangle")
                        }
                        Button {
                            viewModel.isPickingFromFiles = true
                        } label: {
                            Label(L10n.tr("studio.menu.files"), systemImage: "folder")
                        }
                        Divider()
                        Button(role: .destructive) {
                            viewModel.resetWorkspace()
                        } label: {
                            Label(L10n.tr("studio.menu.close"), systemImage: "xmark.circle")
                        }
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
                        Task { await viewModel.loadPickedVideo(from: payload.url, displayTitle: payload.title) }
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
                        Task { await viewModel.loadPickedVideo(from: payload.url, displayTitle: payload.title) }
                    case .failure(let error):
                        viewModel.handlePickFailure(error.localizedDescription)
                    }
                },
                onCancel: {
                    viewModel.isPickingFromFiles = false
                }
            )
        }
        .fullScreenCover(isPresented: $isShowingFullscreen) {
            if let meta = viewModel.metadata {
                fullscreenInspectSheet(meta: meta)
            }
        }
    }

    // MARK: - Empty Landing State

    private var emptyLandingView: some View {
        ScrollView {
            VStack(spacing: 22) {
                Spacer(minLength: horizontalSizeClass == .regular ? 36 : 16)

                ZStack {
                    Circle()
                        .fill(
                            LinearGradient(
                                colors: [Color.blue.opacity(0.18), Color.indigo.opacity(0.08)],
                                startPoint: .topLeading,
                                endPoint: .bottomTrailing
                            )
                        )
                        .frame(width: 96, height: 96)
                    Image(systemName: "livephoto")
                        .font(.system(size: 46, weight: .medium))
                        .foregroundStyle(Color.blue)
                }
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
                            viewModel.isPickingFromPhotos = true
                        } label: {
                            Label(L10n.tr("studio.empty.choosePhotos"), systemImage: "video.badge.plus")
                                .font(.headline)
                                .frame(maxWidth: .infinity)
                                .frame(minHeight: 52)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.blue)

                        Button {
                            viewModel.isPickingFromFiles = true
                        } label: {
                            Label(L10n.tr("studio.empty.chooseFiles"), systemImage: "folder.badge.plus")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity)
                                .frame(minHeight: 48)
                        }
                        .buttonStyle(.bordered)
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

                VStack(alignment: .leading, spacing: 12) {
                    featureRow(
                        icon: "sparkles.rectangle.stack.fill",
                        tint: .blue,
                        title: L10n.tr("studio.feature.lossless.title"),
                        detail: L10n.tr("studio.feature.lossless.detail")
                    )
                    Divider()
                    featureRow(
                        icon: "lock.iphone",
                        tint: .indigo,
                        title: L10n.tr("studio.feature.metadata.title"),
                        detail: L10n.tr("studio.feature.metadata.detail")
                    )
                    Divider()
                    featureRow(
                        icon: "qrcode",
                        tint: .green,
                        title: L10n.tr("studio.feature.android.title"),
                        detail: L10n.tr("studio.feature.android.detail")
                    )
                }
                .padding(16)
                .frame(maxWidth: 480)
                .background(Color(uiColor: .secondarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))

                Spacer(minLength: 24)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            .frame(maxWidth: .infinity)
        }
    }

    private func featureRow(icon: String, tint: Color, title: String, detail: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: icon)
                .font(.title3)
                .foregroundStyle(tint)
                .frame(width: 28, alignment: .center)
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(.subheadline.weight(.semibold))
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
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
                HStack(alignment: .top, spacing: 18) {
                    ScrollView {
                        VStack(spacing: 16) {
                            stageViewportCard(meta: meta, maxStageHeight: previewMaxHeight)
                            timelineTrimmerCard(meta: meta)
                        }
                        .padding(.vertical, 16)
                        .padding(.leading, 20)
                        .padding(.trailing, 2)
                    }
                    .frame(maxWidth: .infinity)

                    ScrollView {
                        StudioInspectorView(
                            viewModel: viewModel,
                            recentStore: recentStore,
                            onSendToAndroid: onSendToAndroid
                        )
                        .padding(.vertical, 16)
                        .padding(.trailing, 20)
                        .padding(.leading, 2)
                    }
                    .frame(width: inspectorWidth)
                }
            } else {
                ScrollView {
                    VStack(spacing: 16) {
                        stageViewportCard(meta: meta, maxStageHeight: previewMaxHeight)
                        timelineTrimmerCard(meta: meta)
                        StudioInspectorView(
                            viewModel: viewModel,
                            recentStore: recentStore,
                            onSendToAndroid: onSendToAndroid
                        )
                    }
                    .frame(maxWidth: 680)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                    .frame(maxWidth: .infinity)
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

                Button {
                    isShowingFullscreen = true
                } label: {
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                        .font(.subheadline.weight(.semibold))
                        .frame(width: 34, height: 32)
                }
                .buttonStyle(.bordered)
                .accessibilityLabel(L10n.tr("studio.fullscreen.open"))
            }

            ZStack {
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(Color(uiColor: .tertiarySystemGroupedBackground))

                ZStack {
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 30 : 14, style: .continuous)
                        .fill(Color.black)

                    if let image = viewModel.previewImage {
                        Image(uiImage: image)
                            .resizable()
                            .aspectRatio(contentMode: viewModel.previewMode == .lockScreen ? .fill : .fit)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .clipped()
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
                    }

                    if viewModel.isUpdatingPreview {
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
                    viewModel.previewMode == .lockScreen ? (9.0 / 19.5) : min(max(meta.aspectRatio, 0.56), 1.85),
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
            .frame(maxWidth: .infinity)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: viewModel.previewMode)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(
                viewModel.previewMode == .lockScreen
                    ? L10n.tr("studio.preview.a11yLockScreen", formatTime(viewModel.keyframeSec))
                    : L10n.tr("studio.preview.a11yOriginal", formatTime(viewModel.keyframeSec))
            )

            // Video technical metadata strip
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    metaChip(icon: "aspectratio", text: "\(meta.width)×\(meta.height)")
                    metaChip(icon: "speedometer", text: L10n.tr("studio.meta.fps", meta.fps))
                    metaChip(icon: "film", text: meta.codec.uppercased())
                    metaChip(icon: "clock", text: formatTime(meta.durationSec))
                    if meta.isHDR {
                        metaChip(icon: "sun.max.fill", text: "HDR", tint: .orange)
                    }
                    if meta.hasAudio {
                        metaChip(icon: "speaker.wave.2.fill", text: L10n.tr("studio.meta.audio"))
                    }
                }
            }
        }
        .padding(15)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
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

    private func fullscreenInspectSheet(meta: StudioVideoMetadata) -> some View {
        let verdict = viewModel.readiness?.verdict ?? .pass
        let verdictColor: Color = verdict == .pass ? .green : (verdict == .risk ? .orange : .red)

        return ZStack {
            Color.black.ignoresSafeArea()

            VStack(spacing: 14) {
                HStack(spacing: 12) {
                    if let report = viewModel.readiness {
                        Label("\(verdict.label) · \(report.score)", systemImage: verdict.symbolName)
                            .font(.caption.weight(.bold).monospacedDigit())
                            .foregroundStyle(verdictColor)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(verdictColor.opacity(0.18))
                            .clipShape(Capsule())
                    }

                    Spacer(minLength: 8)

                    Picker(L10n.tr("studio.preview.mode"), selection: $viewModel.previewMode) {
                        Text(L10n.tr("studio.preview.original")).tag(StudioPreviewMode.original)
                        Text(L10n.tr("studio.preview.lockScreen")).tag(StudioPreviewMode.lockScreen)
                    }
                    .pickerStyle(.segmented)
                    .frame(maxWidth: 240)

                    Button {
                        isShowingFullscreen = false
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.title2)
                            .foregroundStyle(Color.white.opacity(0.85))
                    }
                    .accessibilityLabel(L10n.tr("studio.fullscreen.close"))
                }
                .padding(.horizontal, 18)
                .padding(.top, 10)

                Spacer(minLength: 4)

                ZStack {
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 36 : 16, style: .continuous)
                        .fill(Color.black)

                    if let image = viewModel.previewImage {
                        Image(uiImage: image)
                            .resizable()
                            .aspectRatio(contentMode: viewModel.previewMode == .lockScreen ? .fill : .fit)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .clipped()
                    } else {
                        ProgressView().tint(.white)
                    }

                    if viewModel.previewMode == .lockScreen {
                        lockScreenClockOverlay
                    }
                }
                .aspectRatio(
                    viewModel.previewMode == .lockScreen ? (9.0 / 19.5) : min(max(meta.aspectRatio, 0.56), 1.85),
                    contentMode: .fit
                )
                .clipShape(RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 36 : 16, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 36 : 16, style: .continuous)
                        .stroke(Color.white.opacity(viewModel.previewMode == .lockScreen ? 0.28 : 0.1), lineWidth: 1.5)
                )
                .padding(.horizontal, 20)

                Spacer(minLength: 4)

                Text("\(meta.width)×\(meta.height) · \(L10n.tr("studio.meta.fps", meta.fps)) · \(formatTime(viewModel.durationSec)) · \(formatTime(viewModel.keyframeSec))")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Color.white.opacity(0.75))
                    .padding(.bottom, 14)
            }
        }
        .preferredColorScheme(.dark)
    }

    private func metaChip(icon: String, text: String, tint: Color = .secondary) -> some View {
        HStack(spacing: 4) {
            Image(systemName: icon)
                .font(.caption2)
                .foregroundStyle(tint)
            Text(text)
                .font(.caption2.weight(.semibold).monospacedDigit())
                .foregroundStyle(.primary)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 5)
        .background(Color(uiColor: .tertiarySystemGroupedBackground))
        .clipShape(Capsule())
    }

    // MARK: - Timeline Trimmer Card

    private func timelineTrimmerCard(meta: StudioVideoMetadata) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label(L10n.tr("studio.timeline.title"), systemImage: "timeline.selection")
                    .font(.headline)
                Spacer()
                Text(
                    viewModel.isDurationIdeal
                        ? L10n.tr("studio.timeline.idealBadge")
                        : L10n.tr("studio.timeline.suggestedBadge")
                )
                .font(.caption2.weight(.bold))
                .foregroundStyle(viewModel.isDurationIdeal ? Color.green : Color.orange)
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .background((viewModel.isDurationIdeal ? Color.green : Color.orange).opacity(0.14))
                .clipShape(Capsule())
            }

            // 2D X-Y Live Animation Pad (one-finger Duration + Cover Frame control)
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
                }
            )

            Divider()

            // 1. Start slider
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(L10n.tr("studio.timeline.start"))
                        .font(.subheadline.weight(.medium))
                    Spacer()
                    Text(formatTime(viewModel.startSec))
                        .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                Slider(
                    value: Binding(
                        get: { viewModel.startSec },
                        set: { viewModel.updateStart($0) }
                    ),
                    in: 0...max(0.01, viewModel.maxStartSec)
                )
                .tint(.blue)
                .disabled(viewModel.maxStartSec < 0.02)
                .accessibilityLabel(L10n.tr("studio.timeline.startA11y"))
                .accessibilityValue(formatTime(viewModel.startSec))
            }

            // 2. Duration slider
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(L10n.tr("studio.timeline.duration"))
                        .font(.subheadline.weight(.medium))
                    Spacer()
                    Text(String(format: "%.2fs", viewModel.durationSec))
                        .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                        .foregroundStyle(viewModel.isDurationIdeal ? Color.green : Color.orange)
                }
                Slider(
                    value: Binding(
                        get: { viewModel.durationSec },
                        set: { viewModel.updateDuration($0) }
                    ),
                    in: viewModel.minClipDurationSec...max(viewModel.minClipDurationSec + 0.05, viewModel.maxClipDurationSec)
                )
                .tint(viewModel.isDurationIdeal ? .green : .orange)
                .disabled(meta.durationSec <= 0.55)
                .accessibilityLabel(L10n.tr("studio.timeline.durationA11y"))
                .accessibilityValue(L10n.tr("studio.timeline.durationSeconds", viewModel.durationSec))
            }

            // 3. Cover Frame slider
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Label(L10n.tr("studio.timeline.cover"), systemImage: "star.fill")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(Color.orange)
                    Spacer()
                    Text("\(formatTime(viewModel.keyframeSec)) (+\(String(format: "%.2fs", max(0, viewModel.keyframeSec - viewModel.startSec))))")
                        .font(.system(.caption, design: .monospaced).weight(.semibold))
                        .foregroundStyle(Color.orange)
                }
                Slider(
                    value: Binding(
                        get: { viewModel.keyframeSec },
                        set: { viewModel.updateKeyframe($0) }
                    ),
                    in: viewModel.startSec...max(viewModel.startSec + 0.05, viewModel.startSec + viewModel.durationSec)
                )
                .tint(.orange)
                .accessibilityLabel(L10n.tr("studio.timeline.coverA11y"))
                .accessibilityValue(formatTime(viewModel.keyframeSec))
            }
        }
        .padding(16)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    // MARK: - Formatting Helpers

    private func formatTime(_ seconds: Double) -> String {
        let clamped = max(0, seconds)
        let mins = Int(clamped) / 60
        let secs = clamped - Double(mins * 60)
        return String(format: "%02d:%05.2f", mins, secs)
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
