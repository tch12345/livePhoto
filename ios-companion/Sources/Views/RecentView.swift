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
                        Text("共 \(recentStore.items.count) 条记录 · \(recentStore.items.count) items")
                    }
                }
                .listStyle(.insetGrouped)
            }
        }
        .background(Color(uiColor: .systemGroupedBackground))
        .navigationTitle("最近 · Recent")
        .toolbar {
            if !recentStore.items.isEmpty {
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button(role: .destructive) {
                        confirmClearAll = true
                    } label: {
                        Text("清空")
                    }
                }
            }
        }
        .confirmationDialog(
            "清空最近记录？/ Clear Recent History?",
            isPresented: $confirmClearAll,
            titleVisibility: .visible
        ) {
            Button("清空本地记录（不影响系统相册）/ Clear Records", role: .destructive) {
                recentStore.clearAll()
            }
            Button("取消 / Cancel", role: .cancel) {}
        } message: {
            Text("仅删除应用内的历史缓存，已存入系统「照片」的实况照片不会被删除。\nPhotos saved to your system library are never affected.")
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
                    Text("还没有制作或接收记录")
                        .font(.title3.bold())
                    Text("在「工作台」把视频转为锁屏实况，或在「跨端互传」接收安卓/电脑实况后，都会自动保存在这里。\nCreations and received Live Photos appear here for quick sharing.")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: 420)

                HStack(spacing: 12) {
                    Button(action: onOpenStudio) {
                        Label("去工作台制作", systemImage: "livephoto")
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)

                    Button(action: onOpenTransfer) {
                        Label("跨端互传", systemImage: "arrow.left.arrow.right")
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
                    if item.wallpaperReady {
                        Image(systemName: "checkmark.seal.fill")
                            .font(.caption)
                            .foregroundStyle(Color.green)
                            .accessibilityLabel("锁屏达标 / Lock Screen Ready")
                    }
                }

                HStack(spacing: 6) {
                    Label(item.kind.badgeCN, systemImage: item.kind.symbolName)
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
                .accessibilityLabel("发给安卓二维码 / Send \(item.title) to Android via QR")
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
