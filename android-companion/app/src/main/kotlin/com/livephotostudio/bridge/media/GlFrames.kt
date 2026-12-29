package com.livephotostudio.bridge.media

import android.graphics.Bitmap
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.view.Surface
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.PanelFraming
import com.livephotostudio.bridge.domain.PixelRect
import com.livephotostudio.bridge.domain.PixelSize
import com.livephotostudio.bridge.domain.StudioCanvas
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.drawnRect
import java.io.Closeable
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.roundToInt

/** An OpenGL context for the calling thread, drawing into an encoder or, without a surface, only into textures. */
internal class GlContext(surface: Surface?) : Closeable {
    private val display: EGLDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
    private var context: EGLContext = EGL14.EGL_NO_CONTEXT
    private var target: EGLSurface = EGL14.EGL_NO_SURFACE

    /** OpenGL ES 2 cannot make smaller copies (mipmaps) of pictures of any size. */
    var hasMipmaps = false
        private set

    init {
        val version = IntArray(2)
        if (!EGL14.eglInitialize(display, version, 0, version, 1)) throw failure("eglInitialize")
        try {
            open(surface)
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    private fun open(surface: Surface?) {
        for (version in intArrayOf(3, 2)) {
            val config = config(version, surface != null) ?: continue
            val attributes = intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, version, EGL14.EGL_NONE)
            context = EGL14.eglCreateContext(display, config, EGL14.EGL_NO_CONTEXT, attributes, 0)
            if (context == EGL14.EGL_NO_CONTEXT) continue
            hasMipmaps = version == 3
            target = if (surface != null) {
                EGL14.eglCreateWindowSurface(display, config, surface, intArrayOf(EGL14.EGL_NONE), 0)
            } else {
                val size = intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE)
                EGL14.eglCreatePbufferSurface(display, config, size, 0)
            }
            if (target == EGL14.EGL_NO_SURFACE) throw failure("eglCreateSurface")
            if (!EGL14.eglMakeCurrent(display, target, target, context)) throw failure("eglMakeCurrent")
            return
        }
        throw failure("eglCreateContext")
    }

    private fun config(version: Int, forEncoder: Boolean): EGLConfig? {
        val attributes = mutableListOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE,
            if (version == 3) EGLExt.EGL_OPENGL_ES3_BIT_KHR else EGL14.EGL_OPENGL_ES2_BIT,
            EGL14.EGL_SURFACE_TYPE, if (forEncoder) EGL14.EGL_WINDOW_BIT else EGL14.EGL_PBUFFER_BIT,
        )
        if (forEncoder) attributes += listOf(EGL_RECORDABLE_ANDROID, 1)
        attributes += EGL14.EGL_NONE
        val configs = arrayOfNulls<EGLConfig>(1)
        val count = IntArray(1)
        val chosen = EGL14.eglChooseConfig(display, attributes.toIntArray(), 0, configs, 0, 1, count, 0)
        return if (chosen && count[0] > 0) configs[0] else null
    }

    /** Hands the drawn picture to the encoder. */
    fun send(timeUs: Long) {
        EGLExt.eglPresentationTimeANDROID(display, target, timeUs * 1000)
        if (!EGL14.eglSwapBuffers(display, target)) throw failure("eglSwapBuffers")
    }

    private fun failure(step: String) = IOException("$step failed (0x${EGL14.eglGetError().toString(16)})")

    override fun close() {
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        if (target != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(display, target)
        if (context != EGL14.EGL_NO_CONTEXT) EGL14.eglDestroyContext(display, context)
        // The display is shared with the user interface, so it is not terminated.
        EGL14.eglReleaseThread()
        target = EGL14.EGL_NO_SURFACE
        context = EGL14.EGL_NO_CONTEXT
    }

    private companion object {
        const val EGL_RECORDABLE_ANDROID = 0x3142
    }
}

/** A picture in graphics memory. Its first row is the top one. */
internal class GlPicture(val width: Int, val height: Int, private val mipmaps: Boolean = false) : Closeable {
    val texture: Int = IntArray(1).also { GLES20.glGenTextures(1, it, 0) }[0]
    private val frameBuffer: Int = IntArray(1).also { GLES20.glGenFramebuffers(1, it, 0) }[0]

