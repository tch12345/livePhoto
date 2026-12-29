import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// The system share sheet.
struct ShareSheet: UIViewControllerRepresentable {
    let files: [URL]
    let onFinish: () -> Void

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let sheet = UIActivityViewController(activityItems: files, applicationActivities: nil)
        sheet.completionWithItemsHandler = { activity, completed, _, _ in
            // A cancelled activity leads back to the sheet; without an activity the sheet itself was closed.
            if completed || activity == nil { onFinish() }
        }
        return sheet
    }

    func updateUIViewController(_ sheet: UIActivityViewController, context: Context) {}
}

/// Makes a copy of a Live Photo with a picture from the library as its cover.
struct ChangeCoverView: View {
    let item: RecentItem
    let movieURL: URL
    @ObservedObject var recentStore: RecentStore
    let onSaved: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var picture: URL?
    @State private var preview: UIImage?
    @State private var isPicking = false
    @State private var isSaving = false
    @State private var errorMessage: String?

    private var shape: CGFloat { item.width > 0 && item.height > 0 ? CGFloat(item.width) / CGFloat(item.height) : 9.0 / 16 }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    // Filled from the centre, exactly as it is cut.
                    Color(uiColor: .tertiarySystemGroupedBackground)
                        .overlay {
                            if let image = preview ?? recentStore.thumbnailImage(for: item) {
                                Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                            }
                        }
                        .overlay { if isSaving { ProgressView().controlSize(.large) } }
                        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .aspectRatio(shape, contentMode: .fit)
                        .frame(maxHeight: 420)
                        .accessibilityHidden(true)

                    Text(L10n.tr("tools.coverNote"))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    if let errorMessage {
                        Text(errorMessage).font(.subheadline).foregroundStyle(.red).multilineTextAlignment(.center)
                    }

                    if picture == nil {
                        chooseButton.buttonStyle(.borderedProminent)
                    } else {
                        Button { save() } label: {
                            Text(L10n.tr("tools.coverSave")).frame(maxWidth: .infinity, minHeight: 32)
                        }
                        .buttonStyle(.borderedProminent)
                        chooseButton.buttonStyle(.bordered)
                    }
                }
                .disabled(isSaving)
                .frame(maxWidth: 420)
                .padding(16)
                .frame(maxWidth: .infinity)
            }
            .background(Color(uiColor: .systemGroupedBackground))
            .navigationTitle(L10n.tr("tools.coverTitle"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button(L10n.tr("recent.clearDialog.cancel")) { dismiss() }.disabled(isSaving)
                }
            }
        }
        .interactiveDismissDisabled(isSaving)
        .sheet(isPresented: $isPicking) {
            PicturePicker { result in
                isPicking = false
                switch result {
                case .success(let url)?: use(url)
                case .failure(let error)?: errorMessage = error.localizedDescription
                case nil: break
                }
            }
            .ignoresSafeArea()
        }
        .onDisappear { dropPicture() }
    }

    private var chooseButton: some View {
        Button { isPicking = true } label: {
            Text(L10n.tr("tools.coverPicker")).frame(maxWidth: .infinity, minHeight: 32)
        }
    }

    private func use(_ url: URL) {
        dropPicture()
        errorMessage = nil
        guard let image = ImageEncoder.makePreviewJPEG(from: url, maxPixelSize: 1200).flatMap(UIImage.init(data:)) else {
            try? FileManager.default.removeItem(at: url)
            errorMessage = L10n.tr("error.pictureUnreadable")
            return
        }
        (picture, preview) = (url, image)
    }

    /// Only the app's own copy.
    private func dropPicture() {
        if let picture { try? FileManager.default.removeItem(at: picture) }
        (picture, preview) = (nil, nil)
    }

    private func save() {
        guard let picture else { return }
        isSaving = true
        errorMessage = nil
        Task {
            do {
                try await recentStore.addCopy(of: item, movieURL: movieURL, withCover: picture)
                onSaved()
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
            }
            isSaving = false
        }
    }
}

/// The system picker for one picture. nil when it was cancelled.
private struct PicturePicker: UIViewControllerRepresentable {
    let onPicked: (Result<URL, Error>?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onPicked: onPicked) }

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration()
        config.filter = .images
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ picker: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        private let onPicked: (Result<URL, Error>?) -> Void

        init(onPicked: @escaping (Result<URL, Error>?) -> Void) { self.onPicked = onPicked }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            guard let provider = results.first?.itemProvider else { return onPicked(nil) }
            PickedFile.copy(provider, as: .image, problem: "error.pictureUnreadable") { [onPicked] result in
                DispatchQueue.main.async { onPicked(result.map(\.url)) }
            }
        }
    }
}
