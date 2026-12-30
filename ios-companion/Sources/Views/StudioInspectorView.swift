import SwiftUI
import UIKit

/// The finished result, Lock Screen checks and encoding mode.
///
/// Checks that pass stay folded; problems are listed by themselves. The verdict is shown once,
/// in `StudioCreateBar`.
struct StudioInspectorView: View {
    @ObservedObject var viewModel: StudioViewModel
    let onSendToAndroid: (URL, URL, String) -> Void

    /// Scroll target used after a Live Photo has been created.
    static let resultID = "studio-result"

    @State private var showAppleAuditFlags = false

    var body: some View {
        VStack(spacing: 12) {
            if let errorMessage = viewModel.errorMessage {
                errorCard(errorMessage)
            }
            if let result = viewModel.lastResult {
                resultCard(result)
                    .id(Self.resultID)
            }
            if let report = viewModel.readiness {
                checksCard(report)
            }
            outputModeCard
        }
        .onChange(of: viewModel.lastResult?.photoURL) { _ in
            showAppleAuditFlags = viewModel.lastResult?.wallpaperReady == false
        }
    }

    // MARK: - Lock Screen Checks

    private func checksCard(_ report: WallpaperReadinessReport) -> some View {
        let problems = report.checks.filter { $0.status != .pass }
        let passed = report.checks.filter { $0.status == .pass }

        return VStack(alignment: .leading, spacing: 10) {
            ForEach(problems) { CheckProblemRow(item: $0) }

            // Nothing to fix once every check passes, even if the video will still be made smaller.
            if !problems.isEmpty, let plan = viewModel.autoAdjustPlan, plan.hasChanges {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(plan.changes) { change in
                        CheckValueRow(title: change.label, value: "\(change.beforeValue) → \(change.afterValue)")
                    }
                }
                Button {
                    viewModel.applyAutoAdjust()
                } label: {
                    Text(L10n.tr("autofix.button"))
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 32)
                }
                .buttonStyle(.bordered)
                .controlSize(.regular)
                .frame(minHeight: 44)
            }

