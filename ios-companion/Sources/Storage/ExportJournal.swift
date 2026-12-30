import Foundation

/// Notes a running export in a small file. iOS can close the app without a word, and then this is all that tells
/// the user, at the next start, that the Live Photo was not finished and what the app was doing.
final class ExportJournal: @unchecked Sendable {
    struct Note: Codable, Equatable {
        var step: String
        /// The most memory the app used until then.
        var peakMB: Int
    }

    static let shared = ExportJournal(folder: FileManager.default.temporaryDirectory)

    private let file: URL
    private let folder: URL
    private let queue = DispatchQueue(label: "com.livephotostudio.ios.export-journal")
    private var note: Note?
    private var timer: DispatchSourceTimer?

    init(folder: URL) {
        self.folder = folder
        file = folder.appendingPathComponent("export-note.json")
    }

    func begin() {
        queue.sync {
            note = Note(step: "", peakMB: 0)
            write()
            let timer = DispatchSource.makeTimerSource(queue: queue)
            timer.schedule(deadline: .now() + 0.5, repeating: 0.5)
            timer.setEventHandler { [weak self] in self?.write() }
            timer.resume()
            self.timer = timer
        }
    }

    func reached(_ step: String) {
        queue.async {
            guard self.note != nil else { return }
            self.note?.step = step
            self.write()
        }
    }

    /// The export finished or failed with an error that was shown.
    func end() {
        queue.sync {
            timer?.cancel()
            (timer, note) = (nil, nil)
            try? FileManager.default.removeItem(at: file)
        }
    }

    /// What the last start of the app left behind: the note of an export that never ended, and the app's own temporary
    /// files. Only at launch, when no video is open and Undo is empty, so nothing can still need them.
    func collectAfterLaunch() -> Note? {
        let found = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode(Note.self, from: $0) }
        try? FileManager.default.removeItem(at: file)
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] where name.hasPrefix("lp-") {
            try? FileManager.default.removeItem(at: folder.appendingPathComponent(name))
        }
        return found
    }

    private func write() {
        guard var note else { return }
        note.peakMB = max(note.peakMB, Self.usedMB())
        self.note = note
        try? JSONEncoder().encode(note).write(to: file, options: .atomic)
    }

    /// What iOS counts when it decides whether the app uses too much.
    private static func usedMB() -> Int {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return result == KERN_SUCCESS ? Int(info.phys_footprint / 1_000_000) : 0
    }
}
