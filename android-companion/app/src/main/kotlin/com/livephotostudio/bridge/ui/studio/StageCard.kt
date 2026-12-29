package com.livephotostudio.bridge.ui.studio

import android.text.format.DateFormat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Compare
import androidx.compose.material.icons.rounded.CropFree
import androidx.compose.material.icons.rounded.FlashlightOn
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material.icons.rounded.PhotoCamera
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipTrim
import com.livephotostudio.bridge.domain.StudioCanvas
import com.livephotostudio.bridge.domain.StudioPreviewMode
import com.livephotostudio.bridge.domain.StudioTool
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.components.shrinkToFit
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.LivePhotoBridgeTheme
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import java.text.SimpleDateFormat
import java.util.Date
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/** The preview with its buttons and the facts of the video. */
@Composable
internal fun StageCard(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    maxStageHeight: Dp,
    onFullscreen: () -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val colors = App.colors
    var showSafeArea by rememberSaveable { mutableStateOf(false) }
    var comparingOriginal by remember { mutableStateOf(false) }
    val isVisuallyEdited = !state.studioKeepOriginal && (state.activeEdit.framed || !state.activeEdit.turn.isNone)
    AppCard(spacing = 12.dp) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            PreviewModes(state, onEvent, Modifier.weight(1f))
            if (state.studioPreviewMode == StudioPreviewMode.LOCK_SCREEN) {
                SymbolButton(
                    Icons.Rounded.CropFree,
                    stringResource(R.string.preview_safe_area),
                    onClick = { showSafeArea = !showSafeArea },
                    color = if (showSafeArea) colors.accent else colors.secondary,
                    size = 18.dp,
                )
            }
            SymbolButton(
                Icons.Rounded.OpenInFull, stringResource(R.string.fullscreen_open), onFullscreen,
                Modifier.rotate(90f), size = 18.dp,
            )
        }

        Box(
            Modifier.fillMaxWidth().background(colors.well, RoundedCornerShape(18.dp)).padding(horizontal = 12.dp, vertical = 10.dp),
            contentAlignment = Alignment.Center,
        ) {
            Screen(
                state, video, plan, moment,
                touchable = state.studioTool == StudioTool.FRAMING && !state.studioKeepOriginal && !state.isCreating,
                showSafeArea = showSafeArea,
                showingOriginal = comparingOriginal,
                corners = 30.dp to 14.dp,
                edge = colors.label.copy(alpha = 0.22f),
                onEvent = onEvent,
                onHold = onHold,
                modifier = Modifier.heightIn(max = maxStageHeight),
            )
            if (isVisuallyEdited) {
                Row(
                    Modifier.align(Alignment.BottomStart).clip(CircleShape)
                        .background(if (comparingOriginal) colors.accent else colors.card.copy(alpha = 0.88f))
                        .border(0.5.dp, colors.separator, CircleShape)
                        .pointerInput(Unit) {
                            awaitEachGesture {
                                awaitFirstDown(requireUnconsumed = false)
                                comparingOriginal = true
                                try {
                                    waitForUpOrCancellation()
                                } finally {
                                    comparingOriginal = false
                                }
                            }
                        }
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val ink = if (comparingOriginal) Color.White else colors.label
                    Icon(Icons.Rounded.Compare, null, tint = ink, modifier = Modifier.size(14.dp))
                    Text(
                        stringResource(R.string.preview_compare_original),
                        style = Type.caption.weight(FontWeight.SemiBold),
                        color = ink,
                    )
                }
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            val isPlaying = state.studioPlayback != null || state.isLoadingPlayback
            Row {
                SymbolButton(
                    if (isPlaying) Icons.Rounded.Stop else Icons.Rounded.PlayArrow,
                    stringResource(if (isPlaying) R.string.preview_stop else R.string.preview_play),
                    onClick = { onEvent(BridgeUiEvent.StudioPlayClicked) },
                    size = 26.dp,
                    enabled = !state.isCreating,
                )
                SymbolButton(
                    Icons.Rounded.Repeat,
                    stringResource(R.string.preview_loop),
                    onClick = { onEvent(BridgeUiEvent.StudioLoopClicked) },
                    modifier = Modifier.semantics { selected = state.studioLoop },
                    color = if (state.studioLoop) colors.accent else colors.secondary,
                    enabled = !state.isCreating,
                )
            }
            Text(
                videoFacts(video),
                style = Type.caption.digits(),
                color = colors.secondary,
                textAlign = TextAlign.End,
                modifier = Modifier.weight(1f),
            )
        }
    }
}

