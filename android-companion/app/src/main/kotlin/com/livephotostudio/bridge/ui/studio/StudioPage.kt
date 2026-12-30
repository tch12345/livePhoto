package com.livephotostudio.bridge.ui.studio

import android.graphics.Bitmap
import android.graphics.Matrix
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.StudioTool
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.Turn
import com.livephotostudio.bridge.domain.lockScreenFix
import com.livephotostudio.bridge.domain.trimClip
import com.livephotostudio.bridge.domain.turnOf
import com.livephotostudio.bridge.domain.turned
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.batch.BatchPage
import com.livephotostudio.bridge.ui.batch.batchSummary
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.FoldOut
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.components.PageScaffold
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.weight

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
    ) {
        Column(Modifier.padding(bottom = 24.dp)) {
            for ((source, text, icon) in listOf(
                Triple(VideoSource.GALLERY, R.string.menu_photos, Icons.Rounded.PhotoLibrary),
                Triple(VideoSource.FILES, R.string.menu_files, Icons.Rounded.Folder),
            )) {
                ListItem(
                    headlineContent = { Text(stringResource(text), style = MaterialTheme.typography.bodyLarge) },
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
                    headlineContent = { Text(stringResource(R.string.batch_choose), style = MaterialTheme.typography.bodyLarge) },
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
    onPickVideo: (VideoSource) -> Unit,
    onPickVideos: () -> Unit,
    onPickCollageVideo: (VideoSource) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    if (state.isBatchOpen) {
        BackHandler { onEvent(BridgeUiEvent.BatchClosed) }
        BatchPage(state, onPickVideos, onEvent)
        return
    }
    // A list that was begun is shown again.
    val openBatch = { if (state.batchItems.isEmpty()) onPickVideos() else onEvent(BridgeUiEvent.BatchOpened) }
    val video = state.studioVideo
    val plan = state.studioPlan
    val bar = @Composable { onDetails: (() -> Unit)? ->
        CreateBar(state, { onEvent(BridgeUiEvent.BatchOpened) }, onDetails, { onEvent(BridgeUiEvent.StudioFixClicked) }) {
            onEvent(BridgeUiEvent.StudioCreateMotionPhoto)
        }
    }
    PageScaffold(
        stringResource(R.string.app_name),
        actions = { if (video != null) StudioActions(state, onPickVideo, openBatch, onEvent) },
    ) {
        if (video == null || plan == null) {
            EmptyStudio(state, onPickVideo, openBatch)
        } else {
            // The pictures are read as they are in the file, and turned together with everything that shows them.
            val edit = state.activeEdit
            val shown = state.copy(
                studioVideo = edit.turned(video),
                studioRawCoverPreview = state.studioCoverPreview,
                studioCoverPreview = remember(state.studioCoverPreview, edit.turn) { state.studioCoverPreview?.turned(edit.turn) },
                studioPanelStills = remember(state.studioCollageStills, edit.collageVideos, edit.panels.map { it.quarterTurns to it.mirrored }) {
                    edit.collageVideos.mapIndexed { index, one -> state.studioCollageStills[one.uriString]?.turned(edit.turnOf(index + 1)) }
                },
                studioFilmstrip = remember(state.studioFilmstrip, edit.turn) { state.studioFilmstrip.map { it.turned(edit.turn) } },
            )
            Workspace(shown, edit.turned(video), plan, bar, onPickCollageVideo, onOpenInGallery, onEvent)
        }
    }
}

@Composable
private fun StudioActions(
    state: BridgeUiState,
    onPickVideo: (VideoSource) -> Unit,
    onOpenBatch: () -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    var isChoosing by remember { mutableStateOf(false) }
    val isFree = !state.isCreating
    SymbolButton(
        Icons.AutoMirrored.Rounded.Undo, stringResource(R.string.edit_undo),
        { onEvent(BridgeUiEvent.StudioUndo) }, enabled = state.canUndo && isFree,
    )
    SymbolButton(
        Icons.AutoMirrored.Rounded.Redo, stringResource(R.string.edit_redo),
        { onEvent(BridgeUiEvent.StudioRedo) }, enabled = state.canRedo && isFree,
    )
    SymbolButton(
        Icons.Rounded.VideoLibrary, stringResource(R.string.studio_change), { isChoosing = true }, enabled = isFree,
    )
    SymbolButton(
        Icons.Rounded.Close, stringResource(R.string.studio_close), { onEvent(BridgeUiEvent.StudioClearVideo) }, enabled = isFree,
    )
    SourceMenu(isChoosing, { isChoosing = false }, onPickVideo, onOpenBatch)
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
    onPickVideo: (VideoSource) -> Unit,
    onOpenBatch: () -> Unit,
) {
    var isOpen by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Column(
            Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 48.dp, bottom = 40.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(22.dp),
        ) {
            Icon(MovingPhotoIcon, null, tint = App.colors.accent, modifier = Modifier.size(60.dp))
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.empty_title), style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
                Text(
                    stringResource(R.string.empty_subtitle),
                    style = MaterialTheme.typography.bodyMedium, color = App.colors.secondary, textAlign = TextAlign.Center,
                )
            }
            if (state.isProbing) {
                Column(
                    Modifier.padding(20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    CircularProgressIndicator(Modifier.size(32.dp), color = App.colors.secondary, strokeWidth = 3.dp)
                    Text(stringResource(R.string.empty_reading), style = MaterialTheme.typography.bodyMedium, color = App.colors.secondary)
                }
            } else {
                Column(Modifier.widthIn(max = 420.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    ActionButton(
                        stringResource(R.string.empty_choose), { onPickVideo(VideoSource.GALLERY) }, Modifier.fillMaxWidth(), isMain = true, icon = Icons.Rounded.VideoLibrary,
                    )
                    ActionButton(
                        stringResource(R.string.menu_files), { onPickVideo(VideoSource.FILES) }, Modifier.fillMaxWidth(),
                        icon = Icons.Rounded.CreateNewFolder,
                    )
                    TextButton(onOpenBatch, Modifier.fillMaxWidth().heightIn(min = 44.dp)) {
                        Text(
                            if (state.batchItems.isEmpty()) stringResource(R.string.batch_choose) else batchSummary(state),
                            style = MaterialTheme.typography.bodyMedium, color = App.colors.accent,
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Workspace(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    /** The bar at the lower edge. It opens the checks and options when they are not on the page. */
    bar: @Composable (onDetails: (() -> Unit)?) -> Unit,
    onPickCollageVideo: (VideoSource) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val moment = rememberPlayedMoment(state, onEvent)
    var isFullscreen by rememberSaveable { mutableStateOf(false) }
    var showsDetails by rememberSaveable { mutableStateOf(false) }
    // The tools must not scroll away under a finger that is adjusting something.
    var isHeld by remember { mutableStateOf(false) }
    val hold: (Boolean) -> Unit = {
        isHeld = it
        onEvent(BridgeUiEvent.StudioHeld(it))
    }
    // A result or an error is shown at once, but only when it is new.
    val news = state.studioCreatedResult?.historyId ?: state.studioError
    var seen by rememberSaveable { mutableStateOf(news) }
    LaunchedEffect(news) {
        if (news != null && news != seen) showsDetails = true
        seen = news
    }

    val stage = @Composable { modifier: Modifier -> Stage(state, video, plan, moment, { isFullscreen = true }, onEvent, hold, modifier) }
    val tools = @Composable { modifier: Modifier ->
        ToolsCard(state, video, plan, moment, isHeld, onPickCollageVideo, onEvent, hold, modifier)
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        // The width that is really free decides, not the kind of device.
        if (maxWidth >= 760.dp) {
            val inspectorWidth = (maxWidth * 0.37f).coerceIn(312.dp, 372.dp)
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                StageAndTools(stage, tools, Modifier.weight(1f).padding(bottom = 16.dp))
                Column(Modifier.width(inspectorWidth).fillMaxHeight()) {
                    Box(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
                        Details(state, video, plan, onOpenInGallery, onEvent)
                    }
                    bar(null)
                }
            }
        } else {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                StageAndTools(stage, tools, Modifier.weight(1f).widthIn(max = 712.dp).padding(start = 16.dp, end = 16.dp, bottom = 8.dp))
                bar { showsDetails = true }
            }
            if (showsDetails) {
                ModalBottomSheet({ showsDetails = false }) {
                    Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 24.dp)) {
                        Text(
                            stringResource(R.string.details_title), style = MaterialTheme.typography.titleLarge,
                            modifier = Modifier.padding(bottom = 12.dp),
                        )
                        Details(state, video, plan, onOpenInGallery, onEvent)
                    }
                }
            }
        }
    }

    if (isFullscreen) FullscreenPreview(state, video, plan, moment, onEvent) { isFullscreen = false }
}

/** Nothing here scrolls as a whole: the preview stays in view above the tools. */
@Composable
private fun StageAndTools(stage: @Composable (Modifier) -> Unit, tools: @Composable (Modifier) -> Unit, modifier: Modifier) =
    BoxWithConstraints(modifier) {
        // The whole timeline has to fit below the preview.
        val stageHeight = min(maxHeight * 0.58f, maxHeight - TIMELINE_HEIGHT).coerceAtLeast(170.dp)
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            stage(Modifier.height(stageHeight))
            tools(Modifier.weight(1f))
        }
    }

/** The tools card with the timeline, and the space above it. */
private val TIMELINE_HEIGHT = 286.dp

/** Checks and options: beside the preview, or in a sheet on a phone. */
@Composable
private fun Details(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    state.studioError?.let { ErrorCard(it) }
    state.studioCreatedResult?.let { result ->
        ResultCard(
            result,
            onOpenGallery = { onOpenInGallery(result.contentUri) },
            onSendToIphone = { onEvent(BridgeUiEvent.ScanSendExistingMotionPhoto(result.localCopyPath, result.contentUri)) },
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

@Composable
private fun ToolsCard(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    isHeld: Boolean,
    onPickCollageVideo: (VideoSource) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
    modifier: Modifier,
) = ElevatedCard(modifier.fillMaxWidth()) {
    Row(Modifier.padding(start = 12.dp, end = 4.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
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
        if (state.studioTool == StudioTool.TIMELINE) {
            HelpTip(R.string.timeline_help, R.string.best_moment_hint)
        } else {
            HelpTip(if (state.studioTool == StudioTool.FRAMING) R.string.framing_help else R.string.motion_help)
        }
    }

    Column(
        // Every tool starts at its top.
        Modifier.weight(1f).verticalScroll(key(state.studioTool) { rememberScrollState() }, enabled = !isHeld)
            .padding(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (state.studioTool == StudioTool.TIMELINE) {
            // Another video starts with its own view.
            key(video.uriString) { TimelineTools(state, video, plan, onEvent, onHold) }
            return@Column
        }
        // "Keep original video" copies the video as it is, so nothing here applies to it.
        if (state.studioKeepOriginal) {
            Text(stringResource(R.string.tool_keeps_original), style = MaterialTheme.typography.bodySmall, color = App.colors.secondary)
        }
        val enabled = !state.studioKeepOriginal && !state.isCreating
        Box(Modifier.alpha(if (state.studioKeepOriginal) 0.45f else 1f)) {
            if (state.studioTool == StudioTool.FRAMING) {
                var isChoosing by remember { mutableStateOf(false) }
                FramingTools(state, video, enabled, { isChoosing = true }, onEvent, onHold)
                SourceMenu(isChoosing, { isChoosing = false }, onPickCollageVideo)
            } else {
                MotionTools(state, plan, moment, enabled, onEvent, onHold)
            }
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
    val range = state.trimRange(video)
    ClipTrimmer(
        range,
        plan.trimClip(),
        state.wakeWindow(plan),
        filmstrip = state.studioFilmstrip,
        waveform = if (state.studioRemoveSound || state.cannotHaveSound) emptyList() else state.studioWaveform,
        enabled = !state.isCreating,
        feel = { clip, part -> state.feel(range, clip, part) },
        onChange = { clip, part -> onEvent(BridgeUiEvent.StudioClipChanged(clip, part)) },
        onHold = {
            onHold(it)
            onEvent(BridgeUiEvent.StudioScrubbing(it))
        },
    ) {
        // A video hardly longer than the clip leaves nothing to choose.
        if (video.durationMs > 3500) {
            TextButton(
                { onEvent(BridgeUiEvent.StudioFindBestMoment) },
                enabled = !state.isFindingMoment && !state.isCreating && !state.isBatchRunning,
            ) {
                Text(
                    state.bestMomentNote
                        ?: stringResource(if (state.isFindingMoment) R.string.best_moment_searching else R.string.best_moment),
                    maxLines = 1,
                )
            }
        }
    }
}
