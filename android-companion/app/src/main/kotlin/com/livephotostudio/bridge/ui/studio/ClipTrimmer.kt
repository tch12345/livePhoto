package com.livephotostudio.bridge.ui.studio

import android.graphics.Bitmap
import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Photo
import androidx.compose.material.icons.rounded.ZoomIn
import androidx.compose.material.icons.rounded.ZoomOut
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipTrim
import com.livephotostudio.bridge.domain.length
import com.livephotostudio.bridge.domain.timeOf
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import com.livephotostudio.core.TrimClip
import com.livephotostudio.core.TrimFeel
import com.livephotostudio.core.TrimPart
import com.livephotostudio.core.TrimPlaces
import com.livephotostudio.core.TrimRange
import com.livephotostudio.core.TrimView
import com.livephotostudio.core.trimCloseView
import com.livephotostudio.core.trimMoved
import com.livephotostudio.core.trimOpeningView
import com.livephotostudio.core.trimPartAt
import com.livephotostudio.core.trimScrolledView
import com.livephotostudio.core.trimStepped
import com.livephotostudio.core.trimViewShowing
import com.livephotostudio.core.trimViewShowingClip
import com.livephotostudio.core.trimZoomedView
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

private val TRACK = 60.dp
private val GRIP = 26.dp
private val HANDLE = 14.dp

/** Room on both sides keeps a handle's whole touch area on the track, away from the screen edge. */
private val INSET = 22.dp

/**
 * The one track of the timeline: the whole video as pictures and sound, the clip as a frame, the main frame as a yellow
 * line with a grip below the track, and in yellow what the Lock Screen plays. The same as `ClipTrimmer.swift`.
 *
 * The view stays where the user left it. It moves only with a finger, or just far enough to show a clip that something
 * else has moved.
 */
