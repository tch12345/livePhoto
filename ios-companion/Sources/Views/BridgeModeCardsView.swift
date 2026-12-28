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
                    title: L10n.tr("transfer.card.sendAndroid.title"),
                    subtitle: L10n.tr("transfer.card.sendAndroid.subtitle"),
                    helpKey: "transfer.card.sendAndroid.detail",
                    action: onSendToAndroid
                )

                ActionCard(
                    icon: "arrow.down.circle.fill",
                    title: L10n.tr("transfer.card.receiveAndroid.title"),
                    subtitle: L10n.tr("transfer.card.receiveAndroid.subtitle"),
                    helpKey: "transfer.card.receiveAndroid.detail",
                    action: onReceiveFromAndroid
                )
            }

            Label(L10n.tr("transfer.card.wifiTip"), systemImage: "wifi")
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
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
                    title: L10n.tr("transfer.card.pcReceive.title"),
                    subtitle: L10n.tr("transfer.card.pcReceive.subtitle"),
                    helpKey: "transfer.card.pcReceive.detail",
                    action: onScanReceive
                )

                ActionCard(
                    icon: "square.and.arrow.up.fill",
                    title: L10n.tr("transfer.card.pcSend.title"),
                    subtitle: L10n.tr("transfer.card.pcSend.subtitle"),
                    helpKey: "transfer.card.pcSend.detail",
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
                        .buttonStyle(.bordered)
                }
                .frame(minHeight: 44)
            }
            .quietCard()
        }
    }
}

// MARK: - Reusable Action Card

/// One action: icon, title and a single line. The full explanation is behind "?".
struct ActionCard: View {
    let icon: String
    let title: String
    let subtitle: String
    let helpKey: String
    let action: () -> Void

    var body: some View {
        HStack(spacing: 4) {
            Button(action: action) {
                HStack(spacing: 12) {
                    Image(systemName: icon)
                        .font(.title2)
                        .foregroundStyle(Color.accentColor)
                        .frame(width: 32)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title)
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .multilineTextAlignment(.leading)
                    Spacer(minLength: 0)
                }
                .frame(minHeight: 52)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            HelpTip(helpKey)
        }
        .quietCard(padding: 12)
    }
}
