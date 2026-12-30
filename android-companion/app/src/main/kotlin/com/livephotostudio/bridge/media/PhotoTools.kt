package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import com.livephotostudio.bridge.codec.GifTiming
import com.livephotostudio.bridge.codec.GifWriter
import com.livephotostudio.bridge.codec.PhotoExif
import com.livephotostudio.bridge.codec.photoDates
import com.livephotostudio.bridge.data.RecentHistoryStore
import com.livephotostudio.bridge.domain.CoverCut
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.PhotoCheck
import com.livephotostudio.bridge.domain.PixelSize
import com.livephotostudio.bridge.domain.Place
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.SourceInfo
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.checkFinishedPhoto
import com.livephotostudio.bridge.domain.exifDegrees
import com.livephotostudio.core.isPlainMp4
import com.livephotostudio.core.setPhotoDates
import com.livephotostudio.core.splitMotionPhoto
import com.livephotostudio.core.writeMotionPhoto
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext

/**
 * What can be done with a finished moving photo: take it apart, or give it another cover. The photo is only read, and
 * everything is saved as new files. A failure or a cancelled job leaves nothing behind.
 */
internal class PhotoTools(
    private val context: Context,
    private val repository: MediaRepository,
    private val historyStore: RecentHistoryStore,
) {
    /** The still photo without its marks of a moving one, the video, and its main frame in µs, -1 when the photo does not say it. */
    private class Parts(val photo: File, val movie: File, val coverUs: Long, val video: StudioVideoInfo, val folder: File)

    /** Splits the photo into a folder of its own, which is deleted afterwards. */
    private suspend fun <T> taking(address: String, use: suspend CoroutineScope.(Parts) -> T): T = withContext(Dispatchers.Default) {
        val folder = File(context.cacheDir, "photo-tools/${UUID.randomUUID()}").apply { mkdirs() }
        var copy: File? = null
        try {
            val whole = repository.copyToTempFile(address, "tools_").also { copy = it }
            val (photo, movie) = File(folder, "photo.jpg") to File(folder, "video.mp4")
            val found = splitMotionPhoto(whole.path, photo.path, movie.path)
            whole.delete()
            use(Parts(photo, movie, found.presentationTimestampUs, VideoMotionPhotoCreator.probeVideo(context, Uri.fromFile(movie)), folder))
        } finally {
            copy?.delete()
            folder.deleteRecursively()
        }
    }

    /** Saves files with [write]. If it fails, those it saved before are deleted again. */
    private suspend fun savingAll(write: suspend (MutableList<SavedMedia>) -> Unit): List<SavedMedia> {
        val saved = ArrayList<SavedMedia>()
        try {
            write(saved)
        } catch (e: Exception) {
            withContext(NonCancellable) { saved.forEach { runCatching { repository.deleteSaved(it.uriString) } } }
            throw e
        }
        return saved
    }

    /** A saved file is always in the list, even when the job is cancelled at that moment. */
    private suspend fun MutableList<SavedMedia>.save(file: File, name: String, mimeType: String) = withContext(NonCancellable) {
        add(repository.saveNewFile(file, name, mimeType))
    }

    suspend fun saveGif(item: RecentHistoryItem, address: String, onProgress: (Float) -> Unit): List<SavedMedia> = taking(address) { parts ->
        val stored = storedTimes(parts.video)
        val chosen = GifTiming.places(stored.map { it / 1e6 }).map { stored[it] }
        val delays = GifTiming.delays(chosen.map { it / 1e6 }, parts.video.durationMs / 1000.0)
        val file = File(parts.folder, "moving.gif")
        var writer: GifWriter? = null
        val stream = file.outputStream().buffered()
        try {
            PictureReader.read(
                context, parts.video, chosen, GifTiming.LONGEST_SIDE, mustBeComplete = true, checkpoint = { ensureActive() },
            ) { place, picture ->
                val pixels = IntArray(picture.width * picture.height)
                picture.getPixels(pixels, 0, picture.width, 0, 0, picture.width, picture.height)
                val open = writer ?: GifWriter(stream, picture.width, picture.height).also { writer = it }
                picture.recycle()
                open.add(pixels, delays[place])
                onProgress((place + 1f) / chosen.size)
            }
            writer?.close()
        } finally {
            stream.close()
        }
        savingAll { it.save(file, "${stem(item)}.gif", "image/gif") }
    }

    /** Every frame at its full size, as `frame_001.jpg`, … in a folder of their own. */
    suspend fun saveFrames(item: RecentHistoryItem, address: String, onProgress: (Float) -> Unit): List<SavedMedia> = taking(address) { parts ->
        val stored = storedTimes(parts.video)
        val folder = "${stem(item)}_${SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())}"
        savingAll { saved ->
            PictureReader.read(
                context, parts.video, stored, PictureReader.LARGEST_SIDE, mustBeComplete = true, checkpoint = { ensureActive() },
            ) { place, picture ->
                val file = File(parts.folder, "frame.jpg").apply { writeBytes(jpeg(picture)) }
                // Drawing must stay on this thread, so it waits here for the file.
                saved += runBlocking {
                    repository.saveNewFile(file, String.format(Locale.US, "frame_%03d.jpg", place + 1), "image/jpeg", folder)
                }
                onProgress((place + 1f) / stored.size)
            }
        }
    }

    /** The photo without its marks of a moving one, dated today, and the unchanged video. */
    suspend fun saveFiles(item: RecentHistoryItem, address: String): List<SavedMedia> = taking(address) { parts ->
        setPhotoDates(parts.photo.path, photoDates())
        val isQuickTime = !isPlainMp4(parts.movie.path)
        savingAll {
            it.save(parts.photo, "${stem(item)}.jpg", "image/jpeg")
            it.save(
                parts.movie, stem(item) + if (isQuickTime) ".mov" else ".mp4",
                if (isQuickTime) "video/quicktime" else "video/mp4",
            )
        }
    }

    /** The new cover exactly as it will be cut, but small. */
    suspend fun previewCover(address: String, picture: String): Bitmap = taking(address) { parts ->
        cutPicture(Uri.parse(picture), parts.video, longestSide = 1200)
    }

    /** Makes a copy with another cover. The video is copied unchanged, and the place and camera are kept. */
    suspend fun saveWithCover(item: RecentHistoryItem, address: String, picture: String) = taking(address) { parts ->
        val cover = cutPicture(Uri.parse(picture), parts.video, CoverCut.LONGEST_SIDE)
        val coverFile = File(parts.folder, "cover.jpg").apply { writeBytes(PhotoExif.adding(sourceInfo(parts.photo), jpeg(cover))) }
        val file = File(parts.folder, "copy.jpg")
        val made = writeMotionPhoto(
            coverFile.path, parts.movie.path, if (parts.coverUs < 0) -1.0 else parts.coverUs / 1e6, null, file.path,
        )
        // Read back: the video must be the same bytes, at the same main frame.
        val found = File(parts.folder, "found.mp4")
        splitMotionPhoto(file.path, null, found.path)
        if (!holdSameBytes(found, parts.movie) || made.presentationTimestampUs != parts.coverUs) {
            throw IOException("The copy does not hold the same video")
        }
        val check = check(context, parts.video, parts.coverUs) { ensureActive() }
        ensureActive()
        // From here on the photo and its entry in the history belong together.
        withContext(NonCancellable) {
            VideoMotionPhotoCreator.savePhoto(
                MadePhoto(
                    file = file,
                    sourceName = item.filename,
                    width = parts.video.displayWidth,
                    height = parts.video.displayHeight,
                    durationMs = parts.video.durationMs,
                    videoBytes = made.videoSize.toLong(),
                    keyframeOffsetMs = check.plan.keyframeOffsetMs,
                    score = check.report.score,
                    verdict = check.report.verdict,
                    isEncoded = false,
                ),
                repository, historyStore,
            )
        }
    }

    private fun holdSameBytes(one: File, other: File): Boolean {
        if (one.length() != other.length()) return false
        one.inputStream().buffered().use { first ->
            other.inputStream().buffered().use { second ->
                while (true) {
                    val byte = first.read()
                    if (byte != second.read()) return false
                    if (byte < 0) return true
                }
            }
        }
    }

    private fun storedTimes(video: StudioVideoInfo) = frameTimesUs(context, Uri.parse(video.uriString), 0L, video.durationMs * 1000L)

    /** `MVIMG_` tells some galleries that a photo moves, so it is left out. */
    private fun stem(item: RecentHistoryItem) = item.filename.substringBeforeLast('.').removePrefix("MVIMG_").ifBlank { "LivePhoto" }

    private fun jpeg(picture: Bitmap): ByteArray {
        // A second picture for brightness behind the first one would come between the photo and its video.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) picture.gainmap = null
        val out = ByteArrayOutputStream(512 * 1024)
        val isDone = picture.compress(Bitmap.CompressFormat.JPEG, 95, out)
        picture.recycle()
        if (!isDone) throw IOException("Could not write a picture")
        return out.toByteArray()
    }

    private fun cutPicture(picture: Uri, video: StudioVideoInfo, longestSide: Int): Bitmap {
        val shape = PixelSize(video.displayWidth, video.displayHeight)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, picture)) { decoder, info, _ ->
                val cut = CoverCut.of(PixelSize(info.size.width, info.size.height), shape, longestSide)
                decoder.setTargetSize(cut.scaled.width, cut.scaled.height)
                decoder.crop = android.graphics.Rect(cut.x, cut.y, cut.x + cut.width, cut.y + cut.height)
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                // The colours of the video.
                decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
            }
        }
        fun <T> open(use: (java.io.InputStream) -> T): T =
            (context.contentResolver.openInputStream(picture) ?: throw IOException("Could not open the picture")).use(use)
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        open { BitmapFactory.decodeStream(it, null, options) }
        // Twice the wanted size is enough to be made smaller well.
        val largest = maxOf(options.outWidth, options.outHeight)
        while (largest / (options.inSampleSize.coerceAtLeast(1) * 2) >= longestSide * 2) {
            options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
        }
        options.inJustDecodeBounds = false
        options.inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
        val stored = open { BitmapFactory.decodeStream(it, null, options) } ?: throw IOException("Could not read the picture")
        val matrix = Matrix()
        when (open { ExifInterface(it).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }) {
            2 -> matrix.postScale(-1f, 1f)
            3 -> matrix.postRotate(180f)
            4 -> matrix.postScale(1f, -1f)
            5 -> matrix.apply { postRotate(90f); postScale(-1f, 1f) }
            6 -> matrix.postRotate(90f)
            7 -> matrix.apply { postRotate(270f); postScale(-1f, 1f) }
            8 -> matrix.postRotate(270f)
        }
        val upright = Bitmap.createBitmap(stored, 0, 0, stored.width, stored.height, matrix, true)
        val cut = CoverCut.of(PixelSize(upright.width, upright.height), shape, longestSide)
        val scaled = Bitmap.createScaledBitmap(upright, cut.scaled.width, cut.scaled.height, true)
        return Bitmap.createBitmap(scaled, cut.x, cut.y, cut.width, cut.height)
    }

    /** The place and camera in the EXIF data of a photo. */
    private fun sourceInfo(photo: File): SourceInfo = runCatching {
        val exif = ExifInterface(photo.path)
        val latitude = exifDegrees(exif.getAttribute(ExifInterface.TAG_GPS_LATITUDE), exif.getAttribute(ExifInterface.TAG_GPS_LATITUDE_REF))
        val longitude = exifDegrees(exif.getAttribute(ExifInterface.TAG_GPS_LONGITUDE), exif.getAttribute(ExifInterface.TAG_GPS_LONGITUDE_REF))
        SourceInfo(
            if (latitude != null && longitude != null) {
                Place(latitude, longitude, exif.getAltitude(Double.NaN).takeIf { it.isFinite() })
            } else {
                null
            },
            exif.getAttribute(ExifInterface.TAG_MAKE)?.trim()?.ifEmpty { null },
            exif.getAttribute(ExifInterface.TAG_MODEL)?.trim()?.ifEmpty { null },
        )
    }.getOrDefault(SourceInfo())

    companion object {
        /** Judges the video of a finished photo as the iPhone would see it. Blocks. */
        fun check(context: Context, video: StudioVideoInfo, coverUs: Long, checkpoint: () -> Unit): PhotoCheck {
            val motion = try {
                MotionMeter.measure(context, Uri.parse(video.uriString), 0L, video.durationMs * 1000L, checkpoint).motion
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                null // judged by the other checks
            }
            return checkFinishedPhoto(video, coverUs, motion)
        }
    }
}
