import SwiftUI
import UIKit

/// Active on-device HTTP server card displaying the QR code, network endpoint selector,
/// live transfer status, link copy action, and server stop button.
struct ActiveSessionView: View {
    let session: ActiveDirectSession
    let previewImage: UIImage?
    let status: String
    let isSuccess: Bool
    let isError: Bool
    let copiedLinkToast: Bool
    let onSelectEndpoint: (Int) -> Void
    let onCopyURL: () -> Void
    let onStop: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            HStack {
                Label(
                    session.kind == .serveToAndroid
                        ? L10n.tr("session.servingAndroid")
                        : L10n.tr("session.receivingAndroid"),
                    systemImage: session.kind == .serveToAndroid
                        ? "antenna.radiowaves.left.and.right"
                        : "tray.and.arrow.down.fill"
                )
                .font(.headline)
                .foregroundStyle(session.kind == .serveToAndroid ? Color.blue : Color.green)
                Spacer()
                Text(session.currentEndpoint.label)
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Color.accentColor.opacity(0.14))
                    .clipShape(Capsule())
            }

            if session.endpoints.count > 1 {
                Picker(L10n.tr("session.network"), selection: Binding(
                    get: { session.selectedEndpointIndex },
                    set: { onSelectEndpoint($0) }
                )) {
                    ForEach(Array(session.endpoints.enumerated()), id: \.offset) { idx, ep in
                        Text("\(ep.label) \(ep.ip)").tag(idx)
                    }
                }
                .pickerStyle(.segmented)
            }

            if let qrImage = QRCodeGenerator.makeImage(from: session.shareURL) {
                Image(uiImage: qrImage)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 220, height: 220)
                    .padding(12)
                    .background(Color.white)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .shadow(color: .black.opacity(0.08), radius: 6, y: 2)
            }

            if let preview = previewImage {
                HStack(spacing: 12) {
                    Image(uiImage: preview)
                        .resizable()
                        .scaledToFill()
                        .frame(width: 60, height: 60)
                        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(session.kind == .serveToAndroid ? session.filename : L10n.tr("session.latestSaved"))
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                        Text(session.lastEventText)
                            .font(.caption)
                            .foregroundStyle(isSuccess ? Color.green : Color.secondary)
                    }
                    Spacer()
                }
                .padding(10)
                .background(Color(uiColor: .tertiarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            } else {
                Text(session.lastEventText)
                    .font(.subheadline)
                    .foregroundStyle(isSuccess ? Color.green : Color.secondary)
                    .multilineTextAlignment(.center)
            }

            Text(status)
                .font(.caption)
                .foregroundStyle(
                    isError
                        ? Color.red
                        : (isSuccess ? Color.green : Color.secondary)
                )
                .multilineTextAlignment(.center)

            HStack(spacing: 8) {
                Text(session.shareURL)
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Button(copiedLinkToast ? L10n.tr("session.copied") : L10n.tr("session.copyLink"), action: onCopyURL)
                    .font(.caption.weight(.semibold))
                    .buttonStyle(.bordered)
                    .controlSize(.small)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(Color(uiColor: .tertiarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

            Button(role: .destructive, action: onStop) {
                Label(L10n.tr("session.stop"), systemImage: "stop.circle.fill")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(.red)
            .controlSize(.large)
        }
        .padding(16)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}