    init {
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, texture)
        val smaller = if (mipmaps) GLES20.GL_LINEAR_MIPMAP_LINEAR else GLES20.GL_LINEAR
        GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, smaller)
        GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexImage2D(
            GLES20.GL_TEXTURE_2D, 0, GLES20.GL_RGBA, width, height, 0, GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, null,
        )
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, frameBuffer)
        GLES20.glFramebufferTexture2D(
            GLES20.GL_FRAMEBUFFER, GLES20.GL_COLOR_ATTACHMENT0, GLES20.GL_TEXTURE_2D, texture, 0,
        )
        val status = GLES20.glCheckFramebufferStatus(GLES20.GL_FRAMEBUFFER)
        if (status != GLES20.GL_FRAMEBUFFER_COMPLETE) throw IOException("No room for a $width x $height picture")
    }

    fun drawInto(clear: Boolean, draw: () -> Unit) {
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, frameBuffer)
        GLES20.glViewport(0, 0, width, height)
        if (clear) {
            GLES20.glClearColor(0f, 0f, 0f, 1f)
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
        }
        draw()
        if (mipmaps) {
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, texture)
            GLES20.glGenerateMipmap(GLES20.GL_TEXTURE_2D)
        }
    }

    fun toBitmap(): Bitmap {
        val pixels = ByteBuffer.allocateDirect(width * height * 4).order(ByteOrder.nativeOrder())
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, frameBuffer)
        GLES20.glReadPixels(0, 0, width, height, GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, pixels)
        checkGl("read picture")
        pixels.rewind()
        return Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).apply { copyPixelsFromBuffer(pixels) }
    }

    override fun close() {
        GLES20.glDeleteFramebuffers(1, intArrayOf(frameBuffer), 0)
        GLES20.glDeleteTextures(1, intArrayOf(texture), 0)
    }
}

internal fun checkGl(step: String) {
    val error = GLES20.glGetError()
    if (error != GLES20.GL_NO_ERROR) throw IOException("$step failed (0x${error.toString(16)})")
}

/** One shader that fills a rectangle. */
internal class GlProgram(fragment: String) : Closeable {
    private val program = GLES20.glCreateProgram()
    private val places = HashMap<String, Int>()

    init {
        for ((type, source) in listOf(GLES20.GL_VERTEX_SHADER to GlShaders.VERTEX, GLES20.GL_FRAGMENT_SHADER to fragment)) {
            val shader = GLES20.glCreateShader(type)
            GLES20.glShaderSource(shader, source)
            GLES20.glCompileShader(shader)
            val done = IntArray(1)
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, done, 0)
            if (done[0] == 0) throw IOException("Shader: ${GLES20.glGetShaderInfoLog(shader)}")
            GLES20.glAttachShader(program, shader)
            GLES20.glDeleteShader(shader)
        }
        GLES20.glBindAttribLocation(program, 0, "corner")
        GLES20.glLinkProgram(program)
        val done = IntArray(1)
        GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, done, 0)
        if (done[0] == 0) throw IOException("Shader: ${GLES20.glGetProgramInfoLog(program)}")
    }

    private fun place(name: String) = places.getOrPut(name) { GLES20.glGetUniformLocation(program, name) }

    fun use() = GLES20.glUseProgram(program)
    fun set(name: String, value: Int) = GLES20.glUniform1i(place(name), value)
    fun set(name: String, value: Float) = GLES20.glUniform1f(place(name), value)
    fun set(name: String, x: Float, y: Float) = GLES20.glUniform2f(place(name), x, y)
    fun set(name: String, matrix: FloatArray) = GLES20.glUniformMatrix4fv(place(name), 1, false, matrix, 0)

    fun picture(name: String, unit: Int, texture: Int, type: Int = GLES20.GL_TEXTURE_2D) {
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0 + unit)
        GLES20.glBindTexture(type, texture)
        set(name, unit)
    }

    /** Fills [rect] of a target of the given size, both in pixels with y counted downwards. */
    fun fill(rect: PixelRect, width: Int, height: Int, toScreen: Boolean = false) {
        val left = (rect.x / width * 2 - 1).toFloat()
        val right = ((rect.x + rect.width) / width * 2 - 1).toFloat()
        // Row 0 of a texture is the top of the picture. On a screen the top is at +1.
        val sign = if (toScreen) -1f else 1f
        val top = sign * (rect.y / height * 2 - 1).toFloat()
        val bottom = sign * ((rect.y + rect.height) / height * 2 - 1).toFloat()
        GLES20.glUniform4f(place("place"), left, top, right, bottom)
        GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, 0)
        GLES20.glEnableVertexAttribArray(0)
        GLES20.glVertexAttribPointer(0, 2, GLES20.GL_FLOAT, false, 0, CORNERS)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
    }

    override fun close() = GLES20.glDeleteProgram(program)

    private companion object {
        val CORNERS = ByteBuffer.allocateDirect(32).order(ByteOrder.nativeOrder()).asFloatBuffer().apply {
            put(floatArrayOf(0f, 0f, 1f, 0f, 0f, 1f, 1f, 1f))
            rewind()
        }
    }
}

