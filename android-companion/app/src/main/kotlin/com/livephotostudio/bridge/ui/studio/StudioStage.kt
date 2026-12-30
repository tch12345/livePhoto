package com.livephotostudio.bridge.ui.studio

import android.graphics.Bitmap
import android.graphics.Canvas as NativeCanvas
import android.graphics.Paint
import android.graphics.RectF
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.PixelRect
import com.livephotostudio.bridge.domain.StudioCanvas
import com.livephotostudio.bridge.domain.StudioPreviewMode
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.LockScreen
import com.livephotostudio.bridge.domain.sourceMoment
import com.livephotostudio.core.placePicture
import com.livephotostudio.core.WakeFit
import com.livephotostudio.core.timedClip
import com.livephotostudio.bridge.media.blurredBackdrop
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.StudioPlayback
import com.livephotostudio.bridge.ui.theme.App
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** One moment of the preview: a black screen wakes up, plays up to the main frame and stays on it. */
internal data class PlayedMoment(val time: Double, val black: Float, val still: Float)

private const val WAKE_SEC = 0.16
private const val SETTLE_SEC = 0.22
private const val LOOP_PAUSE_MS = 900L

/** Runs the playback in the state and returns the moment on screen, or null while the main frame stands still. */
@Composable
internal fun rememberPlayedMoment(state: BridgeUiState, onEvent: (BridgeUiEvent) -> Unit): PlayedMoment? {
    var moment by remember { mutableStateOf<PlayedMoment?>(null) }
    val latest by rememberUpdatedState(state)
    val send by rememberUpdatedState(onEvent)
    val playback = state.studioPlayback
    LaunchedEffect(playback?.id) {
        moment = null
        if (playback == null) return@LaunchedEffect
        // Only the Lock Screen wakes up; the original just plays.
        val wakes = latest.studioPreviewMode == StudioPreviewMode.LOCK_SCREEN
        val wake = if (wakes) WAKE_SEC else 0.0
        val settle = if (wakes) SETTLE_SEC else 0.0
        val cover = playback.clips.first().times.last()
        val sourceDurSec = (latest.studioPlan?.clipDurationMs ?: 1500L) / 1000.0
        val clip = timedClip(latest.activeEdit.timing(sourceDurSec, cover))
        val isWakePack = latest.activeEdit.wakeFit == WakeFit.WAKE
        val writtenFps = when {
            clip.condenses -> ClipEdit.LIMITS.wakeFps
            latest.activeEdit.changesSpeed -> LockScreen.LIMITS.maxFps
            else -> latest.studioVideo?.fps?.takeIf { it > 0 } ?: 30.0
        }
        val lockWindow = if (isWakePack) max(0.05, cover) else min((14.0 / writtenFps) * clip.timeScale, max(0.05, cover))
        val wakeStart = (cover - lockWindow).coerceAtLeast(0.0)
        val playDur = if (wakes) 1.15 else cover / clip.timeScale
        do {
            val begin = withFrameNanos { it }
            var at = 0.0
            while (at < wake + playDur + settle) {
                val u = ((at - wake) / playDur.coerceAtLeast(0.05)).coerceIn(0.0, 1.0)
                val shownTime = if (wakes) {
                    val eased = 1.0 - (1.0 - u) * (1.0 - u)
                    wakeStart + lockWindow * eased
                } else {
                    (u * cover).coerceIn(0.0, cover)
                }
                moment = PlayedMoment(
                    time = shownTime.coerceIn(0.0, cover),
                    black = if (wakes) (1 - at / wake).coerceIn(0.0, 1.0).toFloat() else 0f,
                    still = if (wakes) ((at - wake - playDur) / settle).coerceIn(0.0, 1.0).toFloat() else 0f,
                )
                at = (withFrameNanos { it } - begin) / 1e9
            }
            moment = PlayedMoment(cover, 0f, 1f)
            if (latest.studioLoop) delay(LOOP_PAUSE_MS)
        } while (latest.studioLoop)
        moment = null
        send(BridgeUiEvent.StudioPlaybackEnded(playback.id))
    }
    return moment.takeIf { playback != null }
}

