import AVFoundation
import SwiftUI

/// The picture on the stage, placed exactly as it will be exported. Framing and collage are drawn from the same
/// numbers as the finished movie (`ClipEdit`).
struct StudioStage: View {
    @ObservedObject var viewModel: StudioViewModel
    @ObservedObject var player: StudioPlayer
    /// Lets a finger move and resize the picture.
    var isAdjustable = false
    /// When held, instantaneously shows the unedited raw frame without framing, rotation or collage.
    var showingOriginal = false
    var onHold: (Bool) -> Void = { _ in }

    @GestureState private var isDragging = false
    @GestureState private var isPinching = false
    @State private var dragStart: Framing?
    @State private var pinchStart: Framing?

    var body: some View {
        if showingOriginal {
            originalRaw
        } else if viewModel.previewMode == .original {
            original
        } else {
            GeometryReader { geo in
                let scale = geo.size.width / ClipEdit.canvas.width
                ZStack(alignment: .topLeading) {
                    Color.black
                    let edit = viewModel.activeEdit
                    if edit.isCollage || edit.isFramed {
                        ForEach(Array(edit.panelRects.enumerated()), id: \.offset) { index, rect in
                            panel(index, edit: edit, size: CGSize(width: rect.width * scale, height: rect.height * scale))
                                .offset(x: rect.minX * scale, y: rect.minY * scale)
                        }
                    } else {
                        panel(0, edit: edit, size: geo.size)
                    }
                    if edit.isCollage {
                        // One movie of all videos, so they cannot drift apart.
                        PlayerLayerView(player: player.player, gravity: .resize)
                            .opacity(player.showsVideo && player.isWholeScreen ? 1 : 0)
                            .allowsHitTesting(false)
                    }
                    Color.black.opacity(player.shade).allowsHitTesting(false)
                }
                .contentShape(Rectangle())
                .highPriorityGesture(drag(scale), including: isAdjustable ? .all : .subviews)
                .simultaneousGesture(pinch, including: isAdjustable ? .all : .subviews)
                .simultaneousGesture(select(scale), including: isAdjustable && viewModel.activeEdit.isCollage ? .all : .subviews)
            }
            .onChange(of: isDragging || isPinching) { held in
                onHold(held)
                if !held { (dragStart, pinchStart) = (nil, nil) }
            }
            .onDisappear { onHold(false) }
        }
    }

    private var originalRaw: some View {
        Color.clear.overlay {
            if let image = viewModel.rawPreviewImage {
                Image(uiImage: image).resizable().aspectRatio(contentMode: .fit)
            }
        }
        .clipped()
    }

    private var original: some View {
        let active = viewModel.activeEdit.isCollage ? viewModel.safePanelIndex : 0
        return ZStack {
            Color.clear.overlay {
                if let image = viewModel.stillImage(active) {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: .fit)
                }
            }
            PlayerLayerView(player: player.player, gravity: .resizeAspect)
                .opacity(player.showsVideo ? 1 : 0)
        }
        .clipped()
    }

    // MARK: - Panels

    /// Drawn as overlays: a picture larger than its frame would otherwise widen the whole page.
    private func panel(_ index: Int, edit: ClipEdit, size: CGSize) -> some View {
        let source = viewModel.pictureSize(index)
        let framing = edit.panels.indices.contains(index) ? edit.panels[index] : Framing()
        let spot = framing.drawnRect(source: source, panel: size, staysInside: edit.isCollage)
        let image = viewModel.stillImage(index)
        return Color.black
            .frame(width: size.width, height: size.height)
            .overlay {
                if !edit.isCollage, edit.blurredBackground, let image, !spot.insetBy(dx: -0.5, dy: -0.5).contains(CGRect(origin: .zero, size: size)) {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                        .frame(width: size.width, height: size.height)
                        .blur(radius: size.width * 0.05, opaque: true)
                        .colorMultiply(Color(white: 0.83))
                        .clipped()
                }
            }
            .overlay {
                ZStack {
                    if let image { Image(uiImage: image).resizable() }
                    if !edit.isCollage {
                        PlayerLayerView(player: player.player, gravity: .resize)
                            .opacity(player.showsVideo ? 1 : 0)
                    }
                }
                .frame(width: spot.width, height: spot.height)
                .position(x: spot.midX, y: spot.midY)
            }
            .overlay {
                if isAdjustable, edit.isCollage, index == viewModel.activePanel, !player.showsVideo {
                    Rectangle().strokeBorder(Color.accentColor, lineWidth: 2)
                }
            }
            .clipped()
    }

    // MARK: - Gestures

    private func panelIndex(at point: CGPoint, scale: CGFloat) -> Int {
        guard scale > 0.001 else { return viewModel.safePanelIndex }
        let spot = CGPoint(x: point.x / scale, y: point.y / scale)
        return viewModel.edit.panelRects.firstIndex { $0.insetBy(dx: -6, dy: -6).contains(spot) } ?? viewModel.safePanelIndex
    }

    private func drag(_ scale: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 3)
            .updating($isDragging) { _, held, _ in held = true }
            .onChanged { value in
                guard scale > 0.001 else { return }
                if dragStart == nil {
                    viewModel.selectPanel(panelIndex(at: value.startLocation, scale: scale))
                    dragStart = viewModel.framing
                }
                guard let dragStart else { return }
                let idx = viewModel.safePanelIndex
                let rects = viewModel.edit.panelRects
                guard rects.indices.contains(idx), viewModel.edit.panels.indices.contains(idx) else { return }
                let panel = rects[idx].size
                let denomW = max(1, panel.width * scale)
                let denomH = max(1, panel.height * scale)
                var next = viewModel.edit.panels[idx]
                next.offsetX = dragStart.offsetX + value.translation.width / denomW
                next.offsetY = dragStart.offsetY + value.translation.height / denomH
                viewModel.setFraming(next)
            }
    }

    private var pinch: some Gesture {
        MagnificationGesture()
            .updating($isPinching) { _, held, _ in held = true }
            .onChanged { value in
                if pinchStart == nil { pinchStart = viewModel.framing }
                guard let pinchStart else { return }
                let idx = viewModel.safePanelIndex
                guard viewModel.edit.panels.indices.contains(idx) else { return }
                var next = viewModel.edit.panels[idx]
                next.zoom = pinchStart.zoom * value
                viewModel.setFraming(next)
            }
    }

    private func select(_ scale: CGFloat) -> some Gesture {
        SpatialTapGesture().onEnded { viewModel.selectPanel(panelIndex(at: $0.location, scale: scale)) }
    }
}

private struct PlayerLayerView: UIViewRepresentable {
    let player: AVPlayer
    let gravity: AVLayerVideoGravity

    final class LayerView: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
    }

    func makeUIView(context: Context) -> LayerView {
        let view = LayerView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: LayerView, context: Context) {
        view.playerLayer.videoGravity = gravity
        if view.playerLayer.player !== player { view.playerLayer.player = player }
    }
}
