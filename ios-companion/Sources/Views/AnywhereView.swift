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
                        .buttonStyle(.bordered)
                        .accessibilityLabel(L10n.tr("anywhere.sendTo", device.name))
                    Menu {
                        Toggle(L10n.tr("anywhere.acceptsAll"), isOn: Binding(
                            get: { device.acceptsAll }, set: { transfer.setAcceptsAll(device, $0) }
                        ))
                        Button(L10n.tr("anywhere.forget"), role: .destructive) { transfer.forget(device) }
                    } label: {
                        Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("\(L10n.tr("anywhere.more")): \(device.name)")
                }
                .font(.subheadline)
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
                DigitsText(digits)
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
            case .waitingFor(let device):
                ProgressView().controlSize(.large)
                Text(L10n.tr("anywhere.waitReceiver", device)).font(.subheadline)
            case .waitingForAccept(let device):
                ProgressView().controlSize(.large)
                Text(L10n.tr("anywhere.waitAccept", device)).font(.subheadline)
            case .waiting(let digits):
                Text(L10n.tr("anywhere.waiting"))
                    .font(.subheadline)
                DigitsText(digits)
            case .moving(let movement):
                MovementView(movement: movement)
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

private struct DigitsText: View {
    let digits: String

    init(_ digits: String) {
        self.digits = digits
    }

    var body: some View {
        Text(digits)
            .font(.system(size: 42, weight: .semibold, design: .monospaced))
            .minimumScaleFactor(0.6)
            .lineLimit(1)
    }
}

private struct MovementView: View {
    let movement: AnywhereTransfer.Movement

    var body: some View {
        ProgressView(value: min(movement.done, 1))
        Text(movement.text)
            .font(.subheadline.monospacedDigit())
    }
}

/// A remembered device wants to send something. It lies above every page of the app.
struct CallView: View {
    @ObservedObject var transfer: AnywhereTransfer
    @State private var always = false

    var body: some View {
        ZStack(alignment: .bottom) {
            if let call = transfer.call {
                Color.black.opacity(0.35).ignoresSafeArea()
                card(call)
                    .padding(12)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .accessibilityAddTraits(.isModal)
            } else if let news = transfer.callNews {
                Text(news)
                    .font(.subheadline)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 18)
                    .padding(.vertical, 12)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .padding(.horizontal, 24)
                    .padding(.bottom, 96)
                    .onTapGesture { transfer.forgetCallNews() }
                    .task(id: news) {
                        try? await Task.sleep(nanoseconds: 5_000_000_000)
                        if !Task.isCancelled { transfer.forgetCallNews() }
                    }
            }
        }
        .animation(.easeOut(duration: 0.2), value: transfer.call == nil)
    }

    private func card(_ call: AnywhereTransfer.Call) -> some View {
        VStack(spacing: 16) {
            switch call {
            case .digits(let digits):
                Text(L10n.tr("anywhere.waiting")).font(.subheadline)
                DigitsText(digits)
                stop
            case .question(let device, let title, let count):
                Text(count > 1 ? L10n.tr("anywhere.incomingMany", device, count) : L10n.tr("anywhere.incoming", device, title))
                    .font(.headline)
                    .onAppear { always = false }
                Toggle(L10n.tr("anywhere.always"), isOn: $always)
                    .font(.subheadline)
                    .frame(minHeight: 44)
                Button { transfer.answerCall(true, always: always) } label: {
                    Text(L10n.tr("anywhere.accept")).frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                Button(role: .destructive) { transfer.answerCall(false) } label: {
                    Text(L10n.tr("anywhere.refuse")).frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
            case .working:
                ProgressView().controlSize(.large)
                stop
            case .moving(let movement):
                MovementView(movement: movement)
                stop
            }
        }
        .controlSize(.large)
        .multilineTextAlignment(.center)
        .padding(20)
        .frame(maxWidth: 420)
        .background(Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 24, style: .continuous))
    }

    private var stop: some View {
        Button(role: .destructive) { transfer.stopCall() } label: {
            Text(L10n.tr("session.stop")).frame(maxWidth: .infinity)
        }
        .buttonStyle(.bordered)
    }
}
