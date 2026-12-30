import SwiftUI

/// "?" button that keeps a long explanation one tap away, so the screen itself shows one short line.
struct HelpTip: View {
    let keys: [String]
    @State private var isShowing = false

    init(_ keys: String?...) {
        self.keys = keys.compactMap { $0 }
    }

    var body: some View {
        Button {
            isShowing = true
        } label: {
            Image(systemName: "questionmark.circle")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L10n.tr("help.label"))
        .popover(isPresented: $isShowing) {
            if #available(iOS 16.4, *) {
                explanation.presentationCompactAdaptation(.popover)
            } else {
                explanation.presentationDetents([.medium])
            }
        }
    }

    private var explanation: some View {
        Text(keys.map { L10n.tr($0) }.joined(separator: "\n\n"))
            .font(.subheadline)
            .fixedSize(horizontal: false, vertical: true)
            .padding(16)
            .frame(width: 300, alignment: .leading)
    }
}

extension View {
    /// The one card style every screen shares.
    func quietCard(padding: CGFloat = 14) -> some View {
        self
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

/// A switch with its explanation behind "?".
struct SwitchRow: View {
    let title: String
    let helpKey: String
    @Binding var isOn: Bool

    init(_ title: String, helpKey: String, isOn: Binding<Bool>) {
        self.title = title
        self.helpKey = helpKey
        _isOn = isOn
    }

    var body: some View {
        HStack(spacing: 0) {
            Text(title)
                .font(.subheadline.weight(.medium))
            HelpTip(helpKey)
            Spacer(minLength: 4)
            Toggle(title, isOn: $isOn)
                .labelsHidden()
        }
    }
}

/// A check that did not pass, with what to do about it.
struct CheckProblemRow: View {
    let item: WallpaperCheckItem

    var body: some View {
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
}

/// A name and its measured value on one line.
struct CheckValueRow: View {
    let title: String
    let value: String

    var body: some View {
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
}
