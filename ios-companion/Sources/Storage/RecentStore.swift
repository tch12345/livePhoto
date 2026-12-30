import Combine
import Foundation
import SwiftUI
import UIKit

// MARK: - Recent Item Models

/// Origin of a Live Photo tracked in the on-device Recent library.
enum RecentItemKind: String, Codable, Equatable, Sendable {
    case created
    case fromAndroid
    case fromPC
    case fromAnywhere

    var badgeTitle: String {
        switch self {
        case .created: return L10n.tr("recent.kind.created")
        case .fromAndroid: return L10n.tr("recent.kind.fromAndroid")
        case .fromPC: return L10n.tr("recent.kind.fromPC")
        case .fromAnywhere: return L10n.tr("recent.kind.fromAnywhere")
        }
    }

    var symbolName: String {
        switch self {
        case .created: return "livephoto"
        case .fromAndroid: return "smartphone"
        case .fromPC: return "desktopcomputer"
        case .fromAnywhere: return "globe"
        }
    }
}

/// Persisted record of a Live Photo created on-device or imported via cross-platform transfer.
struct RecentItem: Identifiable, Codable, Equatable, Sendable {
    let id: UUID
    let createdAt: Date
    let title: String
    let kind: RecentItemKind
    let width: Int
    let height: Int
    let durationSec: Double
    let fps: Double
    let frameCount: Int
    let mode: String
    let wallpaperReady: Bool
    let wallpaperScore: Int?
    /// Filenames relative to `RecentStore.mediaDirectoryURL` so paths survive sandbox UUID changes.
    let thumbnailFileName: String?
    let photoFileName: String?
    let videoFileName: String?
    /// Set for a copy with another cover. The app cannot know whether the Lock Screen accepts such a cover.
    var hasNewCover: Bool? = nil

    var canShareToAndroidDirectly: Bool {
        photoFileName != nil && videoFileName != nil
    }
}

// MARK: - Atomic Recent Store

/// Atomically persists recent Studio creations and transfer imports in
/// `Application Support/LivePhotoStudio/recent.json` alongside cached Live Photo pairs.
@MainActor
final class RecentStore: ObservableObject {
    @Published private(set) var items: [RecentItem] = []
    @Published private(set) var damagedHistoryNotice: String?

    private static let maxStoredItems = 50
    private let fileManager = FileManager.default
    let appSupportDirectory: URL
    let mediaDirectoryURL: URL
    private let indexFileURL: URL

    init() {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let root = base.appendingPathComponent("LivePhotoStudio", isDirectory: true)
        self.appSupportDirectory = root
        self.mediaDirectoryURL = root.appendingPathComponent("RecentMedia", isDirectory: true)
        self.indexFileURL = root.appendingPathComponent("recent.json")
        ensureDirectories()
        loadFromDisk()
    }

    // MARK: Public Queries

    func thumbnailURL(for item: RecentItem) -> URL? {
        guard let name = item.thumbnailFileName else { return nil }
        let url = mediaDirectoryURL.appendingPathComponent(name)
        return fileManager.fileExists(atPath: url.path) ? url : nil
    }

    func photoURL(for item: RecentItem) -> URL? {
        guard let name = item.photoFileName else { return nil }
        let url = mediaDirectoryURL.appendingPathComponent(name)
        return fileManager.fileExists(atPath: url.path) ? url : nil
    }

    func videoURL(for item: RecentItem) -> URL? {
        guard let name = item.videoFileName else { return nil }
        let url = mediaDirectoryURL.appendingPathComponent(name)
        return fileManager.fileExists(atPath: url.path) ? url : nil
    }

    func thumbnailImage(for item: RecentItem) -> UIImage? {
        guard let url = thumbnailURL(for: item) ?? photoURL(for: item),
              let data = try? Data(contentsOf: url) else {
            return nil
        }
        return UIImage(data: data)
    }

    // MARK: Mutations

    func recordStudioCreation(_ result: StudioCreationResult) {
        let item = RecentItem(
            id: UUID(),
            createdAt: Date(),
            title: result.title,
            kind: .created,
            width: result.width,
            height: result.height,
            durationSec: result.durationSec,
            fps: result.fps,
            frameCount: result.frameCount,
            mode: result.mode,
            wallpaperReady: result.wallpaperReady,
            wallpaperScore: result.wallpaperScore,
            thumbnailFileName: result.thumbnailURL?.lastPathComponent,
            photoFileName: result.photoURL.lastPathComponent,
            videoFileName: result.videoURL.lastPathComponent
        )
        insertItem(item)
    }

