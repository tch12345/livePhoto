import SwiftUI

/// "?" button that keeps a long explanation one tap away, so the screen itself shows one short line.
struct HelpTip: View {
    let key: String
    @State private var isShowing = false

    init(_ key: String) {
        self.key = key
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
        Text(L10n.tr(key))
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