/** Two neighbouring frames of a video, and how much of the second one is mixed in. */
internal class ShownFrame(val first: GlPicture, val second: GlPicture, val share: Float)

/**
 * Places frames on the Lock Screen canvas, the same way as the preview and the desktop apps. Without a changed framing
 * the picture fills a canvas in the shape of the video.
 */
internal class FrameComposer(
    private val edit: ClipEdit,
    private val videos: List<StudioVideoInfo>,
    size: PixelSize,
) : Closeable {
    private val mixer = GlProgram(GlShaders.MIX)
    private val blur = GlProgram(GlShaders.BLUR)
    val canvas = GlPicture(size.width, size.height)
    private val panels = if (edit.usesCanvas) edit.panelRects() else listOf(whole(canvas))

    /** The whole video at 100%, behind a smaller one. */
    private val backdropRect: PixelRect? = videos.first().let { video ->
        val front = edit.drawn(0, video)
        val covers = front.x <= 0.5 && front.y <= 0.5 &&
            front.x + front.width >= StudioCanvas.WIDTH - 0.5 && front.y + front.height >= StudioCanvas.HEIGHT - 0.5
        if (!edit.usesCanvas || edit.isCollage || covers || !edit.blurredBackground) {
            null
        } else {
            drawnRect(
                video.displayWidth.toDouble(), video.displayHeight.toDouble(),
                StudioCanvas.WIDTH.toDouble(), StudioCanvas.HEIGHT.toDouble(), PanelFraming(), staysInside = false,
            )
        }
    }
    private val small: List<GlPicture> = backdropRect?.let { rect ->
        List(2) {
            GlPicture((rect.width / BLUR_STEP).roundToInt().coerceAtLeast(1), (rect.height / BLUR_STEP).roundToInt().coerceAtLeast(1))
        }
    }.orEmpty()

    /** Draws one frame of each video into [canvas]. */
    fun compose(frames: List<ShownFrame>) {
        backdropRect?.let { blurInto(small, frames[0]) }
        canvas.drawInto(clear = true) {
            GLES20.glEnable(GLES20.GL_SCISSOR_TEST)
            panels.forEachIndexed { index, panel ->
                GLES20.glScissor(panel.x.toInt(), panel.y.toInt(), panel.width.toInt(), panel.height.toInt())
                backdropRect?.let { mix(ShownFrame(small[0], small[0], 0f), it, canvas, BACKDROP_LIGHT) }
                val drawn = if (edit.usesCanvas) edit.drawn(index, videos[index]) else panel
                mix(frames[index], drawn.copy(x = panel.x + drawn.x, y = panel.y + drawn.y), canvas, 1f)
            }
            GLES20.glDisable(GLES20.GL_SCISSOR_TEST)
        }
        checkGl("draw picture")
    }

    /** Copies [canvas] to the encoder. */
    fun toScreen() {
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, 0)
        GLES20.glViewport(0, 0, canvas.width, canvas.height)
        mix(ShownFrame(canvas, canvas, 0f), whole(canvas), canvas, 1f, toScreen = true)
    }

    private fun blurInto(small: List<GlPicture>, frame: ShownFrame) {
        small[0].drawInto(clear = false) { mix(frame, whole(small[0]), small[0], 1f) }
        for ((from, to, across) in listOf(Triple(small[0], small[1], true), Triple(small[1], small[0], false))) {
            to.drawInto(clear = false) {
                blur.use()
                blur.picture("first", 0, from.texture)
                blur.set("pixel", if (across) 1f / from.width else 0f, if (across) 0f else 1f / from.height)
                blur.fill(whole(to), to.width, to.height)
            }
        }
    }

    private fun mix(frame: ShownFrame, rect: PixelRect, target: GlPicture, light: Float, toScreen: Boolean = false) {
        mixer.use()
        mixer.picture("first", 0, frame.first.texture)
        mixer.picture("second", 1, frame.second.texture)
        mixer.set("share", frame.share)
        mixer.set("light", light)
        mixer.fill(rect, target.width, target.height, toScreen)
    }

    override fun close() {
        small.forEach { it.close() }
        canvas.close()
        mixer.close()
        blur.close()
    }

    companion object {
        private const val BLUR_STEP = 8.0

        /** Minus 0.6 stops of light, as on the desktop. */
        const val BACKDROP_LIGHT = 0.828f

        fun whole(picture: GlPicture) = PixelRect(0.0, 0.0, picture.width.toDouble(), picture.height.toDouble())
    }
}

