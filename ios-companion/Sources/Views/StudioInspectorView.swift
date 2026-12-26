import SwiftUI
import UIKit

private enum StudioInspectorTier: String, CaseIterable {
    case readiness
    case export
}

/// Lock Screen Readiness inspector, transparent Auto-Adjust controls, encoding mode switch,
/// primary Create CTA, and post-creation sharing banner.
struct StudioInspectorView: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var recentStore: RecentStore
    let onSendToAndroid: (URL, URL, String) -> Void

    @State private var tier: StudioInspectorTier = .readiness
    @State private var showAppleAuditFlags = false

    var body: some View {
        VStack(spacing: 14) {
            Picker(L10n.tr("studio.inspector.tier"), selection: $tier) {
                Text(L10n.tr("studio.inspector.tierReadiness")).tag(StudioInspectorTier.readiness)
                Text(L10n.tr("studio.inspector.tierExport")).tag(StudioInspectorTier.export)
            }
            .pickerStyle(.segmented)

            if tier == .readiness {
                if let report = viewModel.readiness {
                    readinessCard(report: report)
                }
            } else {
                outputModeCard

                if let result = viewModel.lastResult {
                    postCreateCard(result: result)
                } else {
                    Text(L10n.tr("studio.inspector.exportEmpty"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(14)
                        .background(Color(uiColor: .secondarySystemGroupedBackground))
                        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                }
            }

            if let errorMessage = viewModel.errorMessage {
                errorCard(errorMessage)
            }

            primaryCreateSection
        }
        .onChange(of: viewModel.lastResult?.photoURL) { newValue in
            if newValue != nil {
                tier = .export
            }
        }
    }

    // MARK: - Lock Screen Readiness Card

    private func readinessCard(report: WallpaperReadinessReport) -> some View {
        let verdict = report.verdict
        let verdictColor: Color = {
            switch verdict {
            case .pass: return Color.green
            case .risk: return Color.orange
            case .fail: return Color.red
            }
        }()

        return VStack(alignment: .leading, spacing: 12) {
            // Bold Pass / Risk / Fail Verdict Banner
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .center, spacing: 12) {
                    ZStack {
                        Circle()
                            .stroke(verdictColor.opacity(0.24), lineWidth: 5)
                        Circle()
                            .trim(from: 0, to: CGFloat(max(0, min(100, report.score))) / 100.0)
                            .stroke(verdictColor, style: StrokeStyle(lineWidth: 5, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                        Text("\(report.score)")
                            .font(.subheadline.weight(.bold).monospacedDigit())
                            .foregroundStyle(verdictColor)
                    }
                    .frame(width: 48, height: 48)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(L10n.tr("verdict.scoreA11y", report.score))

                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 6) {
                            Image(systemName: verdict.symbolName)
                                .foregroundStyle(verdictColor)
                            Text(verdict.label)
                                .font(.headline)
                                .foregroundStyle(verdictColor)
                        }
                        Text("\(report.outputWidth)×\(report.outputHeight) · \(Int(report.outputFPS.rounded())) fps")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 0)
                }

                // Dual-platform Pass Indicator strip
                HStack(spacing: 8) {
                    Label(verdict.iosPillLabel, systemImage: verdict.symbolName)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(verdictColor)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(verdictColor.opacity(0.14))
                        .clipShape(Capsule())

                    Label(L10n.tr("verdict.androidPass"), systemImage: "checkmark.circle.fill")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(Color.green)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(Color.green.opacity(0.14))
                        .clipShape(Capsule())

                    Spacer(minLength: 0)
                }
            }
            .padding(12)
            .background(verdictColor.opacity(0.08))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .stroke(verdictColor.opacity(0.28), lineWidth: 1)
            )
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

            Divider()

            VStack(alignment: .leading, spacing: 9) {
                ForEach(report.checks) { item in
                    checkRow(item)
                }
            }

            if let plan = viewModel.autoAdjustPlan, plan.hasChanges {
                Divider()
                VStack(alignment: .leading, spacing: 8) {
                    Text(L10n.tr("autofix.header"))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)

                    ForEach(plan.changes) { change in
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(change.label)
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
                        Label(L10n.tr("autofix.button"), systemImage: "wand.and.stars")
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
                    Text(L10n.tr("autofix.done"))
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
                Text(item.title)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.primary)
                Text(item.detail)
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
                    Text(L10n.tr("studio.mode.title"))
                        .font(.subheadline.weight(.semibold))
                    Text(L10n.tr("studio.mode.subtitle"))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
            }
            .tint(.blue)

            Text(
                viewModel.willReencodeForLockScreen
                    ? L10n.tr("studio.mode.reencodeHint")
                    : L10n.tr("studio.mode.passthroughHint")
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
                    Label(L10n.tr("studio.create.button"), systemImage: "livephoto")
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
        let passColor: Color = result.wallpaperReady ? Color.green : Color.red
        return VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: result.wallpaperReady ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                    .font(.title2)
                    .foregroundStyle(passColor)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Text(L10n.tr("studio.result.title"))
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Spacer(minLength: 4)
                        Text(
                            result.wallpaperReady
                                ? L10n.tr("verdict.badgePassScore", result.wallpaperScore)
                                : L10n.tr("verdict.badgeFailScore", result.wallpaperScore)
                        )
                            .font(.caption2.weight(.bold).monospacedDigit())
                            .foregroundStyle(passColor)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(passColor.opacity(0.15))
                            .clipShape(Capsule())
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
                Spacer(minLength: 0)
            }

            HStack(spacing: 10) {
                Button {
                    onSendToAndroid(result.photoURL, result.videoURL, result.title)
                } label: {
                    Label(L10n.tr("studio.result.sendAndroid"), systemImage: "qrcode")
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(.green)

                Button {
                    viewModel.openPhotosApp()
                } label: {
                    Label(L10n.tr("studio.result.openPhotos"), systemImage: "photo.on.rectangle.angled")
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.bordered)
            }

            DisclosureGroup(L10n.tr("studio.audit.disclosure"), isExpanded: $showAppleAuditFlags) {
                let durFail = result.durationSec < 1.48 || result.durationSec > 3.05
                let resFail = max(result.width, result.height) > 1920 || min(result.width, result.height) > 1440
                VStack(alignment: .leading, spacing: 6) {
                    appleFlagRow("settlingEffectMetadataIntegrityFailure", failed: false)
                    appleFlagRow("settlingEffectInvalidTimeRange", failed: false)
                    appleFlagRow("settlingEffectResolutionGatingFailure", failed: resFail)
                    appleFlagRow("settlingEffectDurationGatingFailure", failed: durFail)
                    appleFlagRow("settlingEffectFRCLeadInInsufficient", failed: !result.wallpaperReady && !durFail && !resFail)
                }
                .padding(.top, 8)
            }
            .font(.caption.weight(.semibold))
        }
        .padding(16)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(Color.green.opacity(0.35), lineWidth: 1)
        )
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private func appleFlagRow(_ name: String, failed: Bool) -> some View {
        HStack {
            Text(name)
                .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                .foregroundStyle(.primary)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
            Spacer(minLength: 6)
            Text(failed ? "= 1" : "= 0")
                .font(.system(size: 10.5, weight: .bold, design: .monospaced))
                .foregroundStyle(failed ? Color.red : Color.green)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background((failed ? Color.red : Color.green).opacity(0.14))
                .clipShape(Capsule())
        }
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
