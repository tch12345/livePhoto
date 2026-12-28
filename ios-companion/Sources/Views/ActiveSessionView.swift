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
    /// Set while receiving from Android.
    var fitsLockScreen: Binding<Bool>?

    var body: some View {
        VStack(spacing: 14) {
            HStack {
                Text(
                    session.kind == .serveToAndroid
                        ? L10n.tr("session.servingAndroid")
                        : L10n.tr("session.receivingAndroid")
                )
                .font(.headline)
                Spacer()
                if session.endpoints.count == 1 {
                    Text(session.currentEndpoint.label)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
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
                        statusText
                    }
                    Spacer()
                }
                .padding(10)
                .background(Color(uiColor: .tertiarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            } else {
                statusText
                    .multilineTextAlignment(.center)
            }

            if let fitsLockScreen {
                HStack(spacing: 0) {
                    Text(L10n.tr("session.fitLockScreen"))
                        .font(.subheadline.weight(.medium))
                    HelpTip("session.fitLockScreenHelp")
                    Spacer(minLength: 4)
                    Toggle(L10n.tr("session.fitLockScreen"), isOn: fitsLockScreen)
                        .labelsHidden()
                }
            }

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
                    .frame(minHeight: 44)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 2)
            .background(Color(uiColor: .tertiarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

            Button(role: .destructive, action: onStop) {
                Text(L10n.tr("session.stop"))
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
            .controlSize(.large)
        }
        .quietCard(padding: 16)
    }

    /// One line: the latest event, or what went wrong.
    private var statusText: some View {
        Text(isError ? status : session.lastEventText)
            .font(.subheadline)
            .foregroundStyle(isError ? Color.red : (!isSuccess ? Color.secondary : session.lastEventText == L10n.tr("status.savedPhotosOnly") ? Color.orange : Color.green))
    }
}
