import Foundation
import UIKit

/// Several videos, one after the other, each with the choices the Studio would start with. Like `ui/batch.js`.
@MainActor
final class BatchQueue: ObservableObject {
    /// A picked video. `copy` makes the app's own temporary copy, only when it is this video's turn.
    struct Source: Sendable {
        /// Names the video in the library, so it is not added twice.
        let id: String?
        let name: String
        let copy: @Sendable () async throws -> URL
    }

    enum State: Equatable { case waiting, working, done, failed }

    /// What is kept of a finished Live Photo. The files belong to the Recent list.
    struct Finished {
        let photoURL: URL
        let videoURL: URL
        let info: SourceInfo
        let wallpaperReady: Bool
    }

    struct Item: Identifiable {
        let id = UUID()
        let source: Source
        var state = State.waiting
        var thumbnail: UIImage?
        var error: String?
        var finished: Finished?
        var isInPhotos = false
    }

    /// The Recent list keeps 50 Live Photos, so results of one list are not pushed out before they are in Photos.
    static let capacity = 30

    @Published private(set) var items: [Item] = []
    @Published private(set) var isRunning = false
    @Published private(set) var isStopping = false
    @Published private(set) var isAddingToPhotos = false
    @Published private(set) var addedCount = 0
    @Published private(set) var photosError: String?
    @Published var removesSound = false
    @Published var keepsInfo = true

    private let engine: any VideoStudioProcessing
    private let addToPhotos: (URL, URL, SourceInfo) async throws -> Void

    init(
        engine: any VideoStudioProcessing,
        addToPhotos: @escaping (URL, URL, SourceInfo) async throws -> Void = PhotosSaver.add
    ) {
        self.engine = engine
        self.addToPhotos = addToPhotos
    }

    var isBusy: Bool { isRunning || isAddingToPhotos }
    var room: Int { max(0, Self.capacity - items.count) }
    var unsavedCount: Int { items.filter { $0.state == .done && !$0.isInPhotos }.count }

    func count(_ state: State) -> Int { items.filter { $0.state == state }.count }

    /// Adds videos that are not in the list yet.
    func add(_ sources: [Source]) {
        addedCount = 0
        var known = Set(items.compactMap(\.source.id))
        for source in sources where room > 0 {
            if let id = source.id, !known.insert(id).inserted { continue }
            items.append(Item(source: source))
        }
    }

    /// One at a time: a second one would only need more memory. A failed video never stops the others.
    func run(recentStore: RecentStore) async {
        guard !isBusy else { return }
        isRunning = true
        isStopping = false
        addedCount = 0
        photosError = nil
        UIApplication.shared.isIdleTimerDisabled = true
        while !isStopping, let next = items.first(where: { $0.state == .waiting }) {
            await convert(next, recentStore: recentStore)
        }
        UIApplication.shared.isIdleTimerDisabled = false
        isRunning = false
        isStopping = false
    }

    /// The video being converted is finished first.
    func stop() { isStopping = isRunning }

    func retry(_ id: UUID) {
        change(id) { item in
            guard item.state == .failed else { return }
            item.state = .waiting
            item.error = nil
        }
    }

    /// Takes a row off the list. A finished Live Photo stays in Recent.
    func remove(_ id: UUID) {
        guard !isAddingToPhotos else { return }
        items.removeAll { $0.id == id && $0.state != .working }
    }

    func clear() {
        guard !isBusy else { return }
        items = []
        addedCount = 0
        photosError = nil
    }

    func addAllToPhotos() async {
        guard !isBusy else { return }
        isAddingToPhotos = true
        addedCount = 0
        photosError = nil
        for item in items where item.state == .done && !item.isInPhotos {
            guard let finished = item.finished else { continue }
            do {
                try await addToPhotos(finished.photoURL, finished.videoURL, finished.info)
                change(item.id) { $0.isInPhotos = true }
                addedCount += 1
            } catch {
                // Stops at the first problem, such as missing permission: the others would fail the same way.
                photosError = error.localizedDescription
                break
            }
        }
        isAddingToPhotos = false
    }

    private func change(_ id: UUID, _ edit: (inout Item) -> Void) {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return }
        edit(&items[index])
    }

    private func convert(_ item: Item, recentStore: RecentStore) async {
        change(item.id) { $0.state = .working }
        do {
            let copy = try await item.source.copy()
            defer { try? FileManager.default.removeItem(at: copy) }
            let meta = try await engine.probeVideo(url: copy)
            let clip = StartingClip(total: meta.durationSec)
            var edit = ClipEdit()
            edit.settle = SmoothMotion.startingStrength(width: meta.width, height: meta.height)
            let info = meta.source.kept(keepsInfo)
            let result = try await engine.createLivePhoto(
                from: copy,
                title: item.source.name,
                startSec: clip.start,
                durationSec: clip.length,
                keyframeSec: clip.cover,
                losslessPassthrough: false,
                edit: edit,
                collageVideos: [],
                autoAdjustSize: WallpaperReadiness.lockScreenSize(width: meta.width, height: meta.height),
                targetFPS: WallpaperReadiness.lockScreenFPS(meta.fps),
                muted: removesSound,
                info: info,
                savesToPhotos: false,
                destinationDir: recentStore.mediaDirectoryURL,
                onProgress: { _, _ in }
            )
            recentStore.recordStudioCreation(result)
            let thumbnail = ImageEncoder.makePreviewJPEG(from: result.photoURL, maxPixelSize: 160).flatMap(UIImage.init(data:))
            change(item.id) {
                $0.state = .done
                $0.thumbnail = thumbnail
                $0.finished = Finished(
                    photoURL: result.photoURL, videoURL: result.videoURL, info: info, wallpaperReady: result.wallpaperReady
                )
            }
        } catch {
            change(item.id) {
                $0.state = .failed
                $0.error = error.localizedDescription
            }
        }
    }
}
