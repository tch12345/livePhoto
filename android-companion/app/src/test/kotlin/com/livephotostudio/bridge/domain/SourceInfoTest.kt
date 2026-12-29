package com.livephotostudio.bridge.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SourceInfoTest {
    @Test
    fun readsThePlaceOfAVideo() {
        assertEquals(Place(35.6595, 139.7005, 40.0), parsePlace("+35.6595+139.7005+040.000/"))
        assertEquals(Place(35.6595, 139.7005, -4.5), parsePlace("+35.6595+139.7005-004.500CRSWGS_84/"))
        assertEquals(Place(-33.8568, -70.2153), parsePlace("-33.8568-070.2153/"))
        assertEquals(Place(0.0, 9.45), parsePlace("+00.0000+009.4500"))
        assertEquals(Place(-90.0, 180.0), parsePlace("-90+180/"))
    }

    @Test
    fun anUnsetOrBrokenPlaceIsUnknown() {
        for (text in listOf(
            null, "", "/", "somewhere", "+00.0000+000.0000/", "-00.0000-000.0000/", "+91.0000+010.0000/", "+10.0000+180.1000/",
            "+35.6595/", "35.6595,139.7005", "+NaN+NaN/", "+3539.57+13942.03/", "+35.6595+139.7005+", "\u0000\u0000",
        )) assertNull("$text", parsePlace(text))
    }

    @Test
    fun emptyOrDamagedNamesAreUnknown() {
        assertEquals("Google", cleanName(" Google\u0000"))
        assertEquals("小米", cleanName("小米"))
        for (text in listOf(null, "", "  ", "\u0000", "Pix\u0001el", "\uFFFD9", "x".repeat(65))) assertNull(cleanName(text))
        assertTrue(SourceInfo(make = cleanName("  ")).isEmpty)
    }

    @Test
    fun theMakerIsNamedOnce() {
        assertEquals("Google Pixel 9", SourceInfo(make = "Google", model = "Pixel 9").camera)
        assertEquals("HUAWEI P60", SourceInfo(make = "Huawei", model = "HUAWEI P60").camera)
        assertEquals("Apple", SourceInfo(make = "Apple").camera)
        assertNull(SourceInfo(Place(1.0, 2.0)).camera)
    }
}
