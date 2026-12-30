package com.livephotostudio.bridge.ui.studio

import android.graphics.Bitmap
import android.graphics.Matrix
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipTrim
import com.livephotostudio.bridge.domain.StudioTool
import com.livephotostudio.bridge.domain.StudioTrimDefaults
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.Turn
import com.livephotostudio.bridge.domain.turned
import com.livephotostudio.bridge.domain.lockScreenFix
import com.livephotostudio.core.CheckStatus
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.batch.BatchPage
import com.livephotostudio.bridge.ui.batch.batchSummary
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.AppSlider
import com.livephotostudio.bridge.ui.components.FoldOut
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.components.PageHeader
import com.livephotostudio.bridge.ui.components.PillButton
import com.livephotostudio.bridge.ui.components.PillStyle
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import kotlin.math.roundToLong

/** The Create bar and the page's buttons leave less room for the preview. */
private val BAR_HEIGHT = 138.dp

/** Where a video comes from. */
enum class VideoSource { GALLERY, FILES }

/** Native Material 3 bottom sheet for picking Gallery, Files, or Batch videos. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SourceMenu(
    isOpen: Boolean,
    onDismiss: () -> Unit,
    onPick: (VideoSource) -> Unit,
    onPickSeveral: (() -> Unit)? = null,
) {
    if (!isOpen) return
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = App.colors.card,
        contentColor = App.colors.label,
    ) {
        Column(Modifier.padding(bottom = 24.dp)) {
            for ((source, text, icon) in listOf(
                Triple(VideoSource.GALLERY, R.string.menu_photos, Icons.Rounded.PhotoLibrary),
                Triple(VideoSource.FILES, R.string.menu_files, Icons.Rounded.Folder),
            )) {
                ListItem(
                    headlineContent = { Text(stringResource(text), style = Type.body) },
                    leadingContent = { Icon(icon, null, tint = App.colors.accent) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable(role = Role.Button) {
                        onDismiss()
                        onPick(source)
                    },
                )
            }
            if (onPickSeveral != null) {
                ListItem(
                    headlineContent = { Text(stringResource(R.string.batch_choose), style = Type.body) },
                    leadingContent = { Icon(Icons.Rounded.VideoLibrary, null, tint = App.colors.accent) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable(role = Role.Button) {
                        onDismiss()
                        onPickSeveral()
                    },
                )
            }
        }
    }
}

@Composable
internal fun StudioPage(
    state: BridgeUiState,
    isWide: Boolean,
    onPickVideo: (VideoSource) -> Unit,
    onPickVideos: () -> Unit,
    onPickCollageVideo: (VideoSource) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    if (state.isBatchOpen) {
        BackHandler { onEvent(BridgeUiEvent.BatchClosed) }
        BatchPage(state, isWide, onPickVideos, onEvent)
        return
    }
    // A list that was begun is shown again.
    val openBatch = { if (state.batchItems.isEmpty()) onPickVideos() else onEvent(BridgeUiEvent.BatchOpened) }
    val video = state.studioVideo
    val plan = state.studioPlan
    val header = @Composable {
        PageHeader(
            stringResource(R.string.app_name),
            isWide,
            actions = if (video == null) {
                null
            } else {
                {
                    var isChoosing by remember { mutableStateOf(false) }
                    val ink = App.colors.label
                    SymbolButton(
                        Icons.AutoMirrored.Rounded.Undo, stringResource(R.string.edit_undo),
                        { onEvent(BridgeUiEvent.StudioUndo) }, color = ink, enabled = state.canUndo && !state.isCreating,
                    )
                    SymbolButton(
                        Icons.AutoMirrored.Rounded.Redo, stringResource(R.string.edit_redo),
                        { onEvent(BridgeUiEvent.StudioRedo) }, color = ink, enabled = state.canRedo && !state.isCreating,
                    )
                    SymbolButton(
                        Icons.Rounded.Close, stringResource(R.string.studio_close),
                        { onEvent(BridgeUiEvent.StudioClearVideo) }, color = ink, size = 22.dp, enabled = !state.isCreating,
                    )
                    Box {
                        SymbolButton(
                            Icons.Rounded.VideoLibrary, stringResource(R.string.studio_change),
                            { isChoosing = true }, color = ink, size = 22.dp, enabled = !state.isCreating,
                        )
                        SourceMenu(isChoosing, { isChoosing = false }, onPickVideo, openBatch)
                    }
                }
            },
        )
    }
    if (video == null || plan == null) {
        EmptyStudio(state, header, isWide, onPickVideo, openBatch)
    } else {
        // The pictures are read as they are in the file, and turned together with everything that shows them.
        val edit = state.activeEdit
        val shown = state.copy(
            studioVideo = edit.turned(video),
            studioRawCoverPreview = state.studioCoverPreview,
            studioCoverPreview = remember(state.studioCoverPreview, edit.turn) { state.studioCoverPreview?.turned(edit.turn) },
            studioFilmstrip = remember(state.studioFilmstrip, edit.turn) { state.studioFilmstrip.map { it.turned(edit.turn) } },
        )
        Workspace(shown, edit.turned(video), plan, header, onPickCollageVideo, onOpenInGallery, onEvent)
    }
}

private fun Bitmap.turned(turn: Turn): Bitmap = if (turn.isNone) {
    this
} else {
    val matrix = Matrix()
    matrix.postRotate(90f * turn.quarters)
    if (turn.mirrored) matrix.postScale(-1f, 1f)
    Bitmap.createBitmap(this, 0, 0, width, height, matrix, true)
}

// Empty page

@Composable
private fun EmptyStudio(
    state: BridgeUiState,
    header: @Composable () -> Unit,
    isWide: Boolean,
    onPickVideo: (VideoSource) -> Unit,
    onOpenBatch: () -> Unit,
) {
    var isOpen by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        header()
        Column(
            Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = if (isWide) 74.dp else 54.dp, bottom = 40.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(22.dp),
        ) {
            Icon(MovingPhotoIcon, null, tint = App.colors.accent, modifier = Modifier.size(60.dp))
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.empty_title), style = Type.title2, textAlign = TextAlign.Center)
                Text(
                    stringResource(R.string.empty_subtitle),
                    style = Type.subheadline, color = App.colors.secondary, textAlign = TextAlign.Center,
                )
            }
            if (state.isProbing) {
                Column(
                    Modifier.padding(20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    CircularProgressIndicator(Modifier.size(32.dp), color = App.colors.secondary, strokeWidth = 3.dp)
                    Text(stringResource(R.string.empty_reading), style = Type.subheadline, color = App.colors.secondary)
                }
            } else {
                Column(Modifier.widthIn(max = 420.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    PillButton(
                        stringResource(R.string.empty_choose), { onPickVideo(VideoSource.GALLERY) }, Modifier.fillMaxWidth(),
                        style = PillStyle.PRIMARY, icon = Icons.Rounded.VideoLibrary, height = 56.dp, textStyle = Type.headline,
                    )
                    PillButton(
                        stringResource(R.string.menu_files), { onPickVideo(VideoSource.FILES) }, Modifier.fillMaxWidth(),
                        icon = Icons.Rounded.CreateNewFolder, height = 52.dp, textStyle = Type.subheadline.weight(FontWeight.SemiBold),
                    )
                    TextButton(onOpenBatch, Modifier.fillMaxWidth().heightIn(min = 44.dp)) {
                        Text(
                            if (state.batchItems.isEmpty()) stringResource(R.string.batch_choose) else batchSummary(state),
                            style = Type.subheadline, color = App.colors.accent,
                        )
                    }
                }
            }
            state.studioError?.let { ErrorCard(it, Modifier.widthIn(max = 460.dp)) }
            AppCard(Modifier.widthIn(max = 420.dp)) {
                FoldOut(stringResource(R.string.empty_more), isOpen, { isOpen = !isOpen }) {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Feature(Icons.Rounded.AutoAwesome, R.string.feature_quality_title, R.string.feature_quality_detail)
                        Feature(Icons.Rounded.PhotoLibrary, R.string.feature_gallery_title, R.string.feature_gallery_detail)
                        Feature(Icons.Rounded.QrCode, R.string.feature_iphone_title, R.string.feature_iphone_detail)
                    }
                }
            }
        }
    }
}

@Composable
private fun Feature(icon: ImageVector, title: Int, detail: Int) =
    NoticeRow(icon, App.colors.secondary, stringResource(title), stringResource(detail))

@Composable
private fun ErrorCard(message: String, modifier: Modifier = Modifier) =
    AppCard(modifier) { NoticeRow(Icons.Rounded.Warning, App.colors.red, message) }

// Loaded video

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Workspace(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    header: @Composable () -> Unit,
    onPickCollageVideo: (VideoSource) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val moment = rememberPlayedMoment(state, onEvent)
    var isFullscreen by rememberSaveable { mutableStateOf(false) }
    // The page must not scroll away under a finger that is adjusting something.
    var isHeld by remember { mutableStateOf(false) }
    val hold: (Boolean) -> Unit = {
        isHeld = it
        onEvent(BridgeUiEvent.StudioHeld(it))
    }
    val resultPlace = remember { BringIntoViewRequester() }
    LaunchedEffect(state.studioCreatedResult?.historyId) {
        if (state.studioCreatedResult != null) resultPlace.bringIntoView()
    }

    val inspector = @Composable {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            state.studioError?.let { ErrorCard(it) }
            state.studioCreatedResult?.let { result ->
                ResultCard(
                    result,
                    onOpenGallery = { onOpenInGallery(result.contentUri) },
                    onSendToIphone = {
                        onEvent(BridgeUiEvent.ScanSendExistingMotionPhoto(result.localCopyPath, result.contentUri))
                    },
                    modifier = Modifier.bringIntoViewRequester(resultPlace),
                )
            }
            state.studioReadiness?.let { report ->
                ChecksCard(
                    report, video, plan, state.studioMotion,
                    fix = lockScreenFix(video, plan, state.activeEdit, state.studioKeepOriginal),
                    keepsOriginal = state.studioKeepOriginal,
                    enabled = !state.isCreating, onFix = { onEvent(BridgeUiEvent.StudioFixClicked) },
                )
            }
            OutputCard(state, video, onEvent)
        }
    }
    val bar = @Composable { CreateBar(state, { onEvent(BridgeUiEvent.BatchOpened) }) { onEvent(BridgeUiEvent.StudioCreateMotionPhoto) } }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        // The width that is really free decides, not the kind of device.
        val hasTwoColumns = maxWidth >= 760.dp
        val stageHeight = if (hasTwoColumns) {
            ((maxHeight - BAR_HEIGHT) * 0.46f).coerceIn(260.dp, 400.dp)
        } else {
            ((maxHeight - BAR_HEIGHT) * 0.4f).coerceIn(230.dp, 350.dp)
        }
        val main = @Composable {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                StageCard(state, video, plan, moment, stageHeight, { isFullscreen = true }, onEvent, hold)
                ToolsCard(state, video, plan, moment, onPickCollageVideo, onEvent, hold)
            }
        }
        if (hasTwoColumns) {
            val inspectorWidth = (maxWidth * 0.37f).coerceIn(312.dp, 372.dp)
            Column {
                header()
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    Box(
                        Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState(), enabled = !isHeld)
                            .padding(start = 20.dp, top = 16.dp, bottom = 16.dp),
                    ) { main() }
                    Column(Modifier.width(inspectorWidth).fillMaxHeight()) {
                        Box(
                            Modifier.weight(1f).verticalScroll(rememberScrollState(), enabled = !isHeld)
                                .padding(end = 20.dp, top = 16.dp, bottom = 16.dp),
                        ) { inspector() }
                        bar()
                    }
                }
            }
        } else {
            Column {
                Column(
                    Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState(), enabled = !isHeld),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    header()
                    Column(
                        Modifier.widthIn(max = 712.dp).padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        main()
                        inspector()
                    }
                }
                bar()
            }
        }
    }

    if (isFullscreen) FullscreenPreview(state, video, plan, moment, onEvent) { isFullscreen = false }
}

@Composable
private fun ToolsCard(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    onPickCollageVideo: (VideoSource) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
) = AppCard(spacing = 10.dp) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Segmented(
            listOf(
                StudioTool.TIMELINE to stringResource(R.string.tool_timeline),
                StudioTool.FRAMING to stringResource(R.string.tool_framing),
                StudioTool.MOTION to stringResource(R.string.tool_motion),
            ),
            state.studioTool,
            onSelect = { onEvent(BridgeUiEvent.StudioToolSelected(it)) },
            modifier = Modifier.weight(1f),
        )
        HelpTip(
            when (state.studioTool) {
                StudioTool.TIMELINE -> R.string.timeline_help
                StudioTool.FRAMING -> R.string.framing_help
                StudioTool.MOTION -> R.string.motion_help
            },
        )
    }

    if (state.studioTool == StudioTool.TIMELINE) {
        TimelineTools(state, video, plan, onEvent, onHold)
        return@AppCard
    }
    // "Keep original video" copies the video as it is, so nothing here applies to it.
    if (state.studioKeepOriginal) {
        Text(stringResource(R.string.tool_keeps_original), style = Type.caption, color = App.colors.secondary)
    }
    val enabled = !state.studioKeepOriginal && !state.isCreating
    Box(Modifier.alpha(if (state.studioKeepOriginal) 0.45f else 1f)) {
        if (state.studioTool == StudioTool.FRAMING) {
            var isChoosing by remember { mutableStateOf(false) }
            FramingTools(state, video, enabled, { isChoosing = true }, onEvent, onHold)
            Box(Modifier.align(Alignment.TopEnd).padding(top = 60.dp)) {
                SourceMenu(isChoosing, { isChoosing = false }, onPickCollageVideo)
            }
        } else {
            MotionTools(state, plan, moment, enabled, onEvent, onHold)
        }
    }
}

@Composable
private fun TimelineTools(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val total = video.durationMs / 1000.0
    val shortest = minOf(StudioTrimDefaults.MIN_CLIP_MS / 1000.0, total)
    val longest = minOf(state.activeEdit.longestClipMs / 1000.0, total)
    val start = plan.startMs / 1000.0
    val main = plan.keyframeMs / 1000.0
    val hold: (Boolean) -> Unit = {
        onHold(it)
        onEvent(BridgeUiEvent.StudioScrubbing(it))
    }

    ClipTrimmer(
        ClipTrim(total, shortest, longest, video.fps),
        ClipTrim.Span(start, plan.endMs / 1000.0),
        main,
        isIdeal = state.studioReadiness?.checks?.any { it.id == "duration" && it.status == CheckStatus.PASS } == true,
        filmstrip = state.studioFilmstrip,
        waveform = if (state.studioRemoveSound) emptyList() else state.studioWaveform,
        onChange = { span, part -> onEvent(BridgeUiEvent.StudioRangeChanged(span, part)) },
        onHold = hold,
    )

    // A video hardly longer than the clip leaves nothing to choose.
    if (video.durationMs > 3500) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            TextButton(
                { onEvent(BridgeUiEvent.StudioFindBestMoment) },
                Modifier.heightIn(min = 44.dp),
                enabled = !state.isFindingMoment && !state.isCreating && !state.isBatchRunning,
                contentPadding = PaddingValues(horizontal = 4.dp),
                colors = ButtonDefaults.textButtonColors(contentColor = App.colors.accent),
            ) {
                Text(
                    stringResource(if (state.isFindingMoment) R.string.best_moment_searching else R.string.best_moment),
                    style = Type.subheadline.weight(FontWeight.Medium),
                )
            }
            HelpTip(R.string.best_moment_hint)
            Text(
                state.bestMomentNote.orEmpty(), style = Type.caption, color = App.colors.secondary,
                textAlign = TextAlign.End, maxLines = 2, modifier = Modifier.weight(1f),
            )
        }
    }

    Column {
        val label = stringResource(R.string.timeline_main)
        val frameStepMs = (1000.0 / video.fps.coerceAtLeast(1.0)).roundToLong().coerceAtLeast(1L)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(label, style = Type.subheadline.weight(FontWeight.Medium), modifier = Modifier.weight(1f))
            Box(
                Modifier.size(34.dp, 30.dp).clip(RoundedCornerShape(8.dp)).background(App.colors.well)
                    .clickable(role = Role.Button) {
                        val next = (plan.keyframeMs - frameStepMs).coerceIn(plan.startMs, plan.endMs)
                        onEvent(BridgeUiEvent.StudioKeyframeChanged(next))
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Rounded.ChevronLeft, stringResource(R.string.timeline_frame_prev), tint = App.colors.accent, modifier = Modifier.size(18.dp))
            }
            Text(
                "${ClipTrim.timeText(main)} (+${ClipTrim.shortText(plan.keyframeOffsetSec)})",
                style = Type.subheadline.digits().weight(FontWeight.SemiBold),
                color = App.colors.secondary,
            )
            Box(
                Modifier.size(34.dp, 30.dp).clip(RoundedCornerShape(8.dp)).background(App.colors.well)
                    .clickable(role = Role.Button) {
                        val next = (plan.keyframeMs + frameStepMs).coerceIn(plan.startMs, plan.endMs)
                        onEvent(BridgeUiEvent.StudioKeyframeChanged(next))
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Rounded.ChevronRight, stringResource(R.string.timeline_frame_next), tint = App.colors.accent, modifier = Modifier.size(18.dp))
            }
        }
        AppSlider(
            value = if (plan.clipDurationMs > 0) plan.keyframeOffsetMs.toFloat() / plan.clipDurationMs else 0f,
            onChange = {
                onEvent(BridgeUiEvent.StudioKeyframeChanged(plan.startMs + (it.toDouble() * plan.clipDurationMs).roundToLong()))
            },
            label = label,
            valueText = ClipTrim.timeText(main),
            color = App.colors.yellow,
            onHold = hold,
        )
    }

    MotionPad(
        lengthSec = plan.clipDurationMs / 1000.0,
        minSec = shortest,
        maxSec = longest,
        mainSec = plan.keyframeOffsetSec,
        fps = video.fps,
        onChange = { length, mainOffset ->
            onEvent(
                BridgeUiEvent.StudioDurationAndKeyframeChanged(
                    (length * 1000).roundToLong(), plan.startMs + (mainOffset * 1000).roundToLong(),
                ),
            )
        },
        onHold = hold,
    )
}