@Composable
internal fun ClipTrimmer(
    range: TrimRange,
    clip: TrimClip,
    /** What the Lock Screen plays before the main frame, in seconds. */
    wakeWindow: Double,
    /** Pictures of the whole video, empty until the first one is read. */
    filmstrip: List<Bitmap>,
    /** Peaks from 0 to 1, empty when silent or muted. */
    waveform: List<Float>,
    enabled: Boolean,
    feel: (TrimClip, TrimPart) -> TrimFeel,
    onChange: (TrimClip, TrimPart) -> Unit,
    /** True while a finger holds the trimmer, so the page can stop scrolling. */
    onHold: (Boolean) -> Unit,
    accessory: @Composable () -> Unit,
) {
    val opening = trimOpeningView(clip, range.total)
    var view by remember { mutableStateOf(opening) }
    var held by remember { mutableStateOf<TrimPart?>(null) }
    var isTouched by remember { mutableStateOf(false) }
    /** The part the frame buttons move. */
    var selected by remember { mutableStateOf(TrimPart.COVER) }
    val phone = LocalView.current
    val taps = remember(phone) { TrimTaps(phone) }
    /** The clip this track asked for last. */
    val asked = remember { arrayOf(clip) }

    val latest by rememberUpdatedState(clip)
    val limits by rememberUpdatedState(range)
    val feelOf by rememberUpdatedState(feel)
    val change by rememberUpdatedState(onChange)
    val hold by rememberUpdatedState(onHold)

    LaunchedEffect(clip) {
        // Undo, "Best Moment" and "Fix" can move the clip out of sight.
        if (!isTouched && !clip.isAbout(asked[0])) view = trimViewShowingClip(view, clip, limits.total)
    }

    fun step(part: TrimPart, frames: Int) {
        if (!enabled) return
        selected = part
        taps.step()
        val next = trimStepped(range, clip, part, frames)
        if (next.isAbout(clip)) return
        asked[0] = next
        view = trimViewShowing(view, next.timeOf(part), range.total)
        onChange(next, part)
    }

    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(Modifier.height(48.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).clearAndSetSemantics {}) {
                Text(
                    "${ClipTrim.shortText(clip.start)} → ${ClipTrim.shortText(clip.end)}",
                    style = MaterialTheme.typography.titleSmall.digits(), maxLines = 1,
                )
                Text(
                    ClipTrim.shortText(clip.length),
                    style = MaterialTheme.typography.bodySmall.digits(), maxLines = 1,
                    color = if (feel(clip, TrimPart.WINDOW).idealLength) App.colors.secondary else App.colors.orange,
                )
            }
            accessory()
            val isClose = view.end - view.start < (opening.end - opening.start) * 0.98
            SymbolButton(
                if (isClose) Icons.Rounded.ZoomOut else Icons.Rounded.ZoomIn, stringResource(R.string.timeline_zoom),
                { view = if (isClose) opening else trimCloseView(clip, range.total) },
            )
        }

        val label = stringResource(R.string.timeline_clip)
        Box(
            Modifier.fillMaxWidth().height(TRACK + GRIP).semantics { contentDescription = label }
                .pointerInput(enabled) {
                    if (!enabled) return@pointerInput
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        down.consume()
                        val from = latest
                        val startView = view
                        val total = limits.total
                        val inset = INSET.toPx()
                        val perPixel = (startView.end - startView.start) / max(1f, size.width - inset * 2)
                        fun place(sec: Double) = ((inset + (sec - startView.start) / perPixel) / density)
                        val part = trimPartAt(
                            TrimPlaces(place(from.start), place(from.end), place(from.cover)),
                            down.position.x.toDouble() / density, onGrip = down.position.y > TRACK.toPx(),
                        )
                        var sent = from
                        var pinched = 0f
                        var middle = 0.0
                        isTouched = true
                        held = part
                        hold(true)
                        if (part != null) {
                            selected = part
                            taps.grab(feelOf(from, part))
                        }
                        try {
                            while (true) {
                                val event = awaitPointerEvent()
                                event.changes.forEach { it.consume() }
                                val fingers = event.changes.filter { it.pressed }
                                if (fingers.isEmpty()) break
                                if (fingers.size > 1) {
                                    val distance = (fingers[0].position - fingers[1].position).getDistance().coerceAtLeast(1f)
                                    if (pinched == 0f) {
                                        pinched = distance
                                        middle = startView.start + ((fingers[0].position.x + fingers[1].position.x) / 2 - inset) * perPixel
                                        held = null
                                        // What the first finger has moved until then goes back.
                                        if (part != null && sent != from) {
                                            asked[0] = from
                                            change(from, part)
                                        }
                                    }
                                    view = trimZoomedView(startView, (distance / pinched).toDouble(), middle, total)
                                    continue
                                }
                                val finger = fingers[0]
                                if (pinched > 0f || finger.id != down.id) continue
                                val seconds = (finger.position.x - down.position.x) * perPixel
                                if (part == null) {
                                    view = trimScrolledView(startView, -seconds, total)
                                    continue
                                }
                                val next = trimMoved(limits, from, part, seconds)
                                view = trimViewShowing(startView, next.timeOf(part), total)
                                if (next == sent) continue
                                sent = next
                                asked[0] = next
                                taps.moved(feelOf(next, part))
                                change(next, part)
                            }
                        } finally {
                            held = null
                            isTouched = false
                            hold(false)
                        }
                    }
                },
        ) {
            Track(clip, view, range.total, wakeWindow, filmstrip, waveform, held)
            for (part in listOf(TrimPart.START, TrimPart.END, TrimPart.COVER)) {
                HandleSpeech(name(part), clip.timeOf(part), view, Modifier) { step(part, it) }
            }
            held?.let { Bubble(it, clip.timeOf(it), view) }
        }

        Row(verticalAlignment = Alignment.CenterVertically) {
            val now = ClipTrim.timeText(clip.timeOf(selected))
            val title = name(selected)
            val back = "$title, ${stringResource(R.string.timeline_frame_prev)}"
            val on = "$title, ${stringResource(R.string.timeline_frame_next)}"
            ActionButton(
                stringResource(R.string.timeline_frame_back), { step(selected, -1) },
                Modifier.semantics { contentDescription = back; stateDescription = now }, enabled = enabled,
            )
            Column(Modifier.weight(1f).clearAndSetSemantics {}, horizontalAlignment = Alignment.CenterHorizontally) {
                Text(title, style = MaterialTheme.typography.labelSmall, color = App.colors.secondary, maxLines = 1)
                Text(ClipTrim.shortText(clip.timeOf(selected)), style = MaterialTheme.typography.titleSmall.digits(), maxLines = 1)
            }
            ActionButton(
                stringResource(R.string.timeline_frame_on), { step(selected, 1) },
                Modifier.semantics { contentDescription = on; stateDescription = now }, enabled = enabled,
            )
        }
    }
}

/** The app keeps whole milliseconds. */
private fun TrimClip.isAbout(other: TrimClip) =
    abs(start - other.start) < 0.002 && abs(end - other.end) < 0.002 && abs(cover - other.cover) < 0.002

@Composable
private fun name(part: TrimPart): String = stringResource(
    when (part) {
        TrimPart.START -> R.string.timeline_start
        TrimPart.END -> R.string.timeline_end
        TrimPart.WINDOW -> R.string.timeline_clip
        TrimPart.COVER -> R.string.timeline_main
    },
)

