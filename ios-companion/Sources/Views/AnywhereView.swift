import SwiftUI
import UIKit

/// The "Anywhere" side of the Transfer page: one-time code, six digits, progress.
struct AnywhereView: View {
    @ObservedObject var transfer: AnywhereTransfer
    let onPick: () -> Void
    let onScan: () -> Void

    @State private var code = ""
    @State private var isCopied = false
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        switch transfer.step {
        case .idle:
            actions
        case .done(let text):
            result(text, symbol: "checkmark.circle.fill", color: .green)
            actions
        case .failed(let text):
            result(text, symbol: "exclamationmark.triangle.fill", color: .red)
            actions
        default:
            running
        }
    }

    private func result(_ text: String, symbol: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Label {
                Text(text)
            } icon: {
                Image(systemName: symbol).foregroundStyle(color)
            }
            .font(.subheadline)
            if transfer.canSaveAgain {
                Button(L10n.tr("anywhere.saveAgain")) { Task { await transfer.saveAgain() } }
                    .buttonStyle(.bordered)
                    .frame(minHeight: 44)
            }
        }
        .quietCard()
    }

    @ViewBuilder
    private var actions: some View {
        let columns = Array(repeating: GridItem(.flexible(), spacing: 14), count: horizontalSizeClass == .regular ? 2 : 1)
        LazyVGrid(columns: columns, spacing: 14) {
            if let offered = transfer.offered {
                ActionCard(
                    icon: "paperplane.fill",
                    title: L10n.tr("anywhere.sendThis"),
                    subtitle: offered.title,
                    helpKey: "anywhere.help",
                    action: { Task { await transfer.send(offered) } }
                )
            }
            ActionCard(
                icon: "arrow.up.circle.fill",
                title: L10n.tr("anywhere.send"),
                subtitle: L10n.tr("anywhere.sendLine"),
                helpKey: "anywhere.help",
                action: onPick
            )
            ActionCard(
                icon: "qrcode.viewfinder",
                title: L10n.tr("anywhere.receive"),
                subtitle: L10n.tr("anywhere.receiveLine"),
                helpKey: "anywhere.receiveHelp",
                action: onScan
            )
        }
        HStack {
            TextField(L10n.tr("anywhere.paste"), text: $code)
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            Button(L10n.tr("anywhere.receiveButton")) {
                let pasted = code
                code = ""
                Task { await transfer.receive(code: pasted) }
            }
            .buttonStyle(.bordered)
            .disabled(code.isEmpty)
        }
        .frame(minHeight: 44)
        .quietCard()
    }

    private var running: some View {
        VStack(spacing: 16) {
            switch transfer.step {
            case .code(let ticket):
                Text(L10n.tr("anywhere.scanThis"))
                    .font(.subheadline)
                if let picture = QRCodeGenerator.makeImage(from: ticket) {
                    Image(uiImage: picture)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 236, height: 236)
                        .padding(12)
                        .background(Color.white)
                        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                }
                Button(L10n.tr(isCopied ? "session.copied" : "anywhere.copy")) {
                    UIPasteboard.general.string = ticket
                    isCopied = true
                }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                .onAppear { isCopied = false }
            case .compare(let device, let digits):
                Text(L10n.tr("anywhere.compare", device))
                    .font(.subheadline)
                number(digits)
                Button {
                    transfer.answer(true)
                } label: {
                    Text(L10n.tr("anywhere.allow")).frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
            case .waiting(let digits):
                Text(L10n.tr("anywhere.waiting"))
                    .font(.subheadline)
                number(digits)
            case .moving(let done, let isRelayed):
                ProgressView(value: min(done, 1))
                Text(L10n.tr(isRelayed ? "anywhere.relayed" : "anywhere.direct", Int(done * 100)))
                    .font(.subheadline.monospacedDigit())
            case .busy(let text):
                ProgressView().controlSize(.large)
                Text(text)
                    .font(.subheadline)
            default:
                EmptyView()
            }
            stopButton
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .quietCard(padding: 16)
    }

    private func number(_ digits: String) -> some View {
        Text(digits)
            .font(.system(size: 42, weight: .semibold, design: .monospaced))
            .minimumScaleFactor(0.6)
            .lineLimit(1)
    }

    private var stopButton: some View {
        var isQuestion = false
        if case .compare = transfer.step { isQuestion = true }
        return Button(role: .destructive) {
            if isQuestion { transfer.answer(false) } else { transfer.stop() }
        } label: {
            Text(L10n.tr(isQuestion ? "anywhere.decline" : "session.stop")).frame(maxWidth: .infinity)
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
    }
}