@Composable
private fun PreviewModes(state: BridgeUiState, onEvent: (BridgeUiEvent) -> Unit, modifier: Modifier) = Segmented(
    listOf(
        StudioPreviewMode.ORIGINAL to stringResource(R.string.preview_original),
        StudioPreviewMode.LOCK_SCREEN to stringResource(R.string.preview_lock_screen),
    ),
    state.studioPreviewMode,
    onSelect = { onEvent(BridgeUiEvent.StudioPreviewModeSelected(it)) },
    modifier = modifier,
)

/** Only what the file says: an unknown frame rate or codec is left out. */
@Composable
private fun videoFacts(video: StudioVideoInfo): String = listOfNotNull(
    "${video.displayWidth}×${video.displayHeight}",
    if (video.fps > 0) stringResource(R.string.video_fps, video.fps.roundToInt()) else null,
    video.codec.ifEmpty { null },
    ClipTrim.timeText(video.durationMs / 1000.0),
    if (video.isHdr) "HDR" else null,
    if (video.hasAudio) stringResource(R.string.video_sound) else null,
).joinToString(" · ")

/** The phone with its Lock Screen, or the video in its own shape. [corners] are for the phone and for the video. */
@Composable
private fun Screen(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    touchable: Boolean,
    showSafeArea: Boolean = false,
    showingOriginal: Boolean = false,
    corners: Pair<Dp, Dp>,
    edge: Color,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val isPhone = state.studioPreviewMode == StudioPreviewMode.LOCK_SCREEN
    val shape = RoundedCornerShape(if (isPhone) corners.first else corners.second)
    val ratio = if (isPhone) StudioCanvas.WIDTH.toFloat() / StudioCanvas.HEIGHT else video.aspectRatio.coerceIn(0.56f, 1.85f)
    val label = stringResource(R.string.preview_a11y, ClipTrim.timeText(plan.keyframeMs / 1000.0))
    Box(
        modifier.aspectRatio(ratio).clip(shape).background(Color.Black)
            .then(if (isPhone) Modifier.border(1.5.dp, edge, shape) else Modifier)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        if (state.studioCoverPreview != null) {
            StudioPicture(state, video, plan, moment, touchable, showingOriginal, onEvent, onHold, Modifier.fillMaxSize())
        } else {
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                CircularProgressIndicator(Modifier.size(24.dp), color = Color.White, strokeWidth = 2.5.dp)
                Text(stringResource(R.string.preview_loading), style = Type.caption, color = Color.White.copy(alpha = 0.8f))
            }
        }
        if (isPhone) {
            LockScreenOverlay()
            if (showSafeArea) LockScreenSafeAreaOverlay()
        }
        if (state.studioCoverPreview != null && (state.isLoadingPreview || state.isLoadingPlayback)) {
            Box(
                Modifier.align(Alignment.TopEnd).padding(12.dp).background(Color.Black.copy(alpha = 0.45f), CircleShape).padding(8.dp),
            ) {
                CircularProgressIndicator(Modifier.size(18.dp), color = Color.White, strokeWidth = 2.dp)
            }
        }
    }
}

/** What an iPhone shows in front of the wallpaper. Its sizes do not follow the text size of the device. */
@Composable
private fun LockScreenOverlay() {
    val locale = LocalConfiguration.current.locales[0]
    val now by produceState(Date()) {
        while (true) {
            delay(60_000 - System.currentTimeMillis() % 60_000)
            value = Date()
        }
    }
    val density = LocalDensity.current
    fun style(size: Dp, weight: FontWeight, blur: Float) = with(density) {
        TextStyle(
            fontSize = size.toSp(),
            lineHeight = (size * 1.2f).toSp(),
            fontWeight = weight,
            shadow = Shadow(Color.Black.copy(alpha = 0.45f), Offset(0f, 1.dp.toPx()), blur * this.density),
        )
    }
    val date = SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "MMMMdEEEE"), locale).format(now)

    Column(Modifier.fillMaxSize().clearAndSetSemantics {}, horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.padding(top = 10.dp).size(68.dp, 18.dp).background(Color.Black.copy(alpha = 0.82f), CircleShape))
        Text(
            date,
            style = style(13.dp, FontWeight.SemiBold, 3f),
            color = Color.White.copy(alpha = 0.92f),
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.padding(start = 6.dp, end = 6.dp, top = 14.dp).shrinkToFit(),
        )
        Text(
            SimpleDateFormat("HH:mm", locale).format(now),
            style = style(46.dp, FontWeight.Bold, 5f).digits(),
            color = Color.White,
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.padding(horizontal = 12.dp).shrinkToFit(),
        )
        Spacer(Modifier.weight(1f))
        Row(Modifier.fillMaxWidth().padding(horizontal = 26.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            LockScreenButton(Icons.Rounded.FlashlightOn)
            LockScreenButton(Icons.Rounded.PhotoCamera)
        }
        Box(
            Modifier.padding(top = 16.dp, bottom = 8.dp).size(82.dp, 4.dp).background(Color.White.copy(alpha = 0.88f), CircleShape),
        )
    }
}

