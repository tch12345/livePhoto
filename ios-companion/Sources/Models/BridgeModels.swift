import Foundation

// MARK: - Navigation & Flow State

/// Top-level transfer mode tab in the companion interface.
enum BridgeTab: String, CaseIterable, Identifiable, Sendable {
    case directAndroid
    case pcBridge

    var id: String { rawValue }
}

/// Distinguishes which PC bridge workflow triggered the QR scanner.
enum ScanPurpose: Sendable {
    case receiveFromPC
    case sendToPC
}

/// Distinguishes which outbound workflow triggered the Photos picker.
enum PickerPurpose: Sendable {
    case sendToAndroidDirect
    case sendToPC
}

/// Role of the on-device local HTTP server during direct Android transfers.
enum DirectServerKind: Equatable, Sendable {
    case serveToAndroid
    case receiveFromAndroid
}

// MARK: - Network & Session Models

/// An active IPv4 local network interface suitable for peer-to-peer transfers.
struct NetworkEndpointInfo: Equatable, Sendable {
    let ip: String
    let interfaceName: String
    let isHotspot: Bool

    var label: String {
        if isHotspot {
            return "个人热点 / Hotspot (\(interfaceName))"
        }
        return "Wi-Fi (\(interfaceName))"
    }
}

/// State of an active on-device HTTP session serving or receiving Android Motion Photos.
struct ActiveDirectSession: Equatable, Sendable {
    let kind: DirectServerKind
    let port: UInt16
    let token: String
    let endpoints: [NetworkEndpointInfo]
    var selectedEndpointIndex: Int
    let filename: String
    var transferCount: Int
    var lastEventText: String

    var currentEndpoint: NetworkEndpointInfo {
        endpoints[min(selectedEndpointIndex, max(0, endpoints.count - 1))]
    }

    var shareURL: String {
        "http://\(currentEndpoint.ip):\(port)/\(token)/"
    }
}

// MARK: - PC Transfer Manifest & Results

/// Manifest served by LivePhoto Studio on Windows/macOS for PC -> iPhone Wi-Fi transfer.
struct TransferManifest: Decodable, Sendable {
    let version: Int
    let title: String
    let photo_filename: String
    let video_filename: String
    let photo_url: String
    let video_url: String
}

/// Summary of a Live Photo imported from LivePhoto Studio on PC.
struct PCImportResult: Sendable {
    let title: String
    let previewJPEGData: Data?
}

/// Summary of an unmodified Live Photo or video uploaded from iPhone to PC.
struct PCUploadResult: Sendable {
    let fileCount: Int
    let sentCompletePair: Bool
}

// MARK: - Codec & Media Results

/// Parsed components of an Android Motion Photo `.jpg`.
struct ParsedMotionPhoto: Sendable {
    let jpegData: Data
    let mp4Data: Data
    let presentationTimestampUs: Int64
}

/// Unmodified `.HEIC`/`.JPG` and `.MOV` files exported from PhotoKit.
struct ExportedLivePhotoPair: Sendable {
    let photoURL: URL
    let videoURL: URL
}

/// Result of assembling an Android Motion Photo (`MVIMG_*.jpg`) from an iPhone Live Photo.
struct AndroidMotionBuildResult: Sendable {
    let outputURL: URL
    let previewJPEGData: Data
    let filename: String
    let fileSizeBytes: Int
}

/// Result of importing an Android Motion Photo or video into iPhone Photos as a native Live Photo.
struct ImportedLivePhotoResult: Sendable {
    let previewJPEGData: Data?
    let title: String
    let durationSec: Double
}

// MARK: - Errors

/// Domain errors surfaced across codec, media, PhotoKit, and networking layers.
enum CompanionError: LocalizedError, Sendable {
    case noLocalNetwork
    case invalidJPEG
    case emptyVideo
    case notMotionPhoto
    case invalidMedia(String)
    case exportFailed(String)
    case writeFailed(String)
    case serverFailed(String)
    case networkFailed(String)
    case photoLibrary(String)

    var errorDescription: String? {
        switch self {
        case .noLocalNetwork:
            return "未检测到可用局域网地址，请连接 Wi-Fi 或开启 iPhone 个人热点后重试。\nNo Wi-Fi or Personal Hotspot IPv4 address detected."
        case .invalidJPEG:
            return "图片不是有效的 JPEG 文件。\nImage is not a valid JPEG."
        case .emptyVideo:
            return "动态照片中的视频数据为空。\nEmbedded video payload is empty."
        case .notMotionPhoto:
            return "该图片不包含安卓动态照片视频（未找到 Motion Photo / MicroVideo 数据）。\nNo Motion Photo video found in this image."
        case .invalidMedia(let detail):
            return "媒体解析失败：\(detail)\nMedia error: \(detail)"
        case .exportFailed(let detail):
            return "视频封装失败：\(detail)\nVideo export failed: \(detail)"
        case .writeFailed(let detail):
            return "文件写入失败：\(detail)\nWrite failed: \(detail)"
        case .serverFailed(let detail):
            return "本地传输服务启动失败：\(detail)\nLocal HTTP server failed: \(detail)"
        case .networkFailed(let detail):
            return detail
        case .photoLibrary(let detail):
            return detail
        }
    }
}
