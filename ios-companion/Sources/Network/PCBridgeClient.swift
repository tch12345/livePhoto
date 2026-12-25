import Foundation
import Photos

// MARK: - Protocol

/// Contract for two-way LAN transfers between iPhone and LivePhoto Studio on Windows/macOS.
protocol PCBridgeClientProtocol: Sendable {
    func resolveManifestURL(from raw: String) -> String?

    func downloadAndSaveLivePhoto(
        from manifestURLString: String,
        onStatus: @escaping @Sendable (String) -> Void
    ) async throws -> PCImportResult

    func uploadLivePhotoPair(
        localIdentifier: String,
        targetBaseURL: String,
        onProgress: @escaping @Sendable (String, Data?) -> Void
    ) async throws -> PCUploadResult
}

// MARK: - Implementation

/// Handles Mode 3 (PC -> iPhone manifest download + PhotoKit save) and Mode 4 (iPhone -> PC
/// unmodified `.HEIC` + `.MOV` upload + `/done` notification).
struct PCBridgeClient: PCBridgeClientProtocol {
    private let exporter: any LivePhotoExporting

    init(exporter: any LivePhotoExporting = LivePhotoExporter()) {
        self.exporter = exporter
    }

    // MARK: URL Resolution

    /// Extracts or normalizes a `manifest.json` URL from a scanned QR payload or `livephotostudio://` deep link.
    func resolveManifestURL(from raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        if let url = URL(string: trimmed),
           url.scheme == "livephotostudio",
           let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
           let manifest = components.queryItems?.first(where: { $0.name == "manifest" })?.value {
            return manifest
        }

        if trimmed.hasSuffix("/manifest.json") {
            return trimmed
        }
        return trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/")) + "/manifest.json"
    }

    // MARK: Mode 3 — PC -> iPhone Import

    func downloadAndSaveLivePhoto(
        from manifestURLString: String,
        onStatus: @escaping @Sendable (String) -> Void
    ) async throws -> PCImportResult {
        guard let url = URL(string: manifestURLString) else {
            throw CompanionError.networkFailed("传输链接无效 / Invalid transfer URL.")
        }

        let (data, response) = try await URLSession.shared.data(from: url)
        if let http = response as? HTTPURLResponse, http.statusCode != 200 {
            throw CompanionError.networkFailed(
                "连接失败（HTTP \(http.statusCode)），请确认电脑端传输弹窗未关闭。\nConnection failed (HTTP \(http.statusCode))."
            )
        }

        let manifest = try JSONDecoder().decode(TransferManifest.self, from: data)
        guard let photoRemote = URL(string: manifest.photo_url),
              let videoRemote = URL(string: manifest.video_url) else {
            throw CompanionError.networkFailed("传输清单中的文件地址无效 / Invalid media URLs in manifest.")
        }

        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-import-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let (photoTmp, _) = try await URLSession.shared.download(from: photoRemote)
        let photoLocal = tempDir.appendingPathComponent(manifest.photo_filename)
        try FileManager.default.moveItem(at: photoTmp, to: photoLocal)
        let previewData = ImageEncoder.makePreviewJPEG(from: photoLocal, maxPixelSize: 1200)

        let (videoTmp, _) = try await URLSession.shared.download(from: videoRemote)
        let videoLocal = tempDir.appendingPathComponent(manifest.video_filename)
        try FileManager.default.moveItem(at: videoTmp, to: videoLocal)

        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            throw CompanionError.photoLibrary("没有相册写入权限，请在「设置 > 隐私 > 照片」中允许添加照片。\nPhotos permission denied.")
        }

        onStatus("正在写入 iPhone 系统相册（原生实况照片）…\nSaving native Live Photo to Photos...")
        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, fileURL: photoLocal, options: nil)
            request.addResource(with: .pairedVideo, fileURL: videoLocal, options: nil)
        }

        return PCImportResult(title: manifest.title, previewJPEGData: previewData)
    }

    // MARK: Mode 4 — iPhone -> PC Unmodified Upload

    func uploadLivePhotoPair(
        localIdentifier: String,
        targetBaseURL: String,
        onProgress: @escaping @Sendable (String, Data?) -> Void
    ) async throws -> PCUploadResult {
        let base = targetBaseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let uploadURL = URL(string: "\(base)/upload"),
              let doneURL = URL(string: "\(base)/done") else {
            throw CompanionError.networkFailed("电脑上传地址无效，请重新扫描电脑上的「扫码上传」二维码。\nInvalid PC upload URL.")
        }

        guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [localIdentifier], options: nil).firstObject else {
            throw CompanionError.photoLibrary("无法读取所选照片，请确认已授权完整相册访问权限。\nCould not access the selected asset.")
        }

        let resources = PHAssetResource.assetResources(for: asset)
        let photoRes = resources.first(where: { $0.type == .fullSizePhoto })
            ?? resources.first(where: { $0.type == .photo })
        let videoRes = resources.first(where: { $0.type == .fullSizePairedVideo })
            ?? resources.first(where: { $0.type == .pairedVideo })
            ?? resources.first(where: { $0.type == .fullSizeVideo })
            ?? resources.first(where: { $0.type == .video })

        var toSend: [(resource: PHAssetResource, filename: String)] = []
        let baseStem = "LIVE_\(Int(Date().timeIntervalSince1970))"
        if let photo = photoRes {
            let ext = (photo.originalFilename as NSString).pathExtension
            let safeExt = ext.isEmpty ? "HEIC" : ext
            toSend.append((photo, "\(baseStem).\(safeExt)"))
        }
        if let video = videoRes {
            let ext = (video.originalFilename as NSString).pathExtension
            let safeExt = ext.isEmpty ? "MOV" : ext
            toSend.append((video, "\(baseStem).\(safeExt)"))
        }

        guard !toSend.isEmpty else {
            throw CompanionError.photoLibrary("所选项目不包含图片或视频资源。\nSelected item has no exportable media.")
        }

        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-send-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let opts = PHAssetResourceRequestOptions()
        opts.isNetworkAccessAllowed = true

        for (idx, item) in toSend.enumerated() {
            onProgress("正在发送第 \(idx + 1)/\(toSend.count) 个文件（\(item.filename)）…\nUploading \(item.filename)...", nil)
            let localFile = tempDir.appendingPathComponent(item.filename)
            try await exporter.writeAssetResource(item.resource, to: localFile, options: opts)
            if idx == 0, let thumb = ImageEncoder.makePreviewJPEG(from: localFile, maxPixelSize: 1200) {
                onProgress("正在发送第 \(idx + 1)/\(toSend.count) 个文件（\(item.filename)）…\nUploading \(item.filename)...", thumb)
            }

            var req = URLRequest(url: uploadURL)
            req.httpMethod = "POST"
            let encodedName = item.filename.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? item.filename
            req.setValue(encodedName, forHTTPHeaderField: "X-Filename")
            let (_, resp) = try await URLSession.shared.upload(for: req, fromFile: localFile)
            if let http = resp as? HTTPURLResponse, http.statusCode != 200 {
                throw CompanionError.networkFailed(
                    "上传失败（HTTP \(http.statusCode)），请确认电脑扫码上传窗口未关闭。\nUpload failed (HTTP \(http.statusCode))."
                )
            }
        }

        var doneReq = URLRequest(url: doneURL)
        doneReq.httpMethod = "POST"
        _ = try? await URLSession.shared.data(for: doneReq)

        return PCUploadResult(fileCount: toSend.count, sentCompletePair: photoRes != nil && videoRes != nil)
    }
}
