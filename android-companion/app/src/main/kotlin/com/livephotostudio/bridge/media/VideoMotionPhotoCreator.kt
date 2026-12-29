package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.media.MediaMuxer
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import com.livephotostudio.bridge.codec.CameraNames
import com.livephotostudio.bridge.codec.MotionPhotoCodec
import com.livephotostudio.bridge.codec.PhotoExif
import com.livephotostudio.bridge.data.RecentHistoryStore
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.PixelSize
import com.livephotostudio.bridge.domain.Playback
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.RecentItemSource
import com.livephotostudio.bridge.domain.SourceInfo
import com.livephotostudio.bridge.domain.StudioCreatedResult
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.averageRate
import com.livephotostudio.bridge.domain.evaluateStudioReadiness
import com.livephotostudio.bridge.domain.isSmallVideo
import com.livephotostudio.bridge.domain.needsEncoding
import com.livephotostudio.bridge.domain.parsePlace
import com.livephotostudio.bridge.domain.writtenVideo
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.util.Locale
import java.util.UUID
import kotlin.math.roundToLong

/** A finished moving photo in [file], not saved yet, with what was read back from it. */
class MadePhoto(
    val file: File,
    val sourceName: String,
    val width: Int,
    val height: Int,
    val durationMs: Long,
    val videoBytes: Int,
    val keyframeOffsetMs: Long,
    val score: Int,
    val verdict: MotionPassVerdict,
    val isEncoded: Boolean,
)

/**
 * On-device lossless Video -> Android Motion Photo creator powered purely by Android SDK
 * `MediaMetadataRetriever` + `MediaExtractor` + `MediaMuxer` (API 26+) and [MotionPhotoCodec].
 *
 * Zero FFmpeg / zero native `.so` bloat: video and audio tracks are remuxed without re-encoding,
 * paired with a full-resolution 95% JPEG cover frame and dual Samsung SEFT + Google XMP metadata.
 */
object VideoMotionPhotoCreator {
    private const val MIN_MUX_BUFFER_BYTES = 1024 * 1024
    private const val MAX_MUX_BUFFER_BYTES = 8 * 1024 * 1024
    private const val COVER_JPEG_QUALITY = 95
    private const val RATE_FRAMES = 300

    /**
     * Reads video duration, dimensions, rotation, display name, and file size via
     * `MediaMetadataRetriever` and `ContentResolver`.
     */
    suspend fun probeVideo(context: Context, uri: Uri): StudioVideoInfo =
        withContext(Dispatchers.IO) {
            val resolver = context.contentResolver
            val (displayName, listedSize) = nameAndSize(context, uri)
            var fileSizeBytes = listedSize

            if (fileSizeBytes < 0L) {
                fileSizeBytes = runCatching {
                    resolver.openAssetFileDescriptor(uri, "r")?.use { it.length } ?: 0L
                }.getOrDefault(0L)
            }

            val retriever = MediaMetadataRetriever()
            try {
                retriever.setDataSource(context, uri)
                val durationMs = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
                    ?.toLongOrNull()
                    ?: 0L
                val width = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)
                    ?.toIntOrNull()
                    ?: 0
                val height = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
                    ?.toIntOrNull()
                    ?: 0
                val rawRotation = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)
                    ?.toIntOrNull()
                    ?: 0
                val normalizedRotation = normalizeRotationDegrees(rawRotation)

                if (durationMs <= 0L) {
                    throw IOException("Selected video has invalid or unreadable duration")
                }

