import SwiftUI
import UIKit

/// Persistent library of recent Studio creations and Android/PC imports with quick Android QR sharing.
struct RecentView: View {
    @ObservedObject var recentStore: RecentStore
    let onSendToAndroid: (URL, URL, String) -> Void
    let onOpenStudio: () -> Void
    let onOpenTransfer: () -> Void

    @State private var confirmClearAll = false
    @State private var isCheckingLivePhoto = false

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
        .sheet(isPresented: $isCheckingLivePhoto) { LivePhotoCheckView() }
        .toolbar {
            ToolbarItem(placement: .navigationBarTrailing) {
                Button { isCheckingLivePhoto = true } label: { Image(systemName: "checkmark.seal") }
                    .accessibilityLabel(L10n.tr("livecheck.title"))
            }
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

                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 12) { emptyStateButtons }
                    VStack(spacing: 10) { emptyStateButtons }
                }
                Spacer(minLength: 32)
            }
            .padding(24)
            .frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder
    private var emptyStateButtons: some View {
        Button(action: onOpenStudio) {
            Text(L10n.tr("recent.empty.goStudio"))
                .frame(minWidth: 120, minHeight: 32)
        }
        .buttonStyle(.borderedProminent)
        .frame(minHeight: 44)

        Button(action: onOpenTransfer) {
            Text(L10n.tr("recent.empty.goTransfer"))
                .frame(minWidth: 120, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .frame(minHeight: 44)
    }

    // MARK: - Row Card

    private func recentRow(_ item: RecentItem) -> some View {
        HStack(alignment: .center, spacing: 12) {
            thumbnailView(for: item)

            VStack(alignment: .leading, spacing: 4) {
                Text(item.title)
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)

                Text("\(item.kind.badgeTitle) · \(Self.dateFormatter.string(from: item.createdAt))")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                if item.width > 0 && item.height > 0 {
                    Text(verbatim: "\(item.width)×\(item.height) · \(String(format: "%.2fs", item.durationSec)) · \(Int(item.fps.rounded()))fps")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                } else if item.durationSec > 0 {
                    Text(String(format: "%.2fs", item.durationSec))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }

                // Only a problem needs a label.
                if !item.wallpaperReady {
                    HStack(spacing: 4) {
                        Image(systemName: "exclamationmark.triangle.fill")
                        Text(L10n.tr("recent.photosOnly"))
                    }
                    .font(.caption)
                    .foregroundStyle(Color.orange)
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
                .buttonStyle(.borderless)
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

    private static let dateFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateStyle = .short
        f.timeStyle = .short
        return f
    }()
}
