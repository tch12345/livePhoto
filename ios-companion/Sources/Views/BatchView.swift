import SwiftUI

/// Several videos at once. Each becomes one Live Photo with its recommended clip.
struct BatchView: View {
    @ObservedObject var batch: BatchQueue
    let recentStore: RecentStore

    @Environment(\.dismiss) private var dismiss
    @State private var isPicking = false

    var body: some View {
        NavigationStack {
            Group {
                if batch.items.isEmpty { start } else { list }
            }
            .background(Color(uiColor: .systemGroupedBackground))
            .navigationTitle(L10n.tr("batch.title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    if !batch.items.isEmpty {
                        Button { isPicking = true } label: { Image(systemName: "plus") }
                            .accessibilityLabel(L10n.tr("batch.add"))
                            .disabled(batch.room == 0 || batch.isAddingToPhotos)
                    }
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button(L10n.tr("livecheck.done")) { dismiss() }.disabled(batch.isBusy)
                }
            }
        }
        // The Studio must not convert at the same time.
        .interactiveDismissDisabled(batch.isBusy)
        .sheet(isPresented: $isPicking) {
            BatchVideoPicker(limit: batch.room) { sources in
                isPicking = false
                batch.add(sources)
            }
            .ignoresSafeArea()
        }
    }

    private var start: some View {
        ScrollView {
            VStack(spacing: 18) {
                Image(systemName: "square.stack")
                    .font(.system(size: 46, weight: .light))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                HStack(spacing: 0) {
                    Text(L10n.tr("batch.intro")).font(.title3.bold())
                    HelpTip("batch.help")
                }
                Button { isPicking = true } label: {
                    Text(L10n.tr("batch.add")).frame(minWidth: 120, minHeight: 32)
                }
                .buttonStyle(.borderedProminent)
                .frame(minHeight: 44)
            }
            .padding(.vertical, 56)
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity)
        }
    }

    private var list: some View {
        ScrollView {
            VStack(spacing: 12) {
                HStack(spacing: 0) {
                    Text(L10n.tr("batch.summary", batch.count(.done), batch.items.count))
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(.secondary)
                    HelpTip("batch.help")
                    Spacer(minLength: 8)
                    Button(L10n.tr("batch.clear")) { batch.clear() }
                        .font(.subheadline)
                        .frame(minHeight: 44)
                        .disabled(batch.isBusy)
                }

                LazyVStack(spacing: 0) {
                    ForEach(batch.items) { item in
                        row(item)
                        if item.id != batch.items.last?.id { Divider().padding(.leading, 68) }
                    }
                }
                .quietCard()

                VStack(spacing: 0) {
                    SwitchRow(L10n.tr("studio.mute.title"), helpKey: "studio.mute.help", isOn: $batch.removesSound)
                    Divider()
                    SwitchRow(L10n.tr("studio.keepInfo.title"), helpKey: "studio.keepInfo.help", isOn: $batch.keepsInfo)
                }
                .disabled(batch.isBusy)
                .quietCard()
            }
            .frame(maxWidth: 680)
            .padding(16)
            .frame(maxWidth: .infinity)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar }
    }

    // MARK: - Row

    private func row(_ item: BatchQueue.Item) -> some View {
        HStack(spacing: 12) {
            Color(uiColor: .tertiarySystemGroupedBackground)
                .overlay {
                    if let thumbnail = item.thumbnail {
                        Image(uiImage: thumbnail).resizable().aspectRatio(contentMode: .fill)
                    } else if item.state == .working {
                        ProgressView()
                    } else {
                        Image(systemName: "film").foregroundStyle(.secondary)
                    }
                }
                .frame(width: 56, height: 56)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 2) {
                Text(item.source.name)
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)
                HStack(spacing: 6) {
                    Circle()
                        .fill(dotColor(item))
                        .frame(width: 7, height: 7)
                    Text(stateText(item))
                        .font(.caption)
                        .foregroundStyle(stateColor(item))
                        .lineLimit(3)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)

            if item.state == .failed {
                Button(L10n.tr("batch.retry")) { batch.retry(item.id) }
                    .font(.subheadline)
                    .fixedSize()
                    .frame(minHeight: 44)
            }
            if item.state != .working {
                Button { batch.remove(item.id) } label: {
                    Image(systemName: "xmark")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(batch.isAddingToPhotos)
                .accessibilityLabel("\(L10n.tr("batch.remove")) \(item.source.name)")
            }
        }
        .padding(.vertical, 6)
    }

    private func stateText(_ item: BatchQueue.Item) -> String {
        switch item.state {
        case .waiting: return L10n.tr("batch.waiting")
        case .working: return L10n.tr("batch.working")
        case .failed: return item.error ?? ""
        case .done: return L10n.tr(item.finished?.wallpaperReady == true ? "batch.done" : "studio.result.notReady")
        }
    }

    private func stateColor(_ item: BatchQueue.Item) -> Color {
        switch item.state {
        case .failed: return .red
        case .done where item.finished?.wallpaperReady != true: return .orange
        default: return .secondary
        }
    }

    private func dotColor(_ item: BatchQueue.Item) -> Color {
        switch item.state {
        case .waiting: return .secondary.opacity(0.5)
        case .working: return .accentColor
        case .failed: return .red
        case .done: return item.finished?.wallpaperReady == true ? .green : .orange
        }
    }

    // MARK: - Main button

    /// One blue button: what comes next.
    private var bottomBar: some View {
        let finished = batch.count(.done) + batch.count(.failed)
        return VStack(spacing: 8) {
            if batch.isRunning || finished > 0 {
                ProgressView(value: Double(finished), total: Double(max(1, batch.items.count)))
                    .tint(.accentColor)
            }
            if let error = batch.photosError {
                Text(error).font(.caption).foregroundStyle(.red)
            } else if batch.addedCount > 0, !batch.isAddingToPhotos {
                Text(batch.addedCount == 1 ? L10n.tr("batch.addedOne") : L10n.tr("batch.addedToPhotos", batch.addedCount))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            let waiting = batch.count(.waiting)
            if batch.isRunning {
                wideButton(L10n.tr(batch.isStopping ? "batch.stopping" : "batch.stop")) { batch.stop() }
                    .buttonStyle(.bordered)
                    .disabled(batch.isStopping)
            } else if waiting > 0 {
                wideButton(waiting == 1 ? L10n.tr("batch.convertOne") : L10n.tr("batch.convertAll", waiting)) {
                    Task { await batch.run(recentStore: recentStore) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(batch.isBusy)
            }
            if !batch.isRunning, batch.unsavedCount > 0 {
                let button = wideButton(L10n.tr("batch.addToPhotos")) { Task { await batch.addAllToPhotos() } }
                    .disabled(batch.isBusy)
                if waiting > 0 { button.buttonStyle(.bordered) } else { button.buttonStyle(.borderedProminent) }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(maxWidth: 680)
        .frame(maxWidth: .infinity)
        .background(.bar)
    }

    private func wideButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(.headline).frame(maxWidth: .infinity, minHeight: 36)
        }
    }
}
