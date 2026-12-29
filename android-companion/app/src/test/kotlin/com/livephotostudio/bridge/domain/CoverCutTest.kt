package com.livephotostudio.bridge.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoverCutTest {
    private val tall = PixelSize(1080, 1920)

    @Test
    fun cutsTheShapeOfTheVideoFromTheCentre() {
        assertEquals(CoverCut(PixelSize(3000, 1600), 1050, 0, 900, 1600), CoverCut.of(PixelSize(3000, 1600), tall))
        assertEquals(CoverCut(PixelSize(900, 3000), 0, 700, 900, 1600), CoverCut.of(PixelSize(900, 3000), tall))
        assertEquals(CoverCut(tall, 0, 0, 1080, 1920), CoverCut.of(tall, tall))
    }

    @Test
    fun aHugePictureIsMadeSmaller_andTheCutStaysInside() {
        val cut = CoverCut.of(PixelSize(16320, 12240), tall)
        assertEquals(4032, cut.height)
        assertEquals(2268, cut.width)
        for (width in 1..60) for (height in listOf(1, 7, 59, 5000)) {
            val one = CoverCut.of(PixelSize(width, height), PixelSize(1920, 1081), 40)
            assertTrue("$one", one.x >= 0 && one.y >= 0 && one.width >= 1 && one.height >= 1)
            assertTrue("$one", one.x + one.width <= one.scaled.width && one.y + one.height <= one.scaled.height)
        }
    }

    @Test
    fun readsAnglesFromExif() {
        assertEquals(35.659500, exifDegrees("35/1,39/1,342000/10000", "N")!!, 1e-9)
        assertEquals(-0.5, exifDegrees("0/1,30/1,0/1", "W")!!, 1e-9)
        assertNull(exifDegrees("35/0,39/1,0/1", "N"))
        assertNull(exifDegrees("35/1,39/1,0/1", null))
        assertNull(exifDegrees(null, "N"))
    }
}
