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
            ForEach(problems) { problemRow($0) }

            // Nothing to fix once every check passes, even if the video will still be made smaller.
            if !problems.isEmpty, let plan = viewModel.autoAdjustPlan, plan.hasChanges {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(plan.changes) { change in
                        valueRow(change.label, "\(change.beforeValue) → \(change.afterValue)")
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
                    ForEach(passed) { valueRow($0.title, $0.detail) }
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

    private func problemRow(_ item: WallpaperCheckItem) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: item.status == .fail ? "xmark.octagon.fill" : "exclamationmark.triangle.fill")
                .foregroundStyle(item.status == .fail ? Color.red : Color.orange)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title)
                    .font(.subheadline.weight(.medium))
                Text(item.detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func valueRow(_ title: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(title)
            Spacer(minLength: 8)
            Text(value)
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.trailing)
        }
        .font(.caption)
        .accessibilityElement(children: .combine)
    }

    // MARK: - Output Mode

    private var outputModeCard: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                Text(L10n.tr("studio.mode.title"))
                    .font(.subheadline.weight(.medium))
                HelpTip("studio.mode.help")
                Spacer(minLength: 4)
                Toggle(L10n.tr("studio.mode.title"), isOn: $viewModel.losslessPassthrough)
                    .labelsHidden()
            }
            Text(
                viewModel.willReencodeForLockScreen
                    ? L10n.tr("studio.mode.reencodeHint")
                    : L10n.tr("studio.mode.passthroughHint")
            )
            .font(.caption)
            .foregroundStyle(.secondary)

            HStack(spacing: 0) {
                Text(L10n.tr("studio.smooth.title"))
                    .font(.subheadline.weight(.medium))
                HelpTip("studio.smooth.help")
                Spacer(minLength: 4)
                Toggle(L10n.tr("studio.smooth.title"), isOn: $viewModel.smoothMotion)
                    .labelsHidden()
            }
            .disabled(viewModel.losslessPassthrough)
            .padding(.top, 10)
            if viewModel.isSmallVideo && (viewModel.losslessPassthrough || !viewModel.smoothMotion) {
                Text(L10n.tr("studio.smooth.smallHint"))
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
        }
        .quietCard()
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
                let resFail = WallpaperReadiness.lockScreenSize(width: result.width, height: result.height) != nil
                VStack(alignment: .leading, spacing: 6) {
                    // Creating stops with an error when the metadata is incomplete.
                    appleFlagRow("settlingEffectMetadataIntegrityFailure", failed: false)
                    appleFlagRow("settlingEffectInvalidTimeRange", failed: !result.coverOnFrame)
                    appleFlagRow("appResolutionLimit", failed: resFail)
                    appleFlagRow("appDurationRange", failed: durFail)
                    // Only a likely failure is listed: whether the movement passes is known only to the iPhone.
                    if !result.wallpaperReady && result.coverOnFrame && !durFail && !resFail {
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

    var body: some View {
        VStack(spacing: 8) {
            if viewModel.isCreating {
                Text(viewModel.creationStatus)
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, alignment: .leading)
                ProgressView(value: viewModel.creationProgress, total: 1.0)
                    .progressViewStyle(.linear)
                    .frame(minHeight: 32)
            } else {
                if let report = viewModel.readiness {
                    HStack(spacing: 8) {
                        Image(systemName: report.verdict.symbolName)
                            .foregroundStyle(report.verdict.color)
                        Text(report.verdict.label)
                            .font(.subheadline.weight(.semibold))
                        Spacer(minLength: 4)
                        Text("\(report.score)/100")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .accessibilityLabel(L10n.tr("verdict.scoreA11y", report.score))
                    }
                    .accessibilityElement(children: .combine)
                }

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
        .padding(.vertical, 10)
        .frame(maxWidth: 680)
        .frame(maxWidth: .infinity)
        .background(.bar)
    }
}

extension WallpaperPassVerdict {
    var color: Color {
        switch self {
        case .pass: return .green
        case .risk: return .orange
        case .fail: return .red
        }
    }
}
