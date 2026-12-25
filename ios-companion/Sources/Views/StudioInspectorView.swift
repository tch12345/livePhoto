import SwiftUI
import UIKit

/// Lock Screen Readiness inspector, transparent Auto-Adjust controls, encoding mode switch,
/// primary Create CTA, and post-creation sharing banner.
struct StudioInspectorView: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var recentStore: RecentStore
    let onSendToAndroid: (URL, URL, String) -> Void

    var body: some View {
        VStack(spacing: 14) {
            if let report = viewModel.readiness {
                readinessCard(report: report)
            }

            outputModeCard

            if let errorMessage = viewModel.errorMessage {
                errorCard(errorMessage)
            }

            primaryCreateSection

            if let result = viewModel.lastResult {
                postCreateCard(result: result)
            }
        }
    }

    // MARK: - Lock Screen Readiness Card

    private func readinessCard(report: WallpaperReadinessReport) -> some View {
        let scoreColor: Color = report.ready
            ? Color.green
            : (report.score >= 60 ? Color.orange : Color.red)

        return VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 12) {
                ZStack {
                    Circle()
                        .stroke(scoreColor.opacity(0.22), lineWidth: 5)
                    Circle()
                        .trim(from: 0, to: CGFloat(max(0, min(100, report.score))) / 100.0)
                        .stroke(scoreColor, style: StrokeStyle(lineWidth: 5, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                    Text("\(report.score)")
                        .font(.subheadline.weight(.bold).monospacedDigit())
                        .foregroundStyle(scoreColor)
                }
                .frame(width: 48, height: 48)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("锁屏适配评分 \(report.score) 分 / Lock Screen readiness score \(report.score) out of 100")

                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Image(systemName: report.ready ? "checkmark.seal.fill" : "exclamationmark.triangle.fill")
                            .foregroundStyle(report.ready ? Color.green : Color.orange)
                        Text(report.ready ? "锁屏壁纸已达标" : "建议一键适配锁屏")
                            .font(.headline)
                            .foregroundStyle(Color.primary)
                    }
                    Text(
                        report.ready
                            ? "Ready for Lock Screen · 输出 \(report.outputWidth)×\(report.outputHeight) · \(Int(report.outputFPS.rounded()))fps"
                            : "Needs Lock Screen adjustment for reliable motion"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }

            Divider()

            VStack(alignment: .leading, spacing: 9) {
                ForEach(report.checks) { item in
                    checkRow(item)
                }
            }

            if let plan = viewModel.autoAdjustPlan, plan.hasChanges {
                Divider()
                VStack(alignment: .leading, spacing: 8) {
                    Text("自动适配将调整以下参数 / Auto-Adjust will apply:")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)

                    ForEach(plan.changes) { change in
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(change.labelCN)
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.primary)
                            Spacer(minLength: 4)
                            Text("\(change.beforeValue) → \(change.afterValue)")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(Color.blue)
                                .multilineTextAlignment(.trailing)
                        }
                    }

                    Button {
                        viewModel.applyAutoAdjust()
                    } label: {
                        Label("一键自动适配锁屏 / Auto-Adjust for Lock Screen", systemImage: "wand.and.stars")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity)
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.indigo)
                }
            } else if viewModel.autoAdjustBannerVisible {
                HStack(spacing: 6) {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(Color.green)
                    Text("已按锁屏最佳参数自动适配 / Optimized for Lock Screen")
                        .font(.caption)
                        .foregroundStyle(Color.green)
                }
            }
        }
        .padding(16)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private func checkRow(_ item: WallpaperCheckItem) -> some View {
        let iconName: String
        let iconColor: Color
        switch item.status {
        case .pass:
            iconName = "checkmark.circle.fill"
            iconColor = Color.green
        case .warn:
            iconName = "exclamationmark.triangle.fill"
            iconColor = Color.orange
        case .fail:
            iconName = "xmark.octagon.fill"
            iconColor = Color.red
        }

        return HStack(alignment: .top, spacing: 9) {
            Image(systemName: iconName)
                .font(.subheadline)
                .foregroundStyle(iconColor)
                .frame(width: 20, alignment: .center)
                .padding(.top, 1)

            VStack(alignment: .leading, spacing: 2) {
                Text("\(item.titleCN) · \(item.titleEN)")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.primary)
                Text(item.detailCN)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
    }

    // MARK: - Output Mode Toggle Card

    private var outputModeCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Toggle(isOn: $viewModel.losslessPassthrough) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("保留原视频流（无损直通）")
                        .font(.subheadline.weight(.semibold))
                    Text("Keep Original Video Stream (Passthrough)")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
            }
            .tint(.blue)

            Text(
                viewModel.willReencodeForLockScreen
                    ? "当前将单次高质量编码为锁屏兼容 HEVC（封面仍保持 100% 原始分辨率，不降清晰度）。\nWill encode video once to Lock-Screen-safe HEVC while keeping the full-res still."
                    : "当前使用 H.264/HEVC 无损直通封装，零重编码损耗，保留原始画质与 HDR。\nH.264/HEVC stream passes through untouched at 100% original quality."
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
        }
        .padding(15)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    // MARK: - Primary CTA & Progress

    private var primaryCreateSection: some View {
        VStack(spacing: 10) {
            if viewModel.isCreating {
                VStack(spacing: 10) {
                    ProgressView(value: viewModel.creationProgress, total: 1.0)
                        .progressViewStyle(.linear)
                        .tint(.blue)
                    HStack(spacing: 8) {
                        ProgressView()
                            .controlSize(.small)
                        Text(viewModel.creationStatus)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(16)
                .background(Color(uiColor: .secondarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
            } else {
                Button {
                    Task {
                        await viewModel.createAndSave(recentStore: recentStore)
                    }
                } label: {
                    Label("生成并存入相册 / Create & Save Live Photo", systemImage: "livephoto")
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .frame(minHeight: 50)
                }
                .buttonStyle(.borderedProminent)
                .tint(.blue)
                .disabled(viewModel.metadata == nil || viewModel.isProbing)
            }
        }
    }

    // MARK: - Post-Creation Success Card

    private func postCreateCard(result: StudioCreationResult) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: "checkmark.circle.fill")
                    .font(.title2)
                    .foregroundStyle(Color.green)
                VStack(alignment: .leading, spacing: 3) {
                    Text("已生成原生实况并存入相册")
                        .font(.headline)
                        .foregroundStyle(.primary)
                    Text("Saved to Photos · \(result.width)×\(result.height) · \(String(format: "%.2fs", result.durationSec)) · \(result.frameCount) 帧 · \(result.mode == "passthrough" ? "无损直通" : "HEVC 适配")")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }

            HStack(spacing: 10) {
                Button {
                    onSendToAndroid(result.photoURL, result.videoURL, result.title)
                } label: {
                    Label("发给安卓 (QR)", systemImage: "qrcode")
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(.green)

                Button {
                    viewModel.openPhotosApp()
                } label: {
                    Label("打开照片", systemImage: "photo.on.rectangle.angled")
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.bordered)
            }
        }
        .padding(16)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(Color.green.opacity(0.35), lineWidth: 1)
        )
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    // MARK: - Error Banner

    private func errorCard(_ message: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(Color.red)
                .font(.title3)
            Text(message)
                .font(.footnote)
                .foregroundStyle(Color.red)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(14)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}