            DisclosureGroup {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(passed) { CheckValueRow(title: $0.title, value: $0.detail) }
                }
                .padding(.top, 6)
            } label: {
                Text(L10n.tr("verdict.passed", passed.count))
                    .font(.subheadline)
                    .foregroundStyle(Color.primary)
                    .frame(minHeight: 32)
            }
        }
        .quietCard()
    }

    // MARK: - Output Mode

    private var outputModeCard: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let meta = viewModel.metadata {
                Text(videoLine(meta))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            SwitchRow(L10n.tr("studio.mode.title"), helpKey: "studio.mode.help", isOn: $viewModel.losslessPassthrough)
            Text(
                viewModel.willReencodeForLockScreen
                    ? L10n.tr("studio.mode.reencodeHint")
                    : L10n.tr("studio.mode.passthroughHint")
            )
            .font(.caption)
            .foregroundStyle(.secondary)

            if viewModel.isSmallVideo && !viewModel.activeEdit.changesSpeed {
                Text(L10n.tr("studio.smooth.smallHint"))
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .padding(.top, 6)
            }

            if viewModel.metadata?.hasAudio == true {
                Divider().padding(.top, 10)
                SwitchRow(L10n.tr("studio.mute.title"), helpKey: "studio.mute.help", isOn: Binding(
                    get: { viewModel.removesSound || !viewModel.canKeepSound }, set: { viewModel.removesSound = $0 }
                ))
                .disabled(!viewModel.canKeepSound)
            }
            if viewModel.metadata?.source.hasDateOrPlace == true {
                Divider().padding(.top, viewModel.metadata?.hasAudio == true ? 0 : 10)
                SwitchRow(L10n.tr("studio.keepInfo.title"), helpKey: "studio.keepInfo.help", isOn: $viewModel.keepsInfo)
            }
        }
        .disabled(viewModel.isCreating)
        .quietCard()
    }

    private func videoLine(_ meta: StudioVideoMetadata) -> String {
        var parts = [
            "\(viewModel.shownSize.width)×\(viewModel.shownSize.height)",
            L10n.tr("studio.meta.fps", meta.fps),
            meta.codec.uppercased(),
            ClipTrim.timeText(meta.durationSec)
        ]
        if meta.isHDR { parts.append("HDR") }
        if meta.hasAudio { parts.append(L10n.tr("studio.meta.audio")) }
        return parts.joined(separator: " · ")
    }

    // MARK: - Result

    private func resultCard(_ result: StudioCreationResult) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: result.wallpaperReady ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                    .foregroundStyle(result.wallpaperReady ? Color.green : Color.orange)
                VStack(alignment: .leading, spacing: 2) {
                    Text(L10n.tr("studio.result.title"))
                        .font(.headline)
                    if !result.wallpaperReady {
                        Text(L10n.tr("studio.result.notReady"))
                            .font(.subheadline)
                    }
                    Text(
                        L10n.tr(
                            "studio.result.meta",
                            result.width,
                            result.height,
                            result.durationSec,
                            result.frameCount,
                            result.mode == "passthrough"
                                ? L10n.tr("studio.result.modePassthrough")
                                : L10n.tr("studio.result.modeHevc")
                        )
                    )
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                }
            }

            // The iPhone also judges the movement itself, which the app cannot measure.
            if !result.smoothMotion {
                Text(L10n.tr("studio.smooth.retryHint"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) { resultButtons(result) }
                VStack(spacing: 8) { resultButtons(result) }
            }

            DisclosureGroup(isExpanded: $showAppleAuditFlags) {
                let durFail = result.durationSec < 1.48 || result.durationSec > 3.05
                let resFail = neededAdaptation(video: ClipFacts(
                    width: Int32(result.width), height: Int32(result.height), fps: result.fps, durationSec: result.durationSec,
                    fileSizeBytes: 0, isPassthroughCompatible: true
                )).size != nil
                VStack(alignment: .leading, spacing: 6) {
                    // Creating stops with an error when the metadata is incomplete.
                    appleFlagRow("settlingEffectMetadataIntegrityFailure", failed: false)
                    appleFlagRow("settlingEffectInvalidTimeRange", failed: !result.coverOnFrame)
                    appleFlagRow("appResolutionLimit", failed: resFail)
                    appleFlagRow("appDataRateLimit", failed: result.tooHeavy)
                    appleFlagRow("appDurationRange", failed: durFail)
                    // Only a likely failure is listed: whether the movement passes is known only to the iPhone.
                    if !result.wallpaperReady && result.coverOnFrame && !durFail && !resFail && !result.tooHeavy {
                        appleFlagRow("settlingEffectFRCGatingFailure", failed: true)
                    }
                }
                .padding(.top, 6)
            } label: {
                Text(L10n.tr("studio.audit.disclosure"))
                    .font(.subheadline)
                    .foregroundStyle(Color.primary)
                    .frame(minHeight: 32)
            }
        }
        .quietCard()
    }

    @ViewBuilder
    private func resultButtons(_ result: StudioCreationResult) -> some View {
        Button {
            viewModel.openPhotosApp()
        } label: {
            Label(L10n.tr("studio.result.openPhotos"), systemImage: "photo.on.rectangle.angled")
                .font(.subheadline.weight(.medium))
                .fixedSize() // never shortened: the buttons stack instead
                .frame(maxWidth: .infinity, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .frame(minHeight: 44)

        Button {
            onSendToAndroid(result.photoURL, result.videoURL, result.title)
        } label: {
            Label(L10n.tr("studio.result.sendAndroid"), systemImage: "qrcode")
                .font(.subheadline.weight(.medium))
                .fixedSize() // never shortened: the buttons stack instead
                .frame(maxWidth: .infinity, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .frame(minHeight: 44)
    }

    private func appleFlagRow(_ name: String, failed: Bool) -> some View {
        HStack {
            Text(name)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
            Spacer(minLength: 6)
            Text(failed ? "= 1" : "= 0")
                .foregroundStyle(failed ? Color.red : Color.secondary)
        }
        .font(.system(.caption2, design: .monospaced))
    }

    // MARK: - Error

    private func errorCard(_ message: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(Color.red)
            Text(message)
                .font(.subheadline)
        }
        .quietCard()
    }
}

/// The verdict and the Create button. Pinned to the lower edge, so both are always in view.
struct StudioCreateBar: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var recentStore: RecentStore
    /// Opens the checks and options. nil when they are on the page already.
    let onDetails: (() -> Void)?

    var body: some View {
        VStack(spacing: 6) {
            if viewModel.isCreating {
                Text(viewModel.creationStatus)
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                ProgressView(value: viewModel.creationProgress, total: 1.0)
                    .progressViewStyle(.linear)
                    .frame(minHeight: 50)
            } else {
                if let report = viewModel.readiness { verdict(report) }

                Button {
                    Task {
                        await viewModel.createAndSave(recentStore: recentStore)
                    }
                } label: {
                    Text(L10n.tr("studio.create.button"))
                        .font(.headline)
                        .frame(maxWidth: .infinity, minHeight: 36)
                }
                .buttonStyle(.borderedProminent)
                .disabled(viewModel.metadata == nil || viewModel.isProbing)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .frame(maxWidth: 680)
        .frame(maxWidth: .infinity)
        .background(.bar)
    }

    /// One line of the same height in every state, so nothing moves while a finger changes the clip.
    @ViewBuilder
    private func verdict(_ report: WallpaperReadinessReport) -> some View {
        let problem = report.checks.first { $0.status == .fail } ?? report.checks.first { $0.status == .warn }
        if let onDetails {
            HStack(spacing: 8) {
                Button(action: onDetails) {
                    // The problem itself says more than "with a warning".
                    Group {
                        if let error = viewModel.errorMessage {
                            Label(error, systemImage: "exclamationmark.triangle.fill")
                                .font(.subheadline)
                                .foregroundStyle(Color.red)
                                .lineLimit(1)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            line(report, text: problem?.title ?? report.verdict.label, symbol: "chevron.up")
                        }
                    }
                    .padding(.horizontal, 12)
                    .frame(minHeight: 44)
                    .background((viewModel.errorMessage == nil ? report.verdict.color : .red).opacity(0.14), in: Capsule())
                    .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityHint(L10n.tr("studio.details.title"))
                if problem != nil, viewModel.autoAdjustPlan?.hasChanges == true {
                    Button { viewModel.applyAutoAdjust() } label: {
                        Text(L10n.tr("autofix.short"))
                            .font(.subheadline.weight(.semibold))
                            .padding(.horizontal, 6)
                            .frame(minHeight: 30)
                    }
                    .buttonStyle(.bordered)
                    .buttonBorderShape(.capsule)
                    .accessibilityLabel(L10n.tr("autofix.button"))
                }
            }
            .frame(height: 44)
        } else {
            line(report, text: report.verdict.label, symbol: nil).frame(height: 30)
        }
    }

    private func line(_ report: WallpaperReadinessReport, text: String, symbol: String?) -> some View {
        HStack(spacing: 8) {
            Image(systemName: report.verdict.symbolName)
                .foregroundStyle(report.verdict.color)
            Text(text)
                .font(.subheadline.weight(.semibold))
                .lineLimit(1)
                .minimumScaleFactor(0.8)
            Spacer(minLength: 4)
            Text("\(report.score)/100")
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
                .accessibilityLabel(L10n.tr("verdict.scoreA11y", report.score))
            if let symbol {
                Image(systemName: symbol).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

extension Verdict {
    var color: Color {
        switch self {
        case .pass: return .green
        case .risk: return .orange
        case .fail: return .red
        }
    }
}