/** Fills its place with the phone screen and every change, or with the unchanged video. */
@Composable
internal fun StudioPicture(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    touchable: Boolean,
    showingOriginal: Boolean = false,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val edit = state.activeEdit
    val isPhone = state.studioPreviewMode == StudioPreviewMode.LOCK_SCREEN && !showingOriginal
    val still = if (showingOriginal) (state.studioRawCoverPreview ?: state.studioCoverPreview) else state.studioCoverPreview
    val needsBackdrop = isPhone && edit.framed && !edit.isCollage && edit.blurredBackground
    val backdrop by produceState<Bitmap?>(null, still, needsBackdrop) {
        value = if (still != null && needsBackdrop) withContext(Dispatchers.Default) { blurredBackdrop(still) } else null
    }
    val accent = App.colors.accent
    val paint = remember { Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG) }
    val touch = if (touchable && isPhone) Modifier.pictureTouch(state, onEvent, onHold) else Modifier

    Box(modifier.then(touch)) {
        Canvas(Modifier.fillMaxSize()) {
            val videos = listOf(video) + edit.collageVideos
            val scale = size.width / StudioCanvas.WIDTH
            drawIntoCanvas { target ->
                val canvas = target.nativeCanvas
                if (showingOriginal) {
                    val raw = still ?: return@drawIntoCanvas
                    val rawRatio = raw.width.toFloat() / raw.height.coerceAtLeast(1)
                    val fit = min(size.width / rawRatio, size.height)
                    val left = (size.width - fit * rawRatio) / 2
                    val top = (size.height - fit) / 2
                    canvas.draw(raw, RectF(left, top, size.width - left, size.height - top), paint, 1f)
                    return@drawIntoCanvas
                }
                val stills = videos.mapIndexed { index, one ->
                    val picture = if (index == 0) still else state.studioCollageStills[one.uriString]
                    picture?.let { Layer(it, if (index == 0) backdrop else null) }
                }
                val playback = state.studioPlayback
                val cover = playback?.clips?.first()?.times?.last() ?: 0.0
                val time = moment?.let { edit.curveTiming(plan.clipDurationMs / 1000.0, cover).sourceMoment(it.time) }
                if (!isPhone) {
                    val fit = min(size.width / video.aspectRatio, size.height)
                    val left = (size.width - fit * video.aspectRatio) / 2
                    val top = (size.height - fit) / 2
                    val whole = RectF(left, top, size.width - left, size.height - top)
                    val playing = time?.let { playback?.layers(0, it) }
                    (playing ?: listOfNotNull(stills[0]?.to(1f))).forEach { (layer, alpha) ->
                        canvas.draw(layer.picture, whole, paint, alpha)
                    }
                    return@drawIntoCanvas
                }
                canvas.drawColor(android.graphics.Color.BLACK)
                canvas.save()
                canvas.scale(scale, scale)
                if (time != null && playback != null) {
                    canvas.drawStage(edit, videos, paint) { index ->
                        val length = videos[index].durationMs / 1000.0
                        playback.layers(index, if (index == 0) time else time % length)
                    }
                }
                val stillAlpha = moment?.still ?: 1f
                if (stillAlpha > 0f) {
                    canvas.saveLayerAlpha(
                        0f, 0f, StudioCanvas.WIDTH.toFloat(), StudioCanvas.HEIGHT.toFloat(), (stillAlpha * 255).toInt(),
                    )
                    canvas.drawStage(edit, videos, paint) { index -> listOfNotNull(stills[index]?.to(1f)) }
                    canvas.restore()
                }
                canvas.restore()
            }
            if (isPhone && edit.isCollage && moment == null && touchable) {
                val panel = edit.panelRects()[state.studioPanel]
                val line = 2.dp.toPx()
                drawRect(
                    accent,
                    topLeft = Offset(panel.x.toFloat() * scale + line / 2, panel.y.toFloat() * scale + line / 2),
                    size = Size(panel.width.toFloat() * scale - line, panel.height.toFloat() * scale - line),
                    style = Stroke(line),
                )
            }
        }
        if (moment != null && moment.black > 0f) {
            Canvas(Modifier.fillMaxSize()) { drawRect(Color.Black.copy(alpha = moment.black)) }
        }
    }
}

private class Layer(val picture: Bitmap, val backdrop: Bitmap?)

