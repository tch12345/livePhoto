import SwiftUI
import UIKit

/// Persistent library of recent Studio creations and Android/PC imports with quick Android QR sharing.
struct RecentView: View {
    @ObservedObject var recentStore: RecentStore
    let onSendToAndroid: (URL, URL, String) -> Void
    let onOpenStudio: () -> Void
    let onOpenTransfer: () -> Void

    @State private var confirmClearAll = false

    var body: some View {
        Group {
            if recentStore.items.isEmpty {
                emptyStateView
            } else {
                List {
                    if let notice = recentStore.damagedHistoryNotice {
                        Section {
                            HStack(alignment: .top, spacing: 10) {
                                Image(systemName: "exclamationmark.triangle.fill")
                                    .foregroundStyle(Color.orange)
                                Text(notice)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }

                    Section {
                        ForEach(recentStore.items) { item in
                            recentRow(item)
                        }
                        .onDelete { offsets in
                            recentStore.delete(at: offsets)
                        }
                    } header: {
                        Text(L10n.tr("recent.count", recentStore.items.count))
                    }
                }
                .listStyle(.insetGrouped)
            }
        }
        .background(Color(uiColor: .systemGroupedBackground))
        .navigationTitle(L10n.tr("nav.recentTitle"))
        .toolbar {
            if !recentStore.items.isEmpty {
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button(role: .destructive) {
                        confirmClearAll = true
                    } label: {
                        Text(L10n.tr("recent.clear"))
                    }
                }
            }
        }
        .confirmationDialog(
            L10n.tr("recent.clearDialog.title"),
            isPresented: $confirmClearAll,
            titleVisibility: .visible
        ) {
            Button(L10n.tr("recent.clearDialog.confirm"), role: .destructive) {
                recentStore.clearAll()
            }
            Button(L10n.tr("recent.clearDialog.cancel"), role: .cancel) {}
        } message: {
            Text(L10n.tr("recent.clearDialog.message"))
        }
    }

    // MARK: - Empty State (iOS 16 compatible)

    private var emptyStateView: some View {
        ScrollView {
            VStack(spacing: 18) {
                Spacer(minLength: 48)
                Image(systemName: "clock.arrow.circlepath")
                    .font(.system(size: 46, weight: .light))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)

                VStack(spacing: 6) {
                    Text(L10n.tr("recent.empty.title"))
                        .font(.title3.bold())
                    Text(L10n.tr("recent.empty.desc"))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: 420)

                HStack(spacing: 12) {
                    Button(action: onOpenStudio) {
                        Label(L10n.tr("recent.empty.goStudio"), systemImage: "livephoto")
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)

                    Button(action: onOpenTransfer) {
                        Label(L10n.tr("recent.empty.goTransfer"), systemImage: "arrow.left.arrow.right")
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                }
                Spacer(minLength: 32)
            }
            .padding(24)
            .frame(maxWidth: .infinity)
        }
    }

    // MARK: - Row Card

    private func recentRow(_ item: RecentItem) -> some View {
        HStack(alignment: .center, spacing: 12) {
            thumbnailView(for: item)

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(item.title)
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    passBadge(for: item)
                }

                HStack(spacing: 6) {
                    Label(item.kind.badgeTitle, systemImage: item.kind.symbolName)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(badgeColor(for: item.kind))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(badgeColor(for: item.kind).opacity(0.14))
                        .clipShape(Capsule())

                    Text(Self.dateFormatter.string(from: item.createdAt))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }

                if item.width > 0 && item.height > 0 {
                    Text("\(item.width)×\(item.height) · \(String(format: "%.2fs", item.durationSec)) · \(Int(item.fps.rounded()))fps")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                } else if item.durationSec > 0 {
                    Text(String(format: "%.2fs", item.durationSec))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }

            Spacer(minLength: 4)

            if let photoURL = recentStore.photoURL(for: item),
               let videoURL = recentStore.videoURL(for: item) {
                Button {
                    onSendToAndroid(photoURL, videoURL, item.title)
                } label: {
                    Image(systemName: "qrcode")
                        .font(.subheadline.weight(.semibold))
                        .frame(width: 44, height: 44)
                }
                .buttonStyle(.bordered)
                .tint(.green)
                .accessibilityLabel(L10n.tr("recent.sendAndroidA11y", item.title))
            }
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder
    private func thumbnailView(for item: RecentItem) -> some View {
        if let image = recentStore.thumbnailImage(for: item) {
            Image(uiImage: image)
                .resizable()
                .scaledToFill()
                .frame(width: 58, height: 58)
                .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
        } else {
            ZStack {
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(Color(uiColor: .tertiarySystemGroupedBackground))
                Image(systemName: "livephoto")
                    .font(.title3)
                    .foregroundStyle(.secondary)
            }
            .frame(width: 58, height: 58)
        }
    }

    private func passBadge(for item: RecentItem) -> some View {
        let color: Color = item.wallpaperReady ? Color.green : Color.red
        let text: String
        if let score = item.wallpaperScore {
            text = item.wallpaperReady
                ? L10n.tr("verdict.badgePassScore", score)
                : L10n.tr("verdict.badgeFailScore", score)
        } else {
            text = item.wallpaperReady
                ? L10n.tr("verdict.badgePass")
                : L10n.tr("verdict.badgeFail")
        }
        return Label(text, systemImage: item.wallpaperReady ? "checkmark.seal.fill" : "xmark.octagon.fill")
            .font(.caption2.weight(.bold).monospacedDigit())
            .foregroundStyle(color)
            .padding(.horizontal, 7)
            .padding(.vertical, 2.5)
            .background(color.opacity(0.14))
            .clipShape(Capsule())
    }

    private func badgeColor(for kind: RecentItemKind) -> Color {
        switch kind {
        case .created: return Color.blue
        case .fromAndroid: return Color.green
        case .fromPC: return Color.orange
        }
    }

    private static let dateFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateStyle = .short
        f.timeStyle = .short
        return f
    }()
}
