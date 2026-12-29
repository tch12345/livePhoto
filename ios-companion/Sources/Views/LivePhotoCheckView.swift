import PhotosUI
import SwiftUI

/// Tells whether a Live Photo from the library can move on the Lock Screen.
struct LivePhotoCheckView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var isPicking = false
    @State private var isChecking = false
    @State private var report: WallpaperReadinessReport?
    @State private var errorMessage: String?
    @State private var work: Task<Void, Never>?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 12) {
                    if isChecking {
                        ProgressView(L10n.tr("livecheck.running")).padding(.vertical, 60)
                    } else if let report {
                        result(report)
                    } else {
                        start
                    }
                }
                .frame(maxWidth: 560)
                .frame(maxWidth: .infinity)
                .padding(16)
            }
            .background(Color(uiColor: .systemGroupedBackground))
            .navigationTitle(L10n.tr("livecheck.title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarTrailing) { Button(L10n.tr("livecheck.done")) { dismiss() } }
            }
        }
        .sheet(isPresented: $isPicking) {
            LivePhotoCheckPicker { provider in
                isPicking = false
                if let provider { check(provider) }
            }
            .ignoresSafeArea()
        }
        .onDisappear { work?.cancel() }
    }

    private var start: some View {
        VStack(spacing: 18) {
            Image(systemName: "livephoto")
                .font(.system(size: 46, weight: .light))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            HStack(spacing: 0) {
                Text(L10n.tr("livecheck.question")).font(.title3.bold())
                HelpTip("livecheck.help")
            }
            if let errorMessage {
                Text(errorMessage).font(.subheadline).foregroundStyle(.red).multilineTextAlignment(.center)
            }
            chooseButton.buttonStyle(.borderedProminent)
        }
        .padding(.vertical, 40)
    }

    private var chooseButton: some View {
        Button { isPicking = true } label: {
            Text(L10n.tr("livecheck.choose")).frame(minWidth: 120, minHeight: 32)
        }
        .frame(minHeight: 44)
    }

    @ViewBuilder
    private func result(_ report: WallpaperReadinessReport) -> some View {
        let problems = report.checks.filter { $0.status != .pass }
        let passed = report.checks.filter { $0.status == .pass }
        HStack(spacing: 10) {
            Image(systemName: report.verdict.symbolName)
                .foregroundStyle(report.verdict == .pass ? Color.green : report.verdict == .risk ? .orange : .red)
            Text(L10n.tr(report.ready ? "livecheck.pass" : "livecheck.fail")).font(.headline)
            Spacer(minLength: 0)
        }
        .quietCard()
        VStack(alignment: .leading, spacing: 10) {
            ForEach(problems) { CheckProblemRow(item: $0) }
            DisclosureGroup {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(passed) { CheckValueRow(title: $0.title, value: $0.detail) }
                }
                .padding(.top, 6)
            } label: {
                Text(L10n.tr("verdict.passed", passed.count))
                    .font(.subheadline)
                    .foregroundStyle(Color.primary)
                    .frame(minHeight: 32)
            }
        }
        .quietCard()
        chooseButton.buttonStyle(.bordered)
    }

    private func check(_ provider: NSItemProvider) {
        work?.cancel()
        report = nil
        errorMessage = nil
        isChecking = true
        work = Task {
            do {
                let found = try await LivePhotoChecker.check(provider)
                if !Task.isCancelled { report = found }
            } catch {
                if !Task.isCancelled { errorMessage = error.localizedDescription }
            }
            if !Task.isCancelled { isChecking = false }
        }
    }
}

/// The system picker. It hands over only the chosen photo, so the app needs no access to the library.
private struct LivePhotoCheckPicker: UIViewControllerRepresentable {
    let onFinish: (NSItemProvider?) -> Void

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration()
        config.filter = .livePhotos
        config.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ picker: PHPickerViewController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(onFinish: onFinish) }

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        private let onFinish: (NSItemProvider?) -> Void

        init(onFinish: @escaping (NSItemProvider?) -> Void) { self.onFinish = onFinish }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            onFinish(results.first?.itemProvider)
        }
    }
}
