import SwiftUI
import UIKit

/// The "Anywhere" side of the Transfer page: one-time code, six digits, progress.
struct AnywhereView: View {
    @ObservedObject var transfer: AnywhereTransfer
    let onPick: () -> Void
    let onScan: () -> Void

    @State private var code = ""
    @State private var isCopied = false
    @State private var remembers = false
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
        if !transfer.devices.isEmpty { devices }
        let columns = Array(repeating: GridItem(.flexible(), spacing: 14), count: horizontalSizeClass == .regular ? 2 : 1)
        LazyVGrid(columns: columns, spacing: 14) {
            if let offered = transfer.offered {
                ActionCard(
                    icon: "paperplane.fill",
                    title: L10n.tr("anywhere.sendThis"),
                    subtitle: offered.title,
                    helpKey: "anywhere.help",
                    action: { send(to: nil) }
                )
            }
            ActionCard(
                icon: "arrow.up.circle.fill",
                title: L10n.tr("anywhere.send"),
                subtitle: L10n.tr("anywhere.sendLine"),
                helpKey: "anywhere.help",
                action: {
                    transfer.receiver = nil
                    onPick()
                }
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

    /// The Live Photo this page was opened for, or one to choose. A remembered device needs no code.
    private func send(to device: P2pDevice?) {
        transfer.receiver = device
        if let offered = transfer.offered {
            Task { await transfer.send(offered) }
        } else {
            onPick()
        }
    }

    private var devices: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 4) {
                Text(L10n.tr("anywhere.devices")).font(.subheadline.weight(.semibold))
                HelpTip("anywhere.devicesHelp")
            }
            ForEach(transfer.devices, id: \.id) { device in
                HStack(spacing: 8) {
                    Text(device.name).lineLimit(1)
                    Spacer(minLength: 0)
                    Button(L10n.tr("anywhere.send")) { send(to: device) }
                        .accessibilityLabel(L10n.tr("anywhere.sendTo", device.name))
                    Button(L10n.tr("anywhere.receive")) { Task { await transfer.receive(from: device) } }
                        .accessibilityLabel(L10n.tr("anywhere.receiveFrom", device.name))
                    Menu {
                        Button(L10n.tr("anywhere.forget"), role: .destructive) { transfer.forget(device) }
                    } label: {
                        Image(systemName: "ellipsis").frame(width: 32, height: 44).contentShape(Rectangle())
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("\(L10n.tr("anywhere.forget")): \(device.name)")
                }
                .font(.subheadline)
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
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
                Toggle(L10n.tr("anywhere.remember"), isOn: $remembers)
                    .font(.subheadline)
                    .frame(minHeight: 44)
                    .onAppear { remembers = false }
                Button {
                    transfer.answer(true, remember: remembers)
                } label: {
                    Text(L10n.tr("anywhere.allow")).frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
            case .waitingFor(let device, let isSending):
                ProgressView().controlSize(.large)
                Text(L10n.tr(isSending ? "anywhere.waitReceiver" : "anywhere.waitSender", device))
                    .font(.subheadline)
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