internal object GlShaders {
    const val VERTEX = """
        attribute vec2 corner;
        uniform vec4 place;
        varying vec2 at;
        void main() {
            at = corner;
            gl_Position = vec4(mix(place.xy, place.zw, corner), 0.0, 1.0);
        }
    """

    const val MIX = """
        precision highp float;
        varying vec2 at;
        uniform sampler2D first;
        uniform sampler2D second;
        uniform float share;
        uniform float light;
        void main() {
            vec3 a = texture2D(first, at, -0.5).rgb;
            vec3 b = texture2D(second, at, -0.5).rgb;
            gl_FragColor = vec4(mix(a, b, share) * light, 1.0);
        }
    """

    /** Gaussian blur of 5 % of the screen width, on a picture made 8 times smaller. */
    const val BLUR = """
        precision highp float;
        varying vec2 at;
        uniform sampler2D first;
        uniform vec2 pixel;
        void main() {
            vec3 sum = vec3(0.0);
            float total = 0.0;
            for (int i = -16; i <= 16; i++) {
                float away = float(i);
                float weight = exp(-away * away / (2.0 * 5.525 * 5.525));
                sum += texture2D(first, at + pixel * away).rgb * weight;
                total += weight;
            }
            gl_FragColor = vec4(sum / total, 1.0);
        }
    """

    /** Turns a decoded frame upright. `transfer`: 0 ordinary video, 1 HLG, 2 PQ (made fit for an ordinary screen). */
    const val DECODED = """
        #extension GL_OES_EGL_image_external : require
        precision highp float;
        varying vec2 at;
        uniform samplerExternalOES picture;
        uniform mat4 stored;
        uniform mat4 upright;
        uniform int transfer;

        vec3 hlg(vec3 v) {
            vec3 low = v * v / 3.0;
            vec3 high = (exp((v - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
            vec3 scene = mix(low, high, step(0.5, v));
            float y = dot(scene, vec3(0.2627, 0.6780, 0.0593));
            return scene * pow(max(y, 0.0001), 0.2);
        }

        vec3 pq(vec3 v) {
            vec3 p = pow(v, vec3(1.0 / 78.84375));
            vec3 n = max(p - 0.8359375, 0.0) / (18.8515625 - 18.6875 * p);
            return pow(n, vec3(1.0 / 0.1593017578125)) * 10000.0 / 205.0;
        }

        void main() {
            vec4 place = stored * (upright * vec4(at, 0.0, 1.0));
            vec3 color = texture2D(picture, place.xy).rgb;
            if (transfer != 0) {
                vec3 light = transfer == 1 ? hlg(color) : pq(color);
                light = mat3(1.6605, -0.1246, -0.0182, -0.5876, 1.1329, -0.1006, -0.0728, -0.0083, 1.1187) * light;
                light = max(light, 0.0);
                // The curves of macOS, measured on 16 grey steps. The Windows app has the same ones (to_sdr).
                vec3 soft = mix(light, 1.0 - 0.6 * exp((0.4 - light) / 0.6), step(0.4, light));
                color = transfer == 1 ? pow(min(light, 1.0), vec3(0.402)) : pow(soft, vec3(0.51));
            }
            gl_FragColor = vec4(color, 1.0);
        }
    """

    const val DECODED_TARGET = GLES11Ext.GL_TEXTURE_EXTERNAL_OES
}
