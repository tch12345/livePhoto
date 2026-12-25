@preconcurrency import AVFoundation
import CoreGraphics
import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import Photos
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

// MARK: - QR Code Generator (CoreImage)

/// Renders crisp, nearest-neighbor-ready QR code images using CoreImage's built-in generator.
enum QRCodeGenerator {
    private static let context = CIContext()

    static func makeImage(from text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cgImage)
    }
}

// MARK: - Live Photo Picker (PHPickerViewController)

/// SwiftUI wrapper around `PHPickerViewController` returning the picked asset's `localIdentifier`.
struct LivePhotoPicker: UIViewControllerRepresentable {
    let allowVideos: Bool
    let onPicked: (String?) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onPicked: onPicked)
    }

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration(photoLibrary: .shared())
        config.selectionLimit = 1
        config.filter = allowVideos ? .any(of: [.livePhotos, .videos]) : .livePhotos
        config.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ uiViewController: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        let onPicked: (String?) -> Void

        init(onPicked: @escaping (String?) -> Void) {
            self.onPicked = onPicked
        }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            onPicked(results.first?.assetIdentifier)
        }
    }
}

// MARK: - Studio Video Picker (Photos Library)

/// SwiftUI wrapper around `PHPickerViewController` configured for video selection.
/// Copies the selected movie immediately into a private temporary file so the caller never mutates
/// the user's source media and the file survives after the picker callback returns.
struct StudioVideoPicker: UIViewControllerRepresentable {
    let onPicked: (Result<(url: URL, title: String?), Error>) -> Void
    let onCancel: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onPicked: onPicked, onCancel: onCancel)
    }

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration()
        config.selectionLimit = 1
        config.filter = .videos
        config.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ uiViewController: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        let onPicked: (Result<(url: URL, title: String?), Error>) -> Void
        let onCancel: () -> Void

        init(
            onPicked: @escaping (Result<(url: URL, title: String?), Error>) -> Void,
            onCancel: @escaping () -> Void
        ) {
            self.onPicked = onPicked
            self.onCancel = onCancel
        }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            guard let itemProvider = results.first?.itemProvider else {
                onCancel()
                return
            }
            let suggestedTitle = itemProvider.suggestedName
            let typeId = UTType.movie.identifier
            guard itemProvider.hasItemConformingToTypeIdentifier(typeId) else {
                onPicked(.failure(CompanionError.invalidMedia("所选项目不是受支持的视频格式 / Selected item is not a supported video")))
                return
            }

            itemProvider.loadFileRepresentation(forTypeIdentifier: typeId) { [onPicked] sourceURL, error in
                if let error {
                    DispatchQueue.main.async {
                        onPicked(.failure(error))
                    }
                    return
                }
                guard let sourceURL else {
                    DispatchQueue.main.async {
                        onPicked(.failure(CompanionError.invalidMedia("无法读取所选视频 / Could not read selected video")))
                    }
                    return
                }
                let ext = sourceURL.pathExtension.isEmpty ? "mov" : sourceURL.pathExtension
                let destURL = FileManager.default.temporaryDirectory
                    .appendingPathComponent("lp-picked-\(UUID().uuidString).\(ext)")
                do {
                    if FileManager.default.fileExists(atPath: destURL.path) {
                        try FileManager.default.removeItem(at: destURL)
                    }
                    try FileManager.default.copyItem(at: sourceURL, to: destURL)
                    let fallbackName = (sourceURL.lastPathComponent as NSString).deletingPathExtension
                    let title = (suggestedTitle?.isEmpty == false) ? suggestedTitle : fallbackName
                    DispatchQueue.main.async {
                        onPicked(.success((destURL, title)))
                    }
                } catch {
                    DispatchQueue.main.async {
                        onPicked(.failure(error))
                    }
                }
            }
        }
    }
}

// MARK: - Studio Video Document Picker (Files / iCloud Drive / iPad External Drives)

/// SwiftUI wrapper around `UIDocumentPickerViewController` allowing iPhone & iPad users to open
/// video files from the Files app, iCloud Drive, or USB-C drives (always copied to keep source untouched).
struct VideoDocumentPicker: UIViewControllerRepresentable {
    let onPicked: (Result<(url: URL, title: String?), Error>) -> Void
    let onCancel: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onPicked: onPicked, onCancel: onCancel)
    }

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        let types: [UTType] = [.movie, .mpeg4Movie, .quickTimeMovie]
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: types, asCopy: true)
        picker.allowsMultipleSelection = false
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ uiViewController: UIDocumentPickerViewController, context: Context) {}

    final class Coordinator: NSObject, UIDocumentPickerDelegate {
        let onPicked: (Result<(url: URL, title: String?), Error>) -> Void
        let onCancel: () -> Void

        init(
            onPicked: @escaping (Result<(url: URL, title: String?), Error>) -> Void,
            onCancel: @escaping () -> Void
        ) {
            self.onPicked = onPicked
            self.onCancel = onCancel
        }

        func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
            onCancel()
        }

        func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
            guard let pickedURL = urls.first else {
                onCancel()
                return
            }
            let ext = pickedURL.pathExtension.isEmpty ? "mov" : pickedURL.pathExtension
            let title = (pickedURL.lastPathComponent as NSString).deletingPathExtension
            let destURL = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-doc-\(UUID().uuidString).\(ext)")
            do {
                if FileManager.default.fileExists(atPath: destURL.path) {
                    try FileManager.default.removeItem(at: destURL)
                }
                try FileManager.default.copyItem(at: pickedURL, to: destURL)
                onPicked(.success((destURL, title)))
            } catch {
                onPicked(.failure(error))
            }
        }
    }
}

// MARK: - QR Scanner Sheet (AVCaptureSession)

/// SwiftUI sheet presenting a full-screen camera QR code scanner.
struct QRScannerSheet: UIViewControllerRepresentable {
    let onScanned: (String) -> Void

    func makeUIViewController(context: Context) -> QRScannerController {
        let controller = QRScannerController()
        controller.onScanned = onScanned
        return controller
    }

    func updateUIViewController(_ uiViewController: QRScannerController, context: Context) {}
}

/// UIKit camera controller that decodes the first QR payload and stops the capture session cleanly.
final class QRScannerController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onScanned: ((String) -> Void)?

    private let session = AVCaptureSession()
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var didFinish = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else { return }
        session.addInput(input)

        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]

        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.frame = view.bounds
        preview.videoGravity = .resizeAspectFill
        view.layer.addSublayer(preview)
        previewLayer = preview

        let captureSession = session
        DispatchQueue.global(qos: .userInitiated).async {
            captureSession.startRunning()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        if session.isRunning {
            session.stopRunning()
        }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !didFinish,
              let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let value = obj.stringValue else { return }
        didFinish = true
        session.stopRunning()
        onScanned?(value)
    }
}
