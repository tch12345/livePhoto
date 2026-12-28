package com.livephotostudio.bridge.ui.studio

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.Cancel
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.MotionPhotosOn
import androidx.compose.material.icons.rounded.MovieCreation
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.StudioCheckId
import com.livephotostudio.bridge.domain.StudioCheckStatus
import com.livephotostudio.bridge.domain.StudioCreatedResult
import com.livephotostudio.bridge.domain.StudioReadinessReport
import com.livephotostudio.bridge.domain.StudioTrimDefaults
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.evaluateStudioReadiness
import com.livephotostudio.bridge.domain.formatSecondsMs
import com.livephotostudio.bridge.domain.writtenVideo
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState

@Composable
fun StudioTabContent(
    state: BridgeUiState,
    isExpanded: Boolean,
    onPickVideo: () -> Unit,
    onPickCollageVideo: (Int?) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val video = state.studioVideo
    val plan = state.studioPlan

    if (video == null || plan == null) {
        StudioEmptyHero(
            isBusy = state.isBusy,
            onPickVideo = onPickVideo,
            modifier = modifier.fillMaxWidth(),
        )
        return
    }

    val moment = rememberPlayedMoment(state, onEvent)

    if (isExpanded) {
        // Two-pane layout for Android tablets, foldables, and landscape screens.
        Row(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(18.dp),
            verticalAlignment = Alignment.Top,
        ) {
            Column(
                modifier = Modifier.weight(1.1f),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                StudioPreviewStage(
                    state = state,
                    video = video,
                    plan = plan,
                    moment = moment,
                    // The tall Lock Screen shape needs more room.
                    stageHeightDp = if (state.studioEdit.isEdited) 460 else 320,
                    onEvent = onEvent,
                )
                StudioPlayRow(state = state, onEvent = onEvent)
                StudioTimelineCard(
                    video = video,
                    plan = plan,
                    enabled = !state.isBusy,
                    onEvent = onEvent,
                )
            }

            Column(
                modifier = Modifier.weight(0.9f),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                StudioAdjustCard(
                    state = state,
                    video = video,
                    plan = plan,
                    moment = moment,
                    onPickCollageVideo = onPickCollageVideo,
                    onEvent = onEvent,
                )
                StudioMetadataAndCreateCard(
                    video = video,
                    edit = state.studioEdit,
                    plan = plan,
                    isBusy = state.isBusy,
                    onPickVideo = onPickVideo,
                    onEvent = onEvent,
                )
                state.studioCreatedResult?.let { result ->
                    StudioResultCard(
                        result = result,
                        isBusy = state.isBusy,
                        onOpenInGallery = onOpenInGallery,
                        onEvent = onEvent,
                    )
                }
            }
        }
    } else {
        // Single-column layout for compact Android phones.
        Column(
            modifier = modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            StudioPreviewStage(
                state = state,
                video = video,
                plan = plan,
                moment = moment,
                // The tall Lock Screen shape needs more room.
                stageHeightDp = if (state.studioEdit.isEdited) 400 else 248,
                onEvent = onEvent,
            )
            StudioPlayRow(state = state, onEvent = onEvent)
            StudioAdjustCard(
                state = state,
                video = video,
                plan = plan,
                moment = moment,
                onPickCollageVideo = onPickCollageVideo,
                onEvent = onEvent,
            )
            StudioTimelineCard(
                video = video,
                plan = plan,
                enabled = !state.isBusy,
                onEvent = onEvent,
            )
            StudioMetadataAndCreateCard(
                video = video,
                edit = state.studioEdit,
                plan = plan,
                isBusy = state.isBusy,
                onPickVideo = onPickVideo,
                onEvent = onEvent,
            )
            state.studioCreatedResult?.let { result ->
                StudioResultCard(
                    result = result,
                    isBusy = state.isBusy,
                    onOpenInGallery = onOpenInGallery,
                    onEvent = onEvent,
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun StudioEmptyHero(
    isBusy: Boolean,
    onPickVideo: () -> Unit,
    modifier: Modifier = Modifier,
) {
    ElevatedCard(
        shape = RoundedCornerShape(24.dp),
        modifier = modifier,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 22.dp, vertical = 28.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Surface(
                color = MaterialTheme.colorScheme.primaryContainer,
                shape = CircleShape,
                modifier = Modifier.size(68.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Rounded.AutoAwesome,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onPrimaryContainer,
                        modifier = Modifier.size(34.dp),
                    )
                }
            }

            Spacer(modifier = Modifier.height(18.dp))
            Text(
                text = stringResource(R.string.studio_empty_title),
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            )
            Spacer(modifier = Modifier.height(10.dp))
            Text(
                text = stringResource(R.string.studio_empty_desc),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )

            Spacer(modifier = Modifier.height(22.dp))
            Button(
                onClick = onPickVideo,
                enabled = !isBusy,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(54.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.MovieCreation,
                    contentDescription = null,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(modifier = Modifier.width(10.dp))
                Text(
                    text = stringResource(R.string.studio_action_pick_video),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                )
            }

            Spacer(modifier = Modifier.height(18.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                FormatBadgeChip(label = "MP4")
                FormatBadgeChip(label = "MOV")
                FormatBadgeChip(label = "H.264")
                FormatBadgeChip(label = "HEVC")
                FormatBadgeChip(
                    label = stringResource(R.string.studio_chip_seft_xmp),
                    highlighted = true,
                )
            }
        }
    }
}

@Composable
private fun FormatBadgeChip(
    label: String,
    highlighted: Boolean = false,
) {
    Surface(
        color = if (highlighted) {
            MaterialTheme.colorScheme.secondaryContainer
        } else {
            MaterialTheme.colorScheme.surfaceVariant
        },
        shape = RoundedCornerShape(20.dp),
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = if (highlighted) FontWeight.SemiBold else FontWeight.Medium,
            color = if (highlighted) {
                MaterialTheme.colorScheme.onSecondaryContainer
            } else {
                MaterialTheme.colorScheme.onSurfaceVariant
            },
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
        )
    }
}

@Composable
private fun StudioPreviewStage(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    stageHeightDp: Int,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val written = writtenVideo(video, state.studioEdit)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(stageHeightDp.dp)
            .clip(RoundedCornerShape(22.dp))
            .background(Color(0xFF0B0E14)),
    ) {
        if (state.studioCoverPreview != null) {
            StudioPicture(
                state = state,
                video = video,
                plan = plan,
                moment = moment,
                touchable = !state.isBusy,
                onEvent = onEvent,
                modifier = Modifier.align(Alignment.Center),
            )
        } else {
            Box(
                modifier = Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.MovieCreation,
                    contentDescription = null,
                    tint = Color.White.copy(alpha = 0.25f),
                    modifier = Modifier.size(54.dp),
                )
            }
        }

        if (state.isLoadingPreview) {
            Surface(
                color = Color.Black.copy(alpha = 0.45f),
                shape = CircleShape,
                modifier = Modifier.align(Alignment.Center),
            ) {
                CircularProgressIndicator(
                    color = Color.White,
                    strokeWidth = 2.5.dp,
                    modifier = Modifier
                        .padding(10.dp)
                        .size(24.dp),
                )
            }
        }

        // Top-left LIVE Motion badge
        Surface(
            color = Color(0xD9F59E0B),
            shape = RoundedCornerShape(16.dp),
            modifier = Modifier
                .align(Alignment.TopStart)
                .padding(12.dp),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    imageVector = Icons.Rounded.MotionPhotosOn,
                    contentDescription = null,
                    tint = Color(0xFF1A1200),
                    modifier = Modifier.size(15.dp),
                )
                Spacer(modifier = Modifier.width(5.dp))
                Text(
                    text = stringResource(R.string.studio_badge_live),
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = FontWeight.Bold,
                    color = Color(0xFF1A1200),
                )
            }
        }

        // Top-right cover frame timestamp pill
        Surface(
            color = Color.Black.copy(alpha = 0.65f),
            shape = RoundedCornerShape(14.dp),
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(12.dp),
        ) {
            Text(
                text = formatSecondsMs(plan.keyframeMs),
                style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                color = Color.White,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
            )
        }

        // Bottom-left resolution & window badge
        Surface(
            color = Color.Black.copy(alpha = 0.65f),
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier
                .align(Alignment.BottomStart)
                .padding(12.dp),
        ) {
            // Next to the tall Lock Screen shape there is room for the length only.
            val resText = if (!state.studioEdit.isEdited && video.displayWidth > 0 && video.displayHeight > 0) {
                "${video.displayWidth} × ${video.displayHeight}  ·  ${formatSecondsMs(plan.clipDurationMs)}"
            } else {
                formatSecondsMs(plan.clipDurationMs)
            }
            Text(
                text = resText,
                style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                color = Color.White.copy(alpha = 0.92f),
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
            )
        }

        // Bottom-right Full-Screen Inspect button
        var showFullscreen by remember { mutableStateOf(false) }
        Surface(
            color = Color.Black.copy(alpha = 0.65f),
            shape = CircleShape,
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(10.dp),
        ) {
            IconButton(
                onClick = { showFullscreen = true },
                modifier = Modifier.size(36.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Fullscreen,
                    contentDescription = stringResource(R.string.studio_fullscreen_open),
                    tint = Color.White,
                    modifier = Modifier.size(20.dp),
                )
            }
        }

        if (showFullscreen) {
            Dialog(
                onDismissRequest = { showFullscreen = false },
                properties = DialogProperties(usePlatformDefaultWidth = false),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(Color.Black),
                ) {
                    if (state.studioCoverPreview != null) {
                        StudioPicture(
                            state = state,
                            video = video,
                            plan = plan,
                            moment = moment,
                            touchable = false,
                            onEvent = onEvent,
                            modifier = Modifier
                                .align(Alignment.Center)
                                .padding(vertical = 56.dp),
                        )
                    }
                    Surface(
                        color = Color.Black.copy(alpha = 0.72f),
                        shape = CircleShape,
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .padding(18.dp),
                    ) {
                        IconButton(onClick = { showFullscreen = false }) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = stringResource(R.string.studio_fullscreen_close),
                                tint = Color.White,
                            )
                        }
                    }
                    Surface(
                        color = Color.Black.copy(alpha = 0.72f),
                        shape = RoundedCornerShape(14.dp),
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(20.dp),
                    ) {
                        Text(
                            text = "${written.displayWidth}×${written.displayHeight} · ${formatSecondsMs(plan.clipDurationMs)} · ${formatSecondsMs(plan.keyframeMs)}",
                            style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                            color = Color.White,
                            modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun StudioTimelineCard(
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    enabled: Boolean,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    ElevatedCard(
        shape = RoundedCornerShape(20.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(18.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    imageVector = Icons.Rounded.Tune,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.studio_timeline_title),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f),
                )
                AssistChip(
                    onClick = { onEvent(BridgeUiEvent.StudioApplyRecommended) },
                    enabled = enabled,
                    leadingIcon = {
                        Icon(
                            imageVector = Icons.Rounded.Bolt,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                    },
                    label = {
                        Text(
                            text = stringResource(R.string.studio_action_optimal),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    },
                )
            }

            Spacer(modifier = Modifier.height(12.dp))

            // 2D X-Y Live Animation Pad (one-finger Duration + Cover Frame control)
            StudioAnimationXYPad(
                video = video,
                plan = plan,
                enabled = enabled,
                onEvent = onEvent,
            )

            Spacer(modifier = Modifier.height(14.dp))

            // 1. Start slider
            val maxStartMs = (video.durationMs - plan.clipDurationMs).coerceAtLeast(0L)
            SliderLabelRow(
                label = stringResource(R.string.studio_slider_start),
                valueText = formatSecondsMs(plan.startMs),
            )
            Slider(
                value = if (maxStartMs > 0L) plan.startMs.toFloat() else 0f,
                onValueChange = { value ->
                    onEvent(BridgeUiEvent.StudioStartChanged(value.toLong()))
                },
                valueRange = if (maxStartMs > 0L) 0f..maxStartMs.toFloat() else 0f..1f,
                enabled = enabled && maxStartMs > 0L,
                modifier = Modifier.fillMaxWidth(),
            )

            Spacer(modifier = Modifier.height(6.dp))

            // 2. Duration slider with golden pill
            val minClipMs = minOf(video.durationMs, StudioTrimDefaults.MIN_CLIP_MS)
            val maxClipMs = minOf(video.durationMs, StudioTrimDefaults.MAX_CLIP_MS)
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.studio_slider_duration),
                    style = MaterialTheme.typography.labelLarge,
                )
                Spacer(modifier = Modifier.width(8.dp))
                Surface(
                    color = if (plan.isGoldenRange) {
                        MaterialTheme.colorScheme.secondaryContainer
                    } else {
                        MaterialTheme.colorScheme.surfaceVariant
                    },
                    shape = RoundedCornerShape(12.dp),
                ) {
                    Text(
                        text = stringResource(R.string.studio_golden_pill),
                        style = MaterialTheme.typography.labelSmall,
                        color = if (plan.isGoldenRange) {
                            MaterialTheme.colorScheme.onSecondaryContainer
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                    )
                }
                Spacer(modifier = Modifier.weight(1f))
                Text(
                    text = formatSecondsMs(plan.clipDurationMs),
                    style = MaterialTheme.typography.labelLarge.copy(fontFamily = FontFamily.Monospace),
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            Slider(
                value = if (maxClipMs > minClipMs) plan.clipDurationMs.toFloat() else 0f,
                onValueChange = { value ->
                    onEvent(BridgeUiEvent.StudioDurationChanged(value.toLong()))
                },
                valueRange = if (maxClipMs > minClipMs) {
                    minClipMs.toFloat()..maxClipMs.toFloat()
                } else {
                    0f..1f
                },
                enabled = enabled && maxClipMs > minClipMs,
                modifier = Modifier.fillMaxWidth(),
            )

            Spacer(modifier = Modifier.height(6.dp))

            // 3. Cover Frame slider
            val coverMin = plan.startMs
            val coverMax = plan.endMs
            SliderLabelRow(
                label = stringResource(R.string.studio_slider_cover),
                valueText = "+${formatSecondsMs(plan.keyframeOffsetMs)} (${formatSecondsMs(plan.keyframeMs)})",
            )
            Slider(
                value = if (coverMax > coverMin) plan.keyframeMs.toFloat() else 0f,
                onValueChange = { value ->
                    onEvent(BridgeUiEvent.StudioKeyframeChanged(value.toLong()))
                },
                valueRange = if (coverMax > coverMin) {
                    coverMin.toFloat()..coverMax.toFloat()
                } else {
                    0f..1f
                },
                enabled = enabled && coverMax > coverMin,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun StudioAnimationXYPad(
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    enabled: Boolean,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val minClipMs = minOf(video.durationMs, StudioTrimDefaults.MIN_CLIP_MS).coerceAtLeast(100L)
    val maxClipMs = minOf(video.durationMs, StudioTrimDefaults.MAX_CLIP_MS).coerceAtLeast(minClipMs + 100L)
    val xRatio = if (plan.clipDurationMs > 0L) {
        (plan.keyframeOffsetMs.toFloat() / plan.clipDurationMs.toFloat()).coerceIn(0f, 1f)
    } else {
        0.75f
    }
    val yRatio = ((plan.clipDurationMs - minClipMs).toFloat() / (maxClipMs - minClipMs).toFloat()).coerceIn(0f, 1f)
    val inPassZone = plan.isGoldenRange && plan.keyframeOffsetMs >= 450L

    val passGreen = Color(0xFF16A34A)
    val warnAmber = Color(0xFFD97706)
    val activeColor = if (inPassZone) passGreen else warnAmber
    val gridColor = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.08f)
    val accentColor = MaterialTheme.colorScheme.primary

    fun dispatchPoint(offset: Offset, size: Size) {
        if (!enabled || size.width <= 1f || size.height <= 1f) return
        val padPx = 24f
        val innerW = (size.width - padPx * 2f).coerceAtLeast(1f)
        val innerH = (size.height - padPx * 2f).coerceAtLeast(1f)
        val nx = ((offset.x - padPx) / innerW).coerceIn(0f, 1f)
        val ny = (1f - (offset.y - padPx) / innerH).coerceIn(0f, 1f)
        val nextDur = (minClipMs + ny * (maxClipMs - minClipMs)).toLong()
        val nextKf = plan.startMs + (nx * nextDur).toLong()
        onEvent(BridgeUiEvent.StudioDurationAndKeyframeChanged(nextDur, nextKf))
    }

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.studio_xypad_title),
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            Surface(
                color = activeColor.copy(alpha = 0.14f),
                shape = RoundedCornerShape(10.dp),
            ) {
                Text(
                    text = stringResource(
                        R.string.studio_xypad_readout,
                        (xRatio * 100f).toInt(),
                        formatSecondsMs(plan.clipDurationMs),
                    ),
                    style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                    fontWeight = FontWeight.Bold,
                    color = activeColor,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                )
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(148.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.65f))
                .pointerInput(enabled, plan.startMs, minClipMs, maxClipMs) {
                    detectTapGestures { pos ->
                        dispatchPoint(pos, Size(size.width.toFloat(), size.height.toFloat()))
                    }
                }
                .pointerInput(enabled, plan.startMs, minClipMs, maxClipMs) {
                    detectDragGestures { change, _ ->
                        change.consume()
                        dispatchPoint(change.position, Size(size.width.toFloat(), size.height.toFloat()))
                    }
                },
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val padPx = 24f
                val innerW = (size.width - padPx * 2f).coerceAtLeast(1f)
                val innerH = (size.height - padPx * 2f).coerceAtLeast(1f)

                // 4x4 grid lines
                for (step in 1..3) {
                    val gx = padPx + innerW * step / 4f
                    drawLine(gridColor, Offset(gx, padPx), Offset(gx, padPx + innerH), strokeWidth = 1.5f)
                    val gy = padPx + innerH * step / 4f
                    drawLine(gridColor, Offset(padPx, gy), Offset(padPx + innerW, gy), strokeWidth = 1.5f)
                }

                // Green PASS zone (1500..3000ms duration x >=450ms cover lead-in)
                if (maxClipMs >= StudioTrimDefaults.GOLDEN_MIN_MS) {
                    val lowY = ((StudioTrimDefaults.GOLDEN_MIN_MS - minClipMs).toFloat() / (maxClipMs - minClipMs).toFloat()).coerceIn(0f, 1f)
                    val highY = ((StudioTrimDefaults.MAX_CLIP_MS - minClipMs).toFloat() / (maxClipMs - minClipMs).toFloat()).coerceIn(0f, 1f)
                    val safeX = (450f / plan.clipDurationMs.coerceAtLeast(1500L).toFloat()).coerceIn(0.15f, 0.85f)
                    val left = padPx + safeX * innerW
                    val top = padPx + (1f - highY) * innerH
                    val bottom = padPx + (1f - lowY) * innerH
                    val zoneW = (padPx + innerW - left).coerceAtLeast(16f)
                    val zoneH = (bottom - top).coerceAtLeast(16f)
                    drawRoundRect(
                        color = passGreen.copy(alpha = 0.14f),
                        topLeft = Offset(left, top),
                        size = Size(zoneW, zoneH),
                        cornerRadius = CornerRadius(18f, 18f),
                    )
                    drawRoundRect(
                        color = passGreen.copy(alpha = 0.5f),
                        topLeft = Offset(left, top),
                        size = Size(zoneW, zoneH),
                        cornerRadius = CornerRadius(18f, 18f),
                        style = Stroke(
                            width = 2.5f,
                            pathEffect = PathEffect.dashPathEffect(floatArrayOf(10f, 8f), 0f),
                        ),
                    )
                }

                val hx = padPx + xRatio * innerW
                val hy = padPx + (1f - yRatio) * innerH

                // Smooth settling preview curve
                val curve = Path().apply {
                    moveTo(padPx, padPx + innerH * 0.88f)
                    cubicTo(
                        padPx + (hx - padPx) * 0.45f,
                        padPx + innerH * 0.84f,
                        padPx + (hx - padPx) * 0.78f,
                        hy,
                        hx,
                        hy,
                    )
                }
                drawPath(
                    path = curve,
                    color = activeColor.copy(alpha = 0.55f),
                    style = Stroke(width = 4f, cap = StrokeCap.Round),
                )

                // Active crosshairs
                val dash = PathEffect.dashPathEffect(floatArrayOf(8f, 8f), 0f)
                drawLine(accentColor.copy(alpha = 0.35f), Offset(hx, padPx), Offset(hx, padPx + innerH), strokeWidth = 2f, pathEffect = dash)
                drawLine(accentColor.copy(alpha = 0.35f), Offset(padPx, hy), Offset(padPx + innerW, hy), strokeWidth = 2f, pathEffect = dash)

                // Handle puck
                drawCircle(color = Color.White, radius = 20f, center = Offset(hx, hy))
                drawCircle(color = activeColor, radius = 15f, center = Offset(hx, hy))
            }

            Text(
                text = stringResource(R.string.studio_xypad_axis_y),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            )
            Text(
                text = stringResource(R.string.studio_xypad_pass_zone),
                style = MaterialTheme.typography.labelSmall,
                fontWeight = FontWeight.Bold,
                color = passGreen,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            )
            Text(
                text = stringResource(R.string.studio_xypad_axis_x),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            )
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val presets = listOf(
                Triple(R.string.studio_xypad_preset_snappy, 1800L, 0.72),
                Triple(R.string.studio_xypad_preset_balanced, 2500L, 0.75),
                Triple(R.string.studio_xypad_preset_cinema, 3000L, 0.80),
            )
            presets.forEach { (labelRes, durMs, ratio) ->
                val targetDur = durMs.coerceIn(minClipMs, maxClipMs)
                val targetKf = plan.startMs + (targetDur * ratio).toLong()
                OutlinedButton(
                    onClick = {
                        onEvent(BridgeUiEvent.StudioDurationAndKeyframeChanged(targetDur, targetKf))
                    },
                    enabled = enabled,
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 6.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = stringResource(labelRes),
                        style = MaterialTheme.typography.labelSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun SliderLabelRow(
    label: String,
    valueText: String,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelLarge,
            modifier = Modifier.weight(1f),
        )
        Text(
            text = valueText,
            style = MaterialTheme.typography.labelLarge.copy(fontFamily = FontFamily.Monospace),
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.primary,
        )
    }
}

@Composable
private fun StudioMetadataAndCreateCard(
    video: StudioVideoInfo,
    edit: ClipEdit,
    plan: StudioTrimPlan,
    isBusy: Boolean,
    onPickVideo: () -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    ElevatedCard(
        shape = RoundedCornerShape(20.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(18.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = video.displayName,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(modifier = Modifier.height(2.dp))
                    Text(
                        text = "${stringResource(R.string.studio_meta_source_duration, formatSecondsMs(video.durationMs))} · ${TransferProtocol.formatByteSize(video.fileSizeBytes)}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                IconButton(
                    onClick = { onEvent(BridgeUiEvent.StudioClearVideo) },
                    enabled = !isBusy,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = stringResource(R.string.studio_action_clear_video),
                        modifier = Modifier.size(20.dp),
                    )
                }
            }

            Spacer(modifier = Modifier.height(10.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FormatBadgeChip(
                    label = stringResource(if (edit.isEdited) R.string.studio_badge_rendered else R.string.studio_badge_lossless),
                    highlighted = true,
                )
            }

            Spacer(modifier = Modifier.height(14.dp))
            StudioPassIndicatorCard(report = evaluateStudioReadiness(writtenVideo(video, edit), plan))

            Spacer(modifier = Modifier.height(16.dp))
            Button(
                onClick = { onEvent(BridgeUiEvent.StudioCreateMotionPhoto) },
                enabled = !isBusy,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(52.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.AutoAwesome,
                    contentDescription = null,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.studio_action_create),
                    fontWeight = FontWeight.SemiBold,
                )
            }

            Spacer(modifier = Modifier.height(10.dp))
            OutlinedButton(
                onClick = onPickVideo,
                enabled = !isBusy,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(46.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.VideoLibrary,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(text = stringResource(R.string.studio_action_change_video))
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun StudioPassIndicatorCard(report: StudioReadinessReport) {
    val (container, accent, icon, titleText) = when (report.verdict) {
        MotionPassVerdict.PASS -> Quadruple(
            Color(0x1F16A34A),
            Color(0xFF15803D),
            Icons.Rounded.CheckCircle,
            stringResource(R.string.studio_verdict_pass, report.score),
        )
        MotionPassVerdict.CAUTION -> Quadruple(
            Color(0x24D97706),
            Color(0xFFB45309),
            Icons.Rounded.WarningAmber,
            stringResource(R.string.studio_verdict_caution, report.score),
        )
        MotionPassVerdict.FAIL -> Quadruple(
            MaterialTheme.colorScheme.errorContainer,
            MaterialTheme.colorScheme.onErrorContainer,
            Icons.Rounded.Cancel,
            stringResource(R.string.studio_verdict_fail, report.score),
        )
    }

    Surface(
        color = container,
        shape = RoundedCornerShape(14.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = accent,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = titleText,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.Bold,
                    color = accent,
                )
            }

            Spacer(modifier = Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                PlatformPassPill(
                    text = stringResource(
                        if (report.androidGalleryPass) {
                            R.string.studio_pill_android_pass
                        } else {
                            R.string.studio_pill_android_fail
                        },
                    ),
                    passed = report.androidGalleryPass,
                    isWarning = false,
                )
                PlatformPassPill(
                    text = stringResource(
                        if (report.iphoneLockScreenPass) {
                            R.string.studio_pill_iphone_pass
                        } else {
                            R.string.studio_pill_iphone_caution
                        },
                    ),
                    passed = report.iphoneLockScreenPass,
                    isWarning = !report.iphoneLockScreenPass,
                )
            }

            Spacer(modifier = Modifier.height(8.dp))
            report.checks.forEach { check ->
                val (checkIcon, checkTint) = when (check.status) {
                    StudioCheckStatus.PASS -> Icons.Rounded.CheckCircle to Color(0xFF15803D)
                    StudioCheckStatus.WARN -> Icons.Rounded.WarningAmber to Color(0xFFB45309)
                    StudioCheckStatus.FAIL -> Icons.Rounded.Cancel to MaterialTheme.colorScheme.error
                }
                val labelRes = when (check.id) {
                    StudioCheckId.DURATION -> when (check.status) {
                        StudioCheckStatus.PASS -> R.string.studio_check_duration_pass
                        StudioCheckStatus.WARN -> R.string.studio_check_duration_warn
                        StudioCheckStatus.FAIL -> R.string.studio_check_duration_fail
                    }
                    StudioCheckId.COVER_LEADIN -> when (check.status) {
                        StudioCheckStatus.PASS -> R.string.studio_check_leadin_pass
                        StudioCheckStatus.WARN -> R.string.studio_check_leadin_warn
                        StudioCheckStatus.FAIL -> R.string.studio_check_leadin_fail
                    }
                    StudioCheckId.IPHONE_RESOLUTION -> when (check.status) {
                        StudioCheckStatus.PASS -> R.string.studio_check_iphone_res_pass
                        StudioCheckStatus.WARN, StudioCheckStatus.FAIL -> R.string.studio_check_iphone_res_warn
                    }
                    StudioCheckId.ANDROID_GALLERY -> when (check.status) {
                        StudioCheckStatus.PASS, StudioCheckStatus.WARN -> R.string.studio_check_android_pass
                        StudioCheckStatus.FAIL -> R.string.studio_check_android_fail
                    }
                }
                Row(
                    modifier = Modifier.padding(vertical = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        imageVector = checkIcon,
                        contentDescription = null,
                        tint = checkTint,
                        modifier = Modifier.size(15.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(
                        text = stringResource(labelRes),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                }
            }
        }
    }
}

@Composable
private fun PlatformPassPill(
    text: String,
    passed: Boolean,
    isWarning: Boolean,
) {
    val bg = when {
        passed -> Color(0xFF15803D).copy(alpha = 0.16f)
        isWarning -> Color(0xFFB45309).copy(alpha = 0.16f)
        else -> MaterialTheme.colorScheme.error.copy(alpha = 0.16f)
    }
    val fg = when {
        passed -> Color(0xFF15803D)
        isWarning -> Color(0xFFB45309)
        else -> MaterialTheme.colorScheme.error
    }
    Surface(color = bg, shape = RoundedCornerShape(10.dp)) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
            color = fg,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun StudioResultCard(
    result: StudioCreatedResult,
    isBusy: Boolean,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    ElevatedCard(
        shape = RoundedCornerShape(20.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(18.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    imageVector = Icons.Rounded.CheckCircle,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.secondary,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.studio_result_title),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f),
                )
                val (pillBg, pillFg, pillText) = when (result.passVerdict) {
                    MotionPassVerdict.PASS -> Triple(
                        Color(0xFF15803D).copy(alpha = 0.16f),
                        Color(0xFF15803D),
                        stringResource(R.string.badge_pass_score, result.readinessScore),
                    )
                    MotionPassVerdict.CAUTION -> Triple(
                        Color(0xFFB45309).copy(alpha = 0.16f),
                        Color(0xFFB45309),
                        stringResource(R.string.badge_caution_score, result.readinessScore),
                    )
                    MotionPassVerdict.FAIL -> Triple(
                        MaterialTheme.colorScheme.error.copy(alpha = 0.16f),
                        MaterialTheme.colorScheme.error,
                        stringResource(R.string.badge_fail_score, result.readinessScore),
                    )
                }
                Surface(color = pillBg, shape = RoundedCornerShape(10.dp)) {
                    Text(
                        text = pillText,
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.Bold,
                        color = pillFg,
                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                    )
                }
            }
            Spacer(modifier = Modifier.height(6.dp))
            Text(
                text = "${result.relativePath}/${result.filename}",
                style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(4.dp))
            Text(
                text = stringResource(
                    R.string.studio_result_meta,
                    TransferProtocol.formatByteSize(result.videoPayloadBytes.toLong()),
                    TransferProtocol.formatByteSize(result.fileSizeBytes),
                    formatSecondsMs(result.keyframeOffsetMs),
                ),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(modifier = Modifier.height(8.dp))
            FormatBadgeChip(
                label = stringResource(R.string.studio_chip_seft_xmp),
                highlighted = true,
            )

            Spacer(modifier = Modifier.height(14.dp))
            Button(
                onClick = {
                    onEvent(
                        BridgeUiEvent.ScanSendExistingMotionPhoto(
                            localCopyPath = result.localCopyPath,
                            contentUri = result.contentUri,
                        ),
                    )
                },
                enabled = !isBusy,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.QrCodeScanner,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(text = stringResource(R.string.studio_action_send_iphone_scan))
            }

            Spacer(modifier = Modifier.height(8.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilledTonalButton(
                    onClick = {
                        onEvent(
                            BridgeUiEvent.HostExistingMotionPhoto(
                                localCopyPath = result.localCopyPath,
                                contentUri = result.contentUri,
                            ),
                        )
                    },
                    enabled = !isBusy,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier
                        .weight(1f)
                        .height(46.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.QrCode2,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(
                        text = stringResource(R.string.studio_action_host_qr),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                OutlinedButton(
                    onClick = { onOpenInGallery(result.contentUri) },
                    enabled = !isBusy,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier
                        .weight(1f)
                        .height(46.dp),
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(
                        text = stringResource(R.string.studio_action_open_gallery),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

private data class Quadruple<A, B, C, D>(
    val first: A,
    val second: B,
    val third: C,
    val fourth: D,
)
