package com.livephotostudio.bridge.data

import java.io.File
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ExportJournalTest {
    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun anExportThatNeverEndedIsReportedOnceAndItsFilesAreRemoved() = runBlocking {
        var seen: ExportJournal.Note? = null
        val clip = File(folder.newFolder("studio-staging"), "studio-clip-1.mp4").apply { writeText("half") }
        val half = folder.newFile("studio-motion-1.jpg")
        val other = folder.newFile("settings.txt")
        val journal = ExportJournal(folder.root) { 250 }
        journal.during(this) {
            // The app is closed here, and a new one starts.
            seen = ExportJournal(folder.root) { 0 }.collectAfterLaunch()
        }
        assertEquals(ExportJournal.Note(0, 250), seen)
        assertFalse(clip.exists() || half.exists())
        assertTrue(other.exists())
        assertNull(journal.collectAfterLaunch())
    }

    @Test
    fun aFinishedOrFailedExportLeavesNoNote() = runBlocking {
        val journal = ExportJournal(folder.root) { 250 }
        journal.during(this) { journal.reached(0.5f) }
        assertNull(journal.collectAfterLaunch())
        runCatching { journal.during(this) { throw IOException("full") } }
        assertNull(journal.collectAfterLaunch())
    }
}