/** The frame of one video at a moment, with the next one mixed in. */
private fun StudioPlayback.layers(index: Int, time: Double): List<Pair<Layer, Float>> {
    val clip = clips.getOrNull(index) ?: return emptyList()
    val (frame, share) = clip.at(time)
    fun layer(at: Int) = Layer(clip.frames[at], clip.backdrops.getOrNull(at))
    return listOfNotNull(layer(frame) to 1f, if (share > 0.02f) layer(frame + 1) to share else null)
}

private fun NativeCanvas.draw(picture: Bitmap, rect: RectF, paint: Paint, alpha: Float) {
    paint.alpha = (alpha * 255).toInt()
    drawBitmap(picture, null, rect, paint)
}

/** Draws every panel in canvas pixels, in the same places as `FrameComposer` in the renderer. */
private fun NativeCanvas.drawStage(
    edit: ClipEdit,
    videos: List<StudioVideoInfo>,
    paint: Paint,
    layersOf: (Int) -> List<Pair<Layer, Float>>,
) {
    edit.panelRects().forEachIndexed { index, panel ->
        save()
        clipRect(panel.toRectF())
        for ((layer, alpha) in layersOf(index)) {
            layer.backdrop?.takeIf { !edit.isCollage && edit.blurredBackground }?.let {
                val behind = placePicture(
                    videos[0].displayWidth.toDouble(), videos[0].displayHeight.toDouble(),
                    panel.width, panel.height, PanelFraming(), staysInside = false,
                )
                draw(it, behind.toRectF(), paint, alpha)
                // The same loss of light as BACKDROP_LIGHT in the renderer.
                drawColor(android.graphics.Color.argb((alpha * 0.172f * 255).toInt(), 0, 0, 0))
            }
            val drawn = edit.drawn(index, videos[index])
            draw(layer.picture, drawn.copy(x = panel.x + drawn.x, y = panel.y + drawn.y).toRectF(), paint, alpha)
        }
        restore()
    }
}

private fun PixelRect.toRectF() =
    RectF(x.toFloat(), y.toFloat(), (x + width).toFloat(), (y + height).toFloat())

/**
 * One finger moves the picture, two change its size, a tap chooses a collage video. The page scrolls only when the
 * finger starts outside the picture.
 */
@Composable
private fun Modifier.pictureTouch(
    state: BridgeUiState,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
): Modifier {
    val latest by rememberUpdatedState(state)
    val send by rememberUpdatedState(onEvent)
    val hold by rememberUpdatedState(onHold)
    return pointerInput(Unit) {
        awaitEachGesture {
            val start = awaitFirstDown(requireUnconsumed = false).position
            val panels = latest.studioEdit.panelRects()
            val scale = size.width.toFloat() / StudioCanvas.WIDTH
            val panel = panels.indexOfLast { start.x >= it.x * scale && start.y >= it.y * scale }.coerceAtLeast(0)
            var moving = false
            var cancelled = false
            var moved = Offset.Zero
            var grown = 1f
            hold(true)
            try {
                do {
                    val event = awaitPointerEvent()
                    cancelled = event.changes.any { it.isConsumed }
                    if (cancelled) break
                    val zoom = event.calculateZoom()
                    val pan = event.calculatePan()
                    if (!moving) {
                        grown *= zoom
                        moved += pan
                        val spread = abs(1 - grown) * event.calculateCentroidSize(useCurrent = false)
                        if (moved.getDistance() > viewConfiguration.touchSlop || spread > viewConfiguration.touchSlop) {
                            moving = true
                            if (latest.studioEdit.isCollage) send(BridgeUiEvent.StudioPanelSelected(panel))
                        }
                    }
                    if (moving) {
                        if (zoom != 1f || pan != Offset.Zero) {
                            val rect = panels[panel]
                            send(
                                BridgeUiEvent.StudioPictureMoved(
                                    pan.x / (rect.width * scale), pan.y / (rect.height * scale), zoom.toDouble(),
                                ),
                            )
                        }
                        event.changes.forEach { if (it.positionChanged()) it.consume() }
                    }
                } while (event.changes.any { it.pressed })
            } finally {
                hold(false)
            }
            if (!moving && !cancelled && latest.studioEdit.isCollage) send(BridgeUiEvent.StudioPanelSelected(panel))
        }
    }
}
