import SwiftUI
import UIKit

// MARK: - Direct Android Mode Cards

/// Action cards for computer-free iPhone <-> Android Live Photo transfers.
struct DirectAndroidCardsView: View {
    let onSendToAndroid: () -> Void
    let onReceiveFromAndroid: () -> Void

    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        VStack(spacing: 14) {
            let columns = horizontalSizeClass == .regular
                ? [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)]
                : [GridItem(.flexible())]
            LazyVGrid(columns: columns, spacing: 14) {
                ActionCard(
                    icon: "arrow.up.circle.fill",
                    tint: .blue,
                    badge: L10n.tr("transfer.card.badgeNoPc"),
                    title: L10n.tr("transfer.card.sendAndroid.title"),
                    subtitle: L10n.tr("transfer.card.sendAndroid.subtitle"),
                    detail: L10n.tr("transfer.card.sendAndroid.detail"),
                    action: onSendToAndroid
                )

                ActionCard(
                    icon: "arrow.down.circle.fill",
                    tint: .green,
                    badge: L10n.tr("transfer.card.badgeNoPc"),
                    title: L10n.tr("transfer.card.receiveAndroid.title"),
                    subtitle: L10n.tr("transfer.card.receiveAndroid.subtitle"),
                    detail: L10n.tr("transfer.card.receiveAndroid.detail"),
                    action: onReceiveFromAndroid
                )
            }

            HStack(alignment: .top, spacing: 8) {
                Image(systemName: "wifi")
                    .foregroundStyle(.secondary)
                    .font(.caption)
                Text(L10n.tr("transfer.card.wifiTip"))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 4)
        }
    }
}

// MARK: - PC Bridge Mode Cards

/// Action cards and manual URL input for two-way transfers with LivePhoto Studio on Windows/macOS.
struct PCBridgeCardsView: View {
    @Binding var manualURL: String
    let onScanReceive: () -> Void
    let onScanSend: () -> Void
    let onManualReceive: () -> Void

    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        VStack(spacing: 14) {
            let columns = horizontalSizeClass == .regular
                ? [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)]
                : [GridItem(.flexible())]
            LazyVGrid(columns: columns, spacing: 14) {
                ActionCard(
                    icon: "qrcode.viewfinder",
                    tint: .blue,
                    badge: L10n.tr("transfer.card.pcReceive.badge"),
                    title: L10n.tr("transfer.card.pcReceive.title"),
                    subtitle: L10n.tr("transfer.card.pcReceive.subtitle"),
                    detail: L10n.tr("transfer.card.pcReceive.detail"),
                    action: onScanReceive
                )

                ActionCard(
                    icon: "square.and.arrow.up.fill",
                    tint: .orange,
                    badge: L10n.tr("transfer.card.pcSend.badge"),
                    title: L10n.tr("transfer.card.pcSend.title"),
                    subtitle: L10n.tr("transfer.card.pcSend.subtitle"),
                    detail: L10n.tr("transfer.card.pcSend.detail"),
                    action: onScanSend
                )
            }

            VStack(alignment: .leading, spacing: 8) {
                Text(L10n.tr("transfer.card.manualPrompt"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack {
                    TextField("http://192.168.x.x:port/...", text: $manualURL)
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button(L10n.tr("transfer.card.manualButton"), action: onManualReceive)
                        .buttonStyle(.borderedProminent)
                }
            }
            .padding(14)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
    }
}

// MARK: - Reusable Action Card

/// HIG-aligned grouped card button with leading badge icon, bilingual titles, and chevron disclosure.
struct ActionCard: View {
    let icon: String
    let tint: Color
    let badge: String
    let title: String
    let subtitle: String
    let detail: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Image(systemName: icon)
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 42, height: 42)
                        .background(tint)
                        .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))

                    VStack(alignment: .leading, spacing: 2) {
                        Text(badge)
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(tint)
                        Text(title)
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }

                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
            }
            .padding(15)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
        .buttonStyle(.plain)
    }
}
