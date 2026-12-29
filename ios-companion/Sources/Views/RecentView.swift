import AVFoundation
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
    @State private var isWorking = false
    @State private var note: String?
    @State private var isProblem = false
    @State private var shared: SharedFiles?
    @State private var changingCover: RecentItem?

    private struct SharedFiles: Identifiable {
        let id = UUID()
        let urls: [URL]
    }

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
        .safeAreaInset(edge: .bottom, spacing: 0) { statusBar }
        .sheet(isPresented: $isCheckingLivePhoto) { LivePhotoCheckView() }
        // The files are only for sharing, so they go when the sheet is gone.
        .sheet(item: $shared, onDismiss: LivePhotoTools.clearShared) { files in
            ShareSheet(files: files.urls) { shared = nil }.ignoresSafeArea()
        }
        .sheet(item: $changingCover) { item in
            if let movieURL = recentStore.videoURL(for: item) {
                ChangeCoverView(item: item, movieURL: movieURL, recentStore: recentStore) {
                    (note, isProblem) = (L10n.tr("tools.done.cover"), false)
                }
            }
        }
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
                        Text(L10n.tr(item.hasNewCover == true ? "recent.newCover" : "recent.photosOnly"))
                    }
                    .font(.caption)
                    .foregroundStyle(Color.orange)
                }
            }
            .lineLimit(2)
            .minimumScaleFactor(0.8)
            .layoutPriority(1)

            Spacer(minLength: 0)

            if let photoURL = recentStore.photoURL(for: item),
               let videoURL = recentStore.videoURL(for: item) {
                HStack(spacing: 0) {
                    Button {
                        onSendToAndroid(photoURL, videoURL, item.title)
                    } label: {
                        Image(systemName: "qrcode")
                            .font(.subheadline.weight(.semibold))
                            .frame(width: 44, height: 44)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(L10n.tr("recent.sendAndroidA11y", item.title))

                    Menu {
                        menuItems(item, photoURL: photoURL, movieURL: videoURL)
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.subheadline.weight(.semibold))
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .disabled(isWorking)
                    .accessibilityLabel(L10n.tr("recent.moreA11y", item.title))
                }
                .padding(.trailing, -12)
            }
        }
        .padding(.vertical, 4)
    }

    // MARK: - Tools

    @ViewBuilder
    private func menuItems(_ item: RecentItem, photoURL: URL, movieURL: URL) -> some View {
        Button {
            work {
                let info = try await SourceInfo.read(from: AVURLAsset(url: movieURL), usesClock: false)
                try await PhotosSaver.add(photoURL: photoURL, videoURL: movieURL, info: info)
                note = L10n.tr("batch.addedOne")
            }
        } label: { Label(L10n.tr("recent.addToPhotos"), systemImage: "photo.badge.plus") }
        Divider()
        Button {
            share { try LivePhotoTools.files(photoURL: photoURL, movieURL: movieURL, title: item.title) }
        } label: { Label(L10n.tr("tools.files"), systemImage: "doc.on.doc") }
        Button {
            share { [try await LivePhotoTools.gif(of: movieURL, title: item.title)] }
        } label: { Label(L10n.tr("tools.gif"), systemImage: "square.stack.3d.forward.dottedline") }
        Button {
            share { try await LivePhotoTools.frames(of: movieURL) }
        } label: { Label(L10n.tr("tools.frames"), systemImage: "film") }
        Divider()
        Button { changingCover = item } label: { Label(L10n.tr("tools.cover"), systemImage: "photo") }
    }

    private func share(_ make: @escaping @Sendable () async throws -> [URL]) {
        work { shared = SharedFiles(urls: try await Task.detached(priority: .userInitiated) { try await make() }.value) }
    }

    /// One at a time.
    private func work(_ action: @escaping () async throws -> Void) {
        guard !isWorking else { return }
        (isWorking, note, isProblem) = (true, nil, false)
        Task {
            do { try await action() } catch { (note, isProblem) = (error.localizedDescription, true) }
            isWorking = false
        }
    }

    @ViewBuilder
    private var statusBar: some View {
        if isWorking || note != nil {
            HStack(spacing: 10) {
                if isWorking {
                    ProgressView()
                    Text(L10n.tr("recent.working"))
                } else if let note {
                    Text(note).foregroundStyle(isProblem ? Color.red : Color.primary)
                }
            }
            .font(.subheadline)
            .frame(maxWidth: .infinity, minHeight: 44)
            .padding(.horizontal, 16)
            .background(.bar)
        }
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
