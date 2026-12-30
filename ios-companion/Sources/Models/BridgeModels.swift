import Foundation

// MARK: - Navigation & Flow State

/// Top-level transfer mode tab in the companion interface.
enum BridgeTab: String, CaseIterable, Identifiable, Sendable {
    case directAndroid
    case pcBridge
    /// Any network, through `livephoto-p2p`.
    case anywhere

    var id: String { rawValue }
}

/// Distinguishes which PC bridge workflow triggered the QR scanner.
enum ScanPurpose: Sendable {
    case receiveFromPC
    case sendToPC
    case receiveAnywhere
}

/// Distinguishes which outbound workflow triggered the Photos picker.
enum PickerPurpose: Sendable {
    case sendToAndroidDirect
    case sendToPC
    case sendAnywhere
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
            return L10n.tr("network.hotspot", interfaceName)
        }
        return L10n.tr("network.wifi", interfaceName)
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
    let wallpaperReady: Bool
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

    init(_ error: PhotoFileError) {
        switch error {
        case .NotAJpeg: self = .invalidJPEG
        case .NotAnMp4: self = .emptyVideo
        case .NotAMotionPhoto: self = .notMotionPhoto
        case .VideoTooLarge: self = .writeFailed(error.localizedDescription)
        case .File(let reason): self = .writeFailed(reason)
        }
    }

    var errorDescription: String? {
        switch self {
        case .noLocalNetwork:
            return L10n.tr("error.noLocalNetwork")
        case .invalidJPEG:
            return L10n.tr("error.invalidJPEG")
        case .emptyVideo:
            return L10n.tr("error.emptyVideo")
        case .notMotionPhoto:
            return L10n.tr("error.notMotionPhoto")
        case .invalidMedia(let detail):
            return L10n.tr("error.invalidMedia", detail)
        case .exportFailed(let detail):
            return L10n.tr("error.exportFailed", detail)
        case .writeFailed(let detail):
            return L10n.tr("error.writeFailed", detail)
        case .serverFailed(let detail):
            return L10n.tr("error.serverFailed", detail)
        case .networkFailed(let detail):
            return detail
        case .photoLibrary(let detail):
            return detail
        }
    }
}