@Composable
private fun LockScreenButton(icon: ImageVector) = Box(
    Modifier.size(36.dp).background(Color.Black.copy(alpha = 0.4f), CircleShape),
    contentAlignment = Alignment.Center,
) {
    Icon(icon, null, tint = Color.White, modifier = Modifier.size(18.dp))
}

@Composable
private fun LockScreenSafeAreaOverlay() = Canvas(Modifier.fillMaxSize().clearAndSetSemantics {}) {
    val dash = PathEffect.dashPathEffect(floatArrayOf(10f, 8f), 0f)
    val stroke = Stroke(width = 1.5.dp.toPx(), pathEffect = dash)
    val clockW = size.width * 0.78f
    val clockH = size.height * 0.22f
    val clockTop = size.height * 0.09f
    drawRoundRect(
        color = Color(0xFFFFD60A).copy(alpha = 0.08f),
        topLeft = Offset((size.width - clockW) / 2f, clockTop),
        size = Size(clockW, clockH),
        cornerRadius = CornerRadius(12.dp.toPx()),
    )
    drawRoundRect(
        color = Color(0xFFFFD60A).copy(alpha = 0.75f),
        topLeft = Offset((size.width - clockW) / 2f, clockTop),
        size = Size(clockW, clockH),
        cornerRadius = CornerRadius(12.dp.toPx()),
        style = stroke,
    )
    val widgetW = size.width * 0.82f
    val widgetH = size.height * 0.11f
    val widgetTop = clockTop + clockH + 8.dp.toPx()
    drawRoundRect(
        color = Color.White.copy(alpha = 0.06f),
        topLeft = Offset((size.width - widgetW) / 2f, widgetTop),
        size = Size(widgetW, widgetH),
        cornerRadius = CornerRadius(9.dp.toPx()),
    )
    drawRoundRect(
        color = Color.White.copy(alpha = 0.55f),
        topLeft = Offset((size.width - widgetW) / 2f, widgetTop),
        size = Size(widgetW, widgetH),
        cornerRadius = CornerRadius(9.dp.toPx()),
        style = stroke,
    )
    val r = 20.dp.toPx()
    val cy = size.height - 46.dp.toPx()
    val insetX = 44.dp.toPx()
    for (cx in listOf(insetX, size.width - insetX)) {
        drawCircle(color = Color.White.copy(alpha = 0.08f), radius = r, center = Offset(cx, cy))
        drawCircle(color = Color.White.copy(alpha = 0.65f), radius = r, center = Offset(cx, cy), style = stroke)
    }
}

/** The preview alone on a black page. */
@Composable
internal fun FullscreenPreview(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    onEvent: (BridgeUiEvent) -> Unit,
    onClose: () -> Unit,
) = Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
    LivePhotoBridgeTheme(darkTheme = true) { FullscreenContent(state, video, plan, moment, onEvent, onClose) }
}

@Composable
internal fun FullscreenContent(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    onEvent: (BridgeUiEvent) -> Unit,
    onClose: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding().padding(bottom = 14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 18.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            state.studioReadiness?.let { report ->
                Icon(verdictIcon(report.verdict), null, tint = verdictColor(report.verdict), modifier = Modifier.size(20.dp))
                Text(
                    "${stringResource(verdictText(report.verdict))} · ${report.score}",
                    style = Type.subheadline.digits(),
                    color = verdictColor(report.verdict),
                    modifier = Modifier.weight(1f),
                )
            }
            SymbolButton(
                Icons.Rounded.Close, stringResource(R.string.fullscreen_close), onClose,
                color = Color.White.copy(alpha = 0.85f), size = 24.dp,
            )
        }
        PreviewModes(state, onEvent, Modifier.padding(horizontal = 18.dp).widthIn(max = 320.dp))
        Box(Modifier.weight(1f).padding(horizontal = 20.dp), contentAlignment = Alignment.Center) {
            Screen(
                state, video, plan, moment,
                touchable = false, corners = 36.dp to 16.dp, edge = Color.White.copy(alpha = 0.28f),
                onEvent = onEvent, onHold = {},
            )
        }
        Text(
            listOfNotNull(
                "${video.displayWidth}×${video.displayHeight}",
                if (video.fps > 0) stringResource(R.string.video_fps, video.fps.roundToInt()) else null,
                ClipTrim.timeText(plan.clipDurationMs / 1000.0),
                ClipTrim.timeText(plan.keyframeMs / 1000.0),
            ).joinToString(" · "),
            style = Type.caption.digits(),
            color = Color.White.copy(alpha = 0.75f),
        )
    }
}