                StudioVideoInfo(
                    uriString = uri.toString(),
                    displayName = TransferProtocol.sanitizeFilename(displayName, "video.mp4"),
                    durationMs = durationMs,
                    width = width,
                    height = height,
                    rotationDegrees = normalizedRotation,
                    fileSizeBytes = fileSizeBytes.coerceAtLeast(0L),
                ).withStreamFacts(context, uri, retriever)
            } finally {
                runCatching { retriever.release() }
            }
        }

    /** The name of a video without reading it. */
    suspend fun videoName(context: Context, uri: Uri): String = withContext(Dispatchers.IO) {
        TransferProtocol.sanitizeFilename(runCatching { nameAndSize(context, uri).first }.getOrDefault(""), "video.mp4")
    }

    /** The size is -1 when it is not known. */
    private fun nameAndSize(context: Context, uri: Uri): Pair<String, Long> {
        var name = "video_${System.currentTimeMillis()}.mp4"
        var size = -1L
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                if (nameIdx >= 0 && !cursor.isNull(nameIdx)) name = cursor.getString(nameIdx)
                if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) size = cursor.getLong(sizeIdx)
            }
        }
        return name to size
    }

    /** Adds the frame rate, codec, HDR, sound, place and camera. A file that does not say them can still be used. */
    private fun StudioVideoInfo.withStreamFacts(
        context: Context,
        uri: Uri,
        retriever: MediaMetadataRetriever,
    ): StudioVideoInfo {
        var rate = 0.0
        val format = runCatching {
            openTrack(context, uri, "video/")?.let { (extractor, format) ->
                try {
                    rate = averageRate(extractor)
                } finally {
                    extractor.release()
                }
                format
            }
        }.getOrNull()
        val transfer = format?.takeIf { it.containsKey(MediaFormat.KEY_COLOR_TRANSFER) }?.getInteger(MediaFormat.KEY_COLOR_TRANSFER)
        val (make, model) = readParts(context, uri, CameraNames::find) ?: (null to null)
        return copy(
            fps = rate,
            codec = when (val mime = format?.getString(MediaFormat.KEY_MIME)) {
                null -> ""
                MediaFormat.MIMETYPE_VIDEO_AVC -> "H264"
                else -> mime.substringAfter('/').substringAfterLast('.').uppercase(Locale.US)
            },
            isHdr = transfer == MediaFormat.COLOR_TRANSFER_ST2084 || transfer == MediaFormat.COLOR_TRANSFER_HLG,
            hasAudio = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO) == "yes",
            // Android hides the place of a gallery video from apps without the permission for it. Then it stays unknown.
            source = SourceInfo(
                parsePlace(retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_LOCATION)), make, model,
            ),
        )
    }

    /** Counted from the frames themselves: many files say nothing about it, or only a rounded number. */
    private fun averageRate(extractor: MediaExtractor): Double {
        val times = ArrayList<Long>()
        while (extractor.sampleTime >= 0 && times.size < RATE_FRAMES) {
            times += extractor.sampleTime
            if (!extractor.advance()) return averageRate(times, isWhole = true)
        }
        return averageRate(times, isWhole = times.size < RATE_FRAMES)
    }

    /**
     * Extracts a preview Bitmap at [timeUs] scaled within [maxDimension] px for responsive UI scrubbing.
     */
    suspend fun extractCoverFrame(
        context: Context,
        uri: Uri,
        timeUs: Long,
        maxDimension: Int = 960,
    ): Bitmap? = withContext(Dispatchers.IO) {
        val safeTimeUs = timeUs.coerceAtLeast(0L)
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, uri)
            retriever.smallFrame(safeTimeUs, MediaMetadataRetriever.OPTION_CLOSEST, maxDimension)
                ?: retriever.smallFrame(safeTimeUs, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, maxDimension)
        } catch (_: Exception) {
            null
        } finally {
            runCatching { retriever.release() }
        }
    }

    /**
     * Extracts a full-resolution (zero downscale) 95% JPEG cover frame at [timeUs].
     */
    suspend fun extractCoverJpegBytes(
        context: Context,
        uri: Uri,
        timeUs: Long,
    ): ByteArray = withContext(Dispatchers.IO) {
        val safeTimeUs = timeUs.coerceAtLeast(0L)
        val retriever = MediaMetadataRetriever()
        var frame: Bitmap? = null
        try {
            retriever.setDataSource(context, uri)
            frame = retriever.getFrameAtTime(
                safeTimeUs,
                MediaMetadataRetriever.OPTION_CLOSEST,
            ) ?: retriever.getFrameAtTime(
                safeTimeUs,
                MediaMetadataRetriever.OPTION_CLOSEST_SYNC,
            ) ?: throw IOException("Unable to decode cover frame from video")

            val out = ByteArrayOutputStream(256 * 1024)
            if (!frame.compress(Bitmap.CompressFormat.JPEG, COVER_JPEG_QUALITY, out)) {
                throw IOException("Failed to encode JPEG cover frame")
            }
            out.toByteArray()
        } finally {
            frame?.recycle()
            runCatching { retriever.release() }
        }
    }

    /**
     * Losslessly trims the selected video window into a clean ISO MP4, extracts a full-resolution
     * JPEG cover frame, packages both via [MotionPhotoCodec.build] (Samsung SEFT + Google XMP),
     * and re-verifies the bytes before it writes them to [output]. Nothing is left there when it fails.
     * A clip with changes, or one the iPhone Lock Screen could not move well ([needsEncoding]), is encoded once by
     * [EditRenderer]. [keepOriginal] always copies. [removeSound] and [keepInfo] (place and camera) apply to both ways.
     * A clip that plays in reverse or bounces has no sound.
     */
    suspend fun makePhoto(
        context: Context,
        uri: Uri,
        videoInfo: StudioVideoInfo,
        plan: StudioTrimPlan,
        output: File,
        edit: ClipEdit = ClipEdit(),
        keepOriginal: Boolean = false,
        removeSound: Boolean = false,
        keepInfo: Boolean = true,
        onStart: (Boolean) -> Unit = {},
        onStepProgress: (Float) -> Unit = {},
    ): MadePhoto = withContext(Dispatchers.IO) {
        val stagingDir = File(context.cacheDir, "studio-staging").apply { mkdirs() }
        val tempMp4 = File.createTempFile("studio-clip-", ".mp4", stagingDir)
        var isWritten = false

        try {
            // Repeated frames make the motion stutter, so an encoded clip leaves them out. A clip that cannot be measured is
            // converted as it is.
            fun measured(video: Uri, startMs: Long, endMs: Long) = try {
                MotionMeter.measure(context, video, startMs * 1000L, endMs * 1000L) { ensureActive() }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                null
            }
            val reading = measured(uri, plan.startMs, plan.endMs)
            // The other videos of a collage play from their beginning.
            val repeats = if (keepOriginal) {
                listOf(emptyList())
            } else {
                listOf(reading?.repeatedTimes.orEmpty()) + edit.collageVideos.map {
                    measured(Uri.parse(it.uriString), 0L, minOf(plan.clipDurationMs, it.durationMs))?.repeatedTimes.orEmpty()
                }
            }
            val written = writtenVideo(videoInfo, edit, keepOriginal)
            val isEncoded = needsEncoding(videoInfo, edit, keepOriginal, repeats.any { it.isNotEmpty() }, plan.startMs)
            // Sound does not fit a picture that runs backwards.
            val isSilent = removeSound || (isEncoded && edit.direction != Playback.FORWARD)
            onStart(isEncoded)
            val rendered = if (isEncoded) {
                EditRenderer.render(
                    context = context,
                    video = videoInfo,
                    plan = plan,
                    edit = edit,
                    // An encoder needs even sides.
                    size = PixelSize(written.displayWidth / 2 * 2, written.displayHeight / 2 * 2),
                    repeats = repeats,
                    removeSound = isSilent,
                    output = tempMp4,
                    checkpoint = { ensureActive() },
                    onProgress = { onStepProgress(0.05f + 0.55f * it) },
                )
            } else {
                null
            }
            val actualStartUs = if (rendered != null) {
                plan.startMs * 1000L
            } else {
                onStepProgress(0.15f)
                trimLosslessMp4(
                    context = context,
                    uri = uri,
                    startUs = plan.startMs * 1000L,
                    endUs = plan.endMs * 1000L,
                    rotationDegrees = videoInfo.normalizedRotation,
                    removeSound = removeSound,
                    outputFile = tempMp4,
                )
            }

            // A copy can begin before the chosen start; report the length it really has.
            val writtenMs = plan.endMs - actualStartUs / 1000L

            onStepProgress(0.60f)
            val mp4Bytes = tempMp4.readBytes()
            if (!MotionPhotoCodec.looksLikeIsoVideo(mp4Bytes)) {
                throw IOException("Trimmed MP4 is missing a valid ISO ftyp header")
            }
            if (isSilent) {
                openTrack(context, Uri.fromFile(tempMp4), "audio/")?.let { (extractor, _) ->
                    extractor.release()
                    throw IOException("The new video still has sound")
                }
            }

            onStepProgress(0.65f)
            val keyframeUs = plan.keyframeMs * 1000L
            // The cover of an edited clip is the very picture that was written into the movie.
            val cover = rendered?.coverJpeg ?: extractCoverJpegBytes(context, uri, keyframeUs)
            val jpegBytes = if (keepInfo) PhotoExif.adding(videoInfo.source, cover) else cover
            val exactKeyframeOffsetUs = rendered?.let { (it.coverSec * 1e6).roundToLong() }
                ?: (keyframeUs - actualStartUs).coerceAtLeast(0L)
            val exactKeyframeOffsetSec = exactKeyframeOffsetUs / 1_000_000.0

            onStepProgress(0.80f)
            val motionPhotoBytes = MotionPhotoCodec.build(
                jpegBytes = jpegBytes,
                mp4Bytes = mp4Bytes,
                keyframeOffsetSec = exactKeyframeOffsetSec,
            )
            // Re-open and verify generated bytes so we never save a partial or malformed Motion Photo.
            val verifiedInfo = MotionPhotoCodec.verify(motionPhotoBytes)

            FileOutputStream(output).use { out ->
                out.write(motionPhotoBytes)
                out.flush()
            }

            // The data rate is measured: an encoder may go over the rate it was given.
            val measured = written.copy(durationMs = writtenMs, fileSizeBytes = verifiedInfo.videoSize.toLong())
            val readiness = evaluateStudioReadiness(measured, plan).let { report ->
                reading?.let { report.adding(it.motion, repaired = !keepOriginal) } ?: report
            }
            // A small picture only moves on the Lock Screen when the motion is smoothed.
            val verdict = if (!edit.changesSpeed && isSmallVideo(videoInfo, edit)) MotionPassVerdict.FAIL else readiness.verdict
            isWritten = true
            MadePhoto(
                file = output,
                sourceName = videoInfo.displayName,
                width = written.displayWidth,
                height = written.displayHeight,
                durationMs = writtenMs,
                videoBytes = verifiedInfo.videoSize,
                keyframeOffsetMs = exactKeyframeOffsetUs / 1000L,
                score = readiness.score,
                verdict = verdict,
                isEncoded = isEncoded,
            )
        } finally {
            tempMp4.delete()
            if (!isWritten) output.delete()
        }
    }

    /** Saves a finished photo to the Android Gallery, dated today, and records a local copy in history. */
    suspend fun savePhoto(
        photo: MadePhoto,
        mediaRepository: MediaRepository,
        historyStore: RecentHistoryStore,
    ): StudioCreatedResult = withContext(Dispatchers.IO) {
        val baseStem = photo.sourceName.substringBeforeLast('.').ifBlank { "LivePhoto" }
        val suggestedName = TransferProtocol.ensureMotionPhotoFilename(
            rawName = "$baseStem.jpg",
            isMotionPhoto = true,
            timestampSec = System.currentTimeMillis() / 1000L,
        )
        val saved = mediaRepository.saveMotionPhotoToGallery(
            sourceFile = photo.file,
            suggestedFilename = suggestedName,
        )

        val historyId = UUID.randomUUID().toString()
        val localCopy = historyStore.saveLocalCopyFromFile(
            id = historyId,
            filename = saved.displayName,
            sourceFile = photo.file,
        )
        historyStore.addItem(
            RecentHistoryItem(
                id = historyId,
                createdAtEpochMs = System.currentTimeMillis(),
                filename = saved.displayName,
                contentUri = saved.uriString,
                localCopyPath = localCopy.absolutePath,
                width = photo.width,
                height = photo.height,
                durationMs = photo.durationMs,
                fileSizeBytes = saved.sizeBytes,
                source = RecentItemSource.STUDIO_CREATED,
                hasSamsungSeft = true,
                readinessScore = photo.score,
                passVerdict = photo.verdict,
            ),
        )

        StudioCreatedResult(
            historyId = historyId,
            filename = saved.displayName,
            contentUri = saved.uriString,
            localCopyPath = localCopy.absolutePath,
            relativePath = saved.relativePath,
            fileSizeBytes = saved.sizeBytes,
            videoPayloadBytes = photo.videoBytes,
            durationMs = photo.durationMs,
            width = photo.width,
            height = photo.height,
            keyframeOffsetMs = photo.keyframeOffsetMs,
            readinessScore = photo.score,
            passVerdict = photo.verdict,
            encoded = photo.isEncoded,
        )
    }

    /**
     * Losslessly remuxes `[startUs, endUs]` into an ISO MP4 using `MediaExtractor` + `MediaMuxer`.
     * Seeks to `SEEK_TO_PREVIOUS_SYNC` so the MP4 always starts on a clean decodable keyframe,
     * and returns the actual starting timestamp (`actualStartUs`) of the first written video sample.
     */
    private fun trimLosslessMp4(
        context: Context,
        uri: Uri,
        startUs: Long,
        endUs: Long,
        rotationDegrees: Int,
        removeSound: Boolean,
        outputFile: File,
    ): Long {
        val extractor = MediaExtractor()
        var muxer: MediaMuxer? = null
        var muxerStarted = false

        try {
            extractor.setDataSource(context, uri, null)

            var videoTrackIndex = -1
            var audioTrackIndex = -1
            var videoFormat: MediaFormat? = null
            var audioFormat: MediaFormat? = null

            for (i in 0 until extractor.trackCount) {
                val format = extractor.getTrackFormat(i)
                val mime = format.getString(MediaFormat.KEY_MIME) ?: continue
                if (videoTrackIndex < 0 && mime.startsWith("video/")) {
                    videoTrackIndex = i
                    videoFormat = format
                } else if (!removeSound && audioTrackIndex < 0 && mime.startsWith("audio/")) {
                    audioTrackIndex = i
                    audioFormat = format
                }
            }

            if (videoTrackIndex < 0 || videoFormat == null) {
                throw IOException("No video track found in selected file")
            }

            val localMuxer = MediaMuxer(
                outputFile.absolutePath,
                MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4,
            )
            muxer = localMuxer

            val muxerVideoTrack = localMuxer.addTrack(videoFormat)
            var muxerAudioTrack = -1
            if (audioTrackIndex >= 0 && audioFormat != null) {
                muxerAudioTrack = runCatching { localMuxer.addTrack(audioFormat) }.getOrDefault(-1)
            }

            localMuxer.setOrientationHint(normalizeRotationDegrees(rotationDegrees))
            localMuxer.start()
            muxerStarted = true

            extractor.selectTrack(videoTrackIndex)
            if (muxerAudioTrack >= 0) {
                extractor.selectTrack(audioTrackIndex)
            }

            extractor.seekTo(startUs.coerceAtLeast(0L), MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
            if (extractor.sampleTime < 0L) {
                extractor.seekTo(0L, MediaExtractor.SEEK_TO_CLOSEST_SYNC)
            }

            val maxInputSize = if (videoFormat.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) {
                videoFormat.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE)
            } else {
                MIN_MUX_BUFFER_BYTES
            }
            val bufferCapacity = maxInputSize.coerceIn(MIN_MUX_BUFFER_BYTES, MAX_MUX_BUFFER_BYTES)
            val byteBuffer = ByteBuffer.allocate(bufferCapacity)
            val bufferInfo = MediaCodec.BufferInfo()

            var videoStarted = false
            var baseTimeUs = -1L
            var videoFramesWritten = 0
            var videoDone = false
            var audioDone = muxerAudioTrack < 0
            var lastAudioPtsUs = -1L

            while (!videoDone || !audioDone) {
                val sampleTrack = extractor.sampleTrackIndex
                if (sampleTrack < 0) break

                val sampleTimeUs = extractor.sampleTime
                if (sampleTimeUs < 0L) break

                byteBuffer.clear()
                val sampleSize = extractor.readSampleData(byteBuffer, 0)
                if (sampleSize < 0) break

                val extractorFlags = extractor.sampleFlags

                if (sampleTrack == videoTrackIndex) {
                    if (videoDone) {
                        extractor.advance()
                        continue
                    }
                    if (sampleTimeUs > endUs && videoFramesWritten > 0) {
                        videoDone = true
                        extractor.advance()
                        continue
                    }
                    if (!videoStarted &&
                        (extractorFlags and MediaExtractor.SAMPLE_FLAG_SYNC) == 0 &&
                        sampleTimeUs < startUs
                    ) {
                        extractor.advance()
                        continue
                    }
                    if (!videoStarted) {
                        videoStarted = true
                        baseTimeUs = sampleTimeUs
                    }
                    val ptsUs = (sampleTimeUs - baseTimeUs).coerceAtLeast(0L)
                    bufferInfo.offset = 0
                    bufferInfo.size = sampleSize
                    bufferInfo.presentationTimeUs = ptsUs
                    bufferInfo.flags = mapExtractorFlagsToCodecFlags(extractorFlags)
                    localMuxer.writeSampleData(muxerVideoTrack, byteBuffer, bufferInfo)
                    videoFramesWritten++
                } else if (sampleTrack == audioTrackIndex && muxerAudioTrack >= 0) {
                    if (audioDone) {
                        extractor.advance()
                        continue
                    }
                    if (sampleTimeUs > endUs && videoStarted) {
                        audioDone = true
                        extractor.advance()
                        continue
                    }
                    if (videoStarted && sampleTimeUs >= baseTimeUs) {
                        val ptsUs = (sampleTimeUs - baseTimeUs).coerceAtLeast(0L)
                        if (ptsUs >= lastAudioPtsUs) {
                            bufferInfo.offset = 0
                            bufferInfo.size = sampleSize
                            bufferInfo.presentationTimeUs = ptsUs
                            bufferInfo.flags = mapExtractorFlagsToCodecFlags(extractorFlags)
                            localMuxer.writeSampleData(muxerAudioTrack, byteBuffer, bufferInfo)
                            lastAudioPtsUs = ptsUs
                        }
                    }
                }

                if (sampleTimeUs > endUs + 500_000L && videoFramesWritten > 0) {
                    break
                }
                extractor.advance()
            }

            if (videoFramesWritten <= 0) {
                throw IOException("No decodable video frames found in selected clip range")
            }

            localMuxer.stop()
            muxerStarted = false
            return if (baseTimeUs >= 0L) baseTimeUs else startUs
        } finally {
            if (muxerStarted) {
                runCatching { muxer?.stop() }
            }
            runCatching { muxer?.release() }
            runCatching { extractor.release() }
        }
    }

    private fun mapExtractorFlagsToCodecFlags(extractorFlags: Int): Int {
        var flags = 0
        if ((extractorFlags and MediaExtractor.SAMPLE_FLAG_SYNC) != 0) {
            flags = flags or MediaCodec.BUFFER_FLAG_KEY_FRAME
        }
        if ((extractorFlags and MediaExtractor.SAMPLE_FLAG_PARTIAL_FRAME) != 0) {
            flags = flags or MediaCodec.BUFFER_FLAG_PARTIAL_FRAME
        }
        return flags
    }

    private fun normalizeRotationDegrees(raw: Int): Int = when (((raw % 360) + 360) % 360) {
        90 -> 90
        180 -> 180
        270 -> 270
        else -> 0
    }
}

/** One upright frame with its long side within [maxDimension], or in full size when that is 0. */
internal fun MediaMetadataRetriever.smallFrame(timeUs: Long, option: Int, maxDimension: Int): Bitmap? = when {
    maxDimension <= 0 -> getFrameAtTime(timeUs, option)
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1 -> getScaledFrameAtTime(timeUs, option, maxDimension, maxDimension)
    else -> getFrameAtTime(timeUs, option)?.let { scaleBitmapIfNeeded(it, maxDimension) }
}

private fun scaleBitmapIfNeeded(source: Bitmap, maxDimension: Int): Bitmap {
    val maxSide = maxOf(source.width, source.height)
    if (maxSide <= maxDimension || maxSide <= 0) return source
    val scale = maxDimension.toFloat() / maxSide.toFloat()
    val targetW = (source.width * scale).toInt().coerceAtLeast(1)
    val targetH = (source.height * scale).toInt().coerceAtLeast(1)
    val scaled = Bitmap.createScaledBitmap(source, targetW, targetH, true)
    if (scaled !== source) {
        source.recycle()
    }
    return scaled
}