    /// Keeps a copy of a Live Photo with another cover as a new entry. Like every photo that is not a frame of its movie,
    /// it is not called ready: iOS compares the two, and the app cannot.
    func addCopy(of item: RecentItem, movieURL: URL, withCover pictureURL: URL) async throws {
        let directory = mediaDirectoryURL
        let (made, preview) = try await Task.detached(priority: .userInitiated) {
            let made = try await LivePhotoTools.copy(movieURL: movieURL, withCover: pictureURL, to: directory)
            return (made, ImageEncoder.makePreviewJPEG(from: made.photoURL, maxPixelSize: 900))
        }.value
        let thumbnail = directory.appendingPathComponent("\(made.photoURL.deletingPathExtension().lastPathComponent)-thumb.jpg")
        let hasThumbnail = (try? preview?.write(to: thumbnail, options: .atomic)) != nil
        insertItem(RecentItem(
            id: UUID(), createdAt: Date(), title: item.title, kind: item.kind, width: item.width, height: item.height,
            durationSec: item.durationSec, fps: item.fps, frameCount: item.frameCount, mode: item.mode,
            wallpaperReady: false, wallpaperScore: item.wallpaperScore,
            thumbnailFileName: hasThumbnail ? thumbnail.lastPathComponent : nil,
            photoFileName: made.photoURL.lastPathComponent, videoFileName: made.videoURL.lastPathComponent,
            hasNewCover: true
        ))
    }

    func recordImportedTransfer(
        title: String,
        kind: RecentItemKind,
        previewJPEGData: Data?,
        durationSec: Double,
        wallpaperReady: Bool
    ) {
        ensureDirectories()
        var thumbName: String?
        if let previewJPEGData {
            let name = "thumb-\(UUID().uuidString.lowercased()).jpg"
            let url = mediaDirectoryURL.appendingPathComponent(name)
            if (try? previewJPEGData.write(to: url, options: .atomic)) != nil {
                thumbName = name
            }
        }
        let item = RecentItem(
            id: UUID(),
            createdAt: Date(),
            title: title.isEmpty ? (kind == .fromAndroid ? L10n.tr("recent.defaultAndroid") : L10n.tr("recent.defaultPC")) : title,
            kind: kind,
            width: 0,
            height: 0,
            durationSec: max(0, durationSec),
            fps: 0,
            frameCount: 0,
            mode: "imported",
            wallpaperReady: wallpaperReady,
            wallpaperScore: nil,
            thumbnailFileName: thumbName,
            photoFileName: nil,
            videoFileName: nil
        )
        insertItem(item)
    }

    func delete(_ item: RecentItem) {
        items.removeAll { $0.id == item.id }
        removeMediaFiles(for: item)
        saveToDisk()
    }

    func delete(at offsets: IndexSet) {
        let removed = offsets.compactMap { idx -> RecentItem? in
            items.indices.contains(idx) ? items[idx] : nil
        }
        for item in removed {
            removeMediaFiles(for: item)
        }
        items.remove(atOffsets: offsets)
        saveToDisk()
    }

    func clearAll() {
        for item in items {
            removeMediaFiles(for: item)
        }
        items.removeAll()
        saveToDisk()
    }

    // MARK: Persistence

    private func insertItem(_ item: RecentItem) {
        items.insert(item, at: 0)
        if items.count > Self.maxStoredItems {
            let overflow = items.suffix(from: Self.maxStoredItems)
            for old in overflow {
                removeMediaFiles(for: old)
            }
            items = Array(items.prefix(Self.maxStoredItems))
        }
        saveToDisk()
    }

    private func ensureDirectories() {
        try? fileManager.createDirectory(at: appSupportDirectory, withIntermediateDirectories: true)
        try? fileManager.createDirectory(at: mediaDirectoryURL, withIntermediateDirectories: true)
    }

    private func loadFromDisk() {
        guard fileManager.fileExists(atPath: indexFileURL.path) else {
            items = []
            return
        }
        do {
            let data = try Data(contentsOf: indexFileURL)
            let decoder = JSONDecoder()
            decoder.dateDecodingStrategy = .iso8601
            items = try decoder.decode([RecentItem].self, from: data)
            damagedHistoryNotice = nil
        } catch {
            // Preserve damaged history instead of silently overwriting it.
            let stamp = Int(Date().timeIntervalSince1970)
            let backupURL = appSupportDirectory.appendingPathComponent("recent.damaged-\(stamp).json")
            try? fileManager.moveItem(at: indexFileURL, to: backupURL)
            items = []
            damagedHistoryNotice = L10n.tr("recent.damaged", backupURL.lastPathComponent)
        }
    }

    private func saveToDisk() {
        ensureDirectories()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(items) else { return }
        try? data.write(to: indexFileURL, options: .atomic)
    }

    private func removeMediaFiles(for item: RecentItem) {
        for name in [item.thumbnailFileName, item.photoFileName, item.videoFileName].compactMap({ $0 }) {
            let url = mediaDirectoryURL.appendingPathComponent(name)
            try? fileManager.removeItem(at: url)
        }
    }
}