/** Places a child with its middle at a moment of the video, never outside the track. */
private fun Modifier.atMoment(sec: Double, view: TrimView, top: Dp, isBelow: Boolean) = layout { child, room ->
    val placed = child.measure(room.copy(minWidth = 0, minHeight = 0))
    val inset = INSET.toPx()
    val x = inset + (sec - view.start) / (view.end - view.start) * (room.maxWidth - inset * 2)
    layout(room.maxWidth, room.maxHeight) {
        val left = (x - placed.width / 2.0).roundToInt().coerceIn(0, max(0, room.maxWidth - placed.width))
        placed.place(left, top.roundToPx() - if (isBelow) 0 else placed.height)
    }
}

/** The time above the finger, which hides the track. */
@Composable
private fun Bubble(part: TrimPart, sec: Double, view: TrimView) {
    val isCover = part == TrimPart.COVER
    Text(
        ClipTrim.timeText(sec),
        style = MaterialTheme.typography.titleSmall.digits().weight(FontWeight.SemiBold),
        color = if (isCover) Color.Black else MaterialTheme.colorScheme.onPrimary,
        textAlign = TextAlign.Center,
        modifier = Modifier.clearAndSetSemantics {}.atMoment(sec, view, (-8).dp, isBelow = false)
            .background(if (isCover) COVER_YELLOW else MaterialTheme.colorScheme.primary, MaterialTheme.shapes.extraLarge)
            .padding(horizontal = 12.dp, vertical = 6.dp),
    )
}

/** What TalkBack reads for a handle, and its one-frame steps. */
@Composable
private fun HandleSpeech(title: String, sec: Double, view: TrimView, modifier: Modifier, onStep: (Int) -> Unit) {
    val previous = stringResource(R.string.timeline_frame_prev)
    val next = stringResource(R.string.timeline_frame_next)
    Box(
        modifier.atMoment(sec, view, 0.dp, isBelow = true).width(44.dp).height(TRACK).semantics {
            contentDescription = title
            stateDescription = ClipTrim.timeText(sec)
            customActions = listOf(
                CustomAccessibilityAction(previous) { onStep(-1); true },
                CustomAccessibilityAction(next) { onStep(1); true },
            )
        },
    )
}

/** Bright on pictures in the light and the dark theme. */
private val COVER_YELLOW = Color(0xFFFFD54F)

@Composable
private fun Track(
    clip: TrimClip,
    view: TrimView,
    total: Double,
    wakeWindow: Double,
    filmstrip: List<Bitmap>,
    waveform: List<Float>,
    held: TrimPart?,
) {
    val pictures = remember(filmstrip) { filmstrip.map { it.asImageBitmap() } }
    val frame = MaterialTheme.colorScheme.primary
    val line = MaterialTheme.colorScheme.onPrimary
    val ground = MaterialTheme.colorScheme.surfaceContainerHighest
    val symbol = rememberVectorPainter(Icons.Rounded.Photo)
    Canvas(Modifier.fillMaxSize()) {
        val inset = INSET.toPx()
        val height = TRACK.toPx()
        val perSecond = (size.width - inset * 2) / max(0.001, view.end - view.start).toFloat()
        fun x(sec: Double) = inset + ((sec - view.start) * perSecond).toFloat()
        val (startX, endX, coverX) = Triple(x(clip.start), x(clip.end), x(clip.cover))
        val handle = HANDLE.toPx()

        val edge = Path().apply { addRoundRect(RoundRect(Rect(0f, 0f, size.width, height), CornerRadius(10.dp.toPx()))) }
        clipPath(edge) {
            drawRect(ground, Offset(x(0.0), 0f), Size((total * perSecond).toFloat(), height))
            if (pictures.isNotEmpty()) drawPictures(pictures, total, height, perSecond, ::x)
            if (waveform.isNotEmpty()) drawSound(waveform, total, height, perSecond, ::x)
            val shade = Color.Black.copy(alpha = 0.55f)
            drawRect(shade, Offset(x(0.0), 0f), Size(max(0f, startX - x(0.0)), height))
            drawRect(shade, Offset(endX, 0f), Size(max(0f, x(total) - endX), height))

            val windowX = x(clip.cover - wakeWindow)
            val window = max(0f, coverX - windowX)
            drawRect(COVER_YELLOW.copy(alpha = 0.3f), Offset(windowX, 0f), Size(window, height))
            drawRect(COVER_YELLOW, Offset(windowX, height - 5.dp.toPx()), Size(window, 5.dp.toPx()))

            val bar = 3.dp.toPx()
            drawRect(frame, Offset(startX, 0f), Size(max(1f, endX - startX), bar))
            drawRect(frame, Offset(startX, height - bar), Size(max(1f, endX - startX), bar))
            for ((left, part) in listOf(startX - handle to TrimPart.START, endX to TrimPart.END)) {
                // Rounded on the outer side only, so handles and bar read as one frame.
                val round = CornerRadius(8.dp.toPx())
                val none = CornerRadius.Zero
                val isStart = part == TrimPart.START
                val shape = RoundRect(
                    Rect(left, 0f, left + handle, height),
                    topLeft = if (isStart) round else none, bottomLeft = if (isStart) round else none,
                    topRight = if (isStart) none else round, bottomRight = if (isStart) none else round,
                )
                drawPath(Path().apply { addRoundRect(shape) }, frame)
                val grip = (if (held == part) 34.dp else 22.dp).toPx()
                drawRoundRect(
                    line, Offset(left + handle / 2 - bar / 2, (height - grip) / 2), Size(bar, grip), CornerRadius(bar / 2),
                )
            }
        }

        val grow = if (held == TrimPart.COVER) 1.15f else 1f
        val grip = Size(30.dp.toPx() * grow, 18.dp.toPx() * grow)
        val rim = 1.dp.toPx()
        val rimColor = Color.Black.copy(alpha = 0.35f)
        drawRect(rimColor, Offset(coverX - 1.5f * rim - rim / 2, 0f), Size(4 * rim, height))
        drawRoundRect(
            rimColor, Offset(coverX - grip.width / 2 - rim / 2, height - rim / 2), Size(grip.width + rim, grip.height + rim),
            CornerRadius(grip.height / 2),
        )
        drawRect(COVER_YELLOW, Offset(coverX - 1.5f * rim, 0f), Size(3 * rim, height))
        drawRoundRect(COVER_YELLOW, Offset(coverX - grip.width / 2, height), grip, CornerRadius(grip.height / 2))
        val side = 13.dp.toPx()
        translate(coverX - side / 2, height + (grip.height - side) / 2) {
            with(symbol) { draw(Size(side, side), colorFilter = ColorFilter.tint(Color.Black.copy(alpha = 0.75f))) }
        }
    }
}

