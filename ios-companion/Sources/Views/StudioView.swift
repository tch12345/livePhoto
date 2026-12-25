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
                    Menu {
                        Button {
                            viewModel.isPickingFromPhotos = true
                        } label: {
                            Label("从相册选视频 / Photos", systemImage: "photo.on.rectangle")
                        }
                        Button {
                            viewModel.isPickingFromFiles = true
                        } label: {
                            Label("从「文件」打开 / Files", systemImage: "folder")
                        }
                        Divider()
                        Button(role: .destructive) {
                            viewModel.resetWorkspace()
                        } label: {
                            Label("关闭当前视频 / Close Video", systemImage: "xmark.circle")
                        }
                    } label: {
                        Label("换视频", systemImage: "video.badge.plus")
                    }
                    .accessibilityLabel("更换视频 / Switch video")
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
                    Text("视频转锁屏实况壁纸")
                        .font(.title2.bold())
                        .multilineTextAlignment(.center)
                    Text("无需电脑 · 本机直接生成带三项锁屏元数据的原生实况照片\nTurn any video into an iPhone & iPad Lock Screen Live Photo on-device.")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: 460)

                if viewModel.isProbing {
                    VStack(spacing: 10) {
                        ProgressView()
                            .controlSize(.large)
                        Text("正在分析视频编码与帧率… / Inspecting video...")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .padding(20)
                } else {
                    VStack(spacing: 12) {
                        Button {
                            viewModel.isPickingFromPhotos = true
                        } label: {
                            Label("从相册选视频 / Choose from Photos", systemImage: "video.badge.plus")
                                .font(.headline)
                                .frame(maxWidth: .infinity)
                                .frame(minHeight: 52)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.blue)

                        Button {
                            viewModel.isPickingFromFiles = true
                        } label: {
                            Label("从「文件」或 U 盘打开 / Open from Files", systemImage: "folder.badge.plus")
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
                        title: "原画封面 + 无损直通",
                        detail: "H.264/HEVC 默认零重编码直出；超 4K 视频自动适配锁屏同时保留原画封面。"
                    )
                    Divider()
                    featureRow(
                        icon: "lock.iphone",
                        tint: .indigo,
                        title: "完整三项锁屏元数据",
                        detail: "自动写入 content.identifier、still-image-time 与逐帧 live-photo-info。"
                    )
                    Divider()
                    featureRow(
                        icon: "qrcode",
                        tint: .green,
                        title: "生成后一键发给安卓",
                        detail: "封装三星 SEFT + Google XMP 动态照片，安卓扫码直存无需 App。"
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

    // MARK: - Loaded Workspace (Adaptive Two-Column on iPad / Single-Column on iPhone)

    @ViewBuilder
    private func loadedWorkspace(meta: StudioVideoMetadata) -> some View {
        if horizontalSizeClass == .regular {
            HStack(alignment: .top, spacing: 20) {
                ScrollView {
                    VStack(spacing: 16) {
                        stageViewportCard(meta: meta)
                        timelineTrimmerCard(meta: meta)
                    }
                    .padding(.vertical, 16)
                    .padding(.leading, 20)
                    .padding(.trailing, 4)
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
                    .padding(.leading, 4)
                }
                .frame(width: 380)
            }
        } else {
            ScrollView {
                VStack(spacing: 16) {
                    stageViewportCard(meta: meta)
                    timelineTrimmerCard(meta: meta)
                    StudioInspectorView(
                        viewModel: viewModel,
                        recentStore: recentStore,
                        onSendToAndroid: onSendToAndroid
                    )
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
        }
    }

    // MARK: - Stage Viewport & Authentic Lock Screen Overlay

    private func stageViewportCard(meta: StudioVideoMetadata) -> some View {
        VStack(spacing: 12) {
            Picker("预览模式 / Preview Mode", selection: $viewModel.previewMode) {
                Text("原画 / Original").tag(StudioPreviewMode.original)
                Text("锁屏预览 / Lock Screen").tag(StudioPreviewMode.lockScreen)
            }
            .pickerStyle(.segmented)

            ZStack {
                RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 34 : 16, style: .continuous)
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
                        Text("正在加载封面帧…")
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
                viewModel.previewMode == .lockScreen ? (9.0 / 19.5) : min(max(meta.aspectRatio, 0.52), 1.85),
                contentMode: .fit
            )
            .frame(maxHeight: horizontalSizeClass == .regular ? 470 : 390)
            .clipShape(RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 34 : 16, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: viewModel.previewMode == .lockScreen ? 34 : 16, style: .continuous)
                    .stroke(
                        viewModel.previewMode == .lockScreen
                            ? Color.primary.opacity(0.18)
                            : Color.clear,
                        lineWidth: 2
                    )
            )
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: viewModel.previewMode)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(
                viewModel.previewMode == .lockScreen
                    ? "锁屏壁纸预览帧，封面时间 \(formatTime(viewModel.keyframeSec))"
                    : "原画封面帧预览，时间 \(formatTime(viewModel.keyframeSec))"
            )

            // Video technical metadata strip
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    metaChip(icon: "aspectratio", text: "\(meta.width)×\(meta.height)")
                    metaChip(icon: "speedometer", text: String(format: "%.0f fps", meta.fps))
                    metaChip(icon: "film", text: meta.codec.uppercased())
                    metaChip(icon: "clock", text: formatTime(meta.durationSec))
                    if meta.isHDR {
                        metaChip(icon: "sun.max.fill", text: "HDR", tint: .orange)
                    }
                    if meta.hasAudio {
                        metaChip(icon: "speaker.wave.2.fill", text: "Audio")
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
                    .font(.system(size: 54, weight: .bold, design: .rounded))
                    .foregroundStyle(Color.white)
                    .shadow(color: .black.opacity(0.45), radius: 5, y: 2)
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
                Label("时间轴与封面帧 / Timeline & Cover", systemImage: "timeline.selection")
                    .font(.headline)
                Spacer()
                Text(
                    viewModel.isDurationIdeal
                        ? "1.5–3.0s 黄金锁屏时长"
                        : "推荐 1.5–3.0s"
                )
                .font(.caption2.weight(.bold))
                .foregroundStyle(viewModel.isDurationIdeal ? Color.green : Color.orange)
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .background((viewModel.isDurationIdeal ? Color.green : Color.orange).opacity(0.14))
                .clipShape(Capsule())
            }

            // 1. Start slider
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text("起点 / Start")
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
                .accessibilityLabel("实况起点时间 / Clip start time")
                .accessibilityValue(formatTime(viewModel.startSec))
            }

            // 2. Duration slider
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text("时长 / Duration")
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
                .accessibilityLabel("实况片段时长 / Clip duration")
                .accessibilityValue(String(format: "%.2f seconds", viewModel.durationSec))
            }

            // 3. Cover Frame slider
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Label("封面帧 / Cover Frame", systemImage: "star.fill")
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
                .accessibilityLabel("封面静态照片帧 / Cover still frame")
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
        formatter.dateFormat = "M月d日 EEEE"
        return formatter.string(from: Date())
    }
}
