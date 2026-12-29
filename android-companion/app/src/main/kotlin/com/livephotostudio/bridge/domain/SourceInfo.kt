package com.livephotostudio.bridge.domain

/** A place in degrees, and its height in metres when it is known. */
data class Place(val latitude: Double, val longitude: Double, val altitude: Double? = null)

/** What a video says about where and with what it was filmed. Unknown stays null and is never made up. */
data class SourceInfo(val place: Place? = null, val make: String? = null, val model: String? = null) {
    val isEmpty: Boolean get() = place == null && make == null && model == null

    /** "Google Pixel 9". Many models already begin with the name of their maker. */
    val camera: String?
        get() = when {
            model == null -> make
            make == null || model.startsWith(make, ignoreCase = true) -> model
            else -> "$make $model"
        }
}

private val ISO_6709 = Regex("""([+-]\d{1,2}(?:\.\d+)?)([+-]\d{1,3}(?:\.\d+)?)([+-]\d{1,5}(?:\.\d+)?)?(?:CRS.*)?/?""")

/** Reads ISO 6709 in degrees, such as `+35.6595+139.7005+040.000/`. 0, 0 is what an unset receiver writes. */
fun parsePlace(text: String?): Place? {
    val parts = ISO_6709.matchEntire(text?.trim() ?: return null)?.groupValues ?: return null
    val latitude = parts[1].toDouble()
    val longitude = parts[2].toDouble()
    if (latitude !in -90.0..90.0 || longitude !in -180.0..180.0 || (latitude == 0.0 && longitude == 0.0)) return null
    return Place(latitude, longitude, parts[3].toDoubleOrNull())
}

/** A maker or model as it can be shown and stored, or null when it is empty or damaged. */
fun cleanName(text: String?): String? = text?.trim { it <= ' ' }
    ?.takeIf { name -> name.isNotEmpty() && name.length <= 64 && name.none { it.isISOControl() || it == '\uFFFD' } }

/** An angle as EXIF stores it, such as `35/1,39/1,342000/10000`, with N, S, E or W. */
fun exifDegrees(text: String?, direction: String?): Double? {
    val parts = text?.split(',')?.map { part ->
        val top = part.substringBefore('/').trim().toDoubleOrNull() ?: return null
        val bottom = part.substringAfter('/', "1").trim().toDoubleOrNull() ?: return null
        if (bottom == 0.0) return null
        top / bottom
    } ?: return null
    if (parts.size != 3) return null
    val degrees = parts[0] + parts[1] / 60 + parts[2] / 3600
    return when (direction?.trim()?.uppercase()) {
        "N", "E" -> degrees
        "S", "W" -> -degrees
        else -> null
    }
}