/** A picture keeps its place in the video, so the track scrolls and zooms like one long strip. */
private fun DrawScope.drawPictures(pictures: List<ImageBitmap>, total: Double, height: Float, perSecond: Float, x: (Double) -> Float) {
    // Halved or doubled only, so pictures do not slide past each other while two fingers zoom.
    var slot = total / pictures.size
    while (slot * perSecond > 72.dp.toPx()) slot /= 2
    while (slot * perSecond < 34.dp.toPx() && slot < total) slot *= 2
    for (index in 0 until ceil(total / slot).toInt()) {
        val start = index * slot
        val left = x(start)
        val width = (min(slot, total - start) * perSecond).toFloat()
        if (left + width <= 0 || left >= size.width) continue
        val picture = pictures[min(pictures.size - 1, ((start + slot / 2) / total * pictures.size).toInt())]
        val scale = max(width / picture.width, height / picture.height)
        val drawn = IntSize((picture.width * scale).roundToInt(), (picture.height * scale).roundToInt())
        clipRect(left, 0f, left + width, height) {
            drawImage(
                picture,
                dstOffset = IntOffset((left + (width - drawn.width) / 2).roundToInt(), ((height - drawn.height) / 2).roundToInt()),
                dstSize = drawn,
            )
        }
    }
}

private fun DrawScope.drawSound(waveform: List<Float>, total: Double, height: Float, perSecond: Float, x: (Double) -> Float) {
    val step = total / waveform.size
    val width = max(1.5.dp.toPx(), (step * perSecond * 0.6).toFloat())
    waveform.forEachIndexed { index, peak ->
        val middle = x((index + 0.5) * step)
        if (middle <= 0 || middle >= size.width) return@forEachIndexed
        val tall = max(1.5.dp.toPx(), peak * 16.dp.toPx())
        drawRect(Color.White.copy(alpha = 0.65f), Offset(middle - width / 2, height - 6.dp.toPx() - tall), Size(width, tall))
    }
}

/** One tap for a grab, a wall or a line that was crossed. Nothing in between: a tap for every frame was a constant buzz. */
private class TrimTaps(private val phone: View) {
    private var last: TrimFeel? = null

    fun grab(feel: TrimFeel) {
        tap(if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.GESTURE_START else HapticFeedbackConstants.VIRTUAL_KEY)
        last = feel
    }

    fun moved(feel: TrimFeel) {
        val before = last ?: return
        last = feel
        if (feel.atLimit && !before.atLimit) {
            tap(HapticFeedbackConstants.CONTEXT_CLICK)
        } else if (feel.idealLength != before.idealLength || feel.enoughLeadIn != before.enoughLeadIn) {
            tap(HapticFeedbackConstants.CLOCK_TICK)
        }
    }

    fun step() = tap(HapticFeedbackConstants.CLOCK_TICK)

    private fun tap(kind: Int) {
        phone.performHapticFeedback(kind)
    }
}
