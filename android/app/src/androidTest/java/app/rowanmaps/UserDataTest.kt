package app.rowanmaps

import android.content.Context
import androidx.test.platform.app.InstrumentationRegistry
import app.rowanmaps.core.UserAction
import java.io.File
import org.junit.Assert.*
import org.junit.Test

class UserDataTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun migrationSurvivesInterruptedCleanupAndClearingNeverDeletesBookmarks() {
        val file = File.createTempFile("user-test", ".sqlite", context.cacheDir)
        val legacy = context.getSharedPreferences(file.name, Context.MODE_PRIVATE)
        val id = 40_000_000_005L
        try {
            legacy.edit().putBoolean("$id", true).putBoolean("8", false).commit()
            openUserData(file, legacy).use { store ->
                assertEquals(listOf(id), store.bookmarks())
                assertTrue(legacy.all.isEmpty())
                store.setBookmark(id, false)
                store.setBookmark(8, true)
                store.record(8, UserAction.VIEW, 100)
                store.record(8, UserAction.CONTACT, 101)
                assertEquals(2.0, store.familiarity(8, 102), 0.001)
                store.setPersonalizationEnabled(false)
            }
            // Simulate process death after the database commit but before cleanup.
            legacy.edit().putBoolean("$id", true).commit()
            openUserData(file, legacy).use { store ->
                assertFalse(store.personalizationEnabled())
                store.clearStatistics()
                store.setPersonalizationEnabled(true)
                assertEquals(0.0, store.familiarity(8, 102), 0.0)
                assertEquals(listOf(8L), store.bookmarks())
            }
        } finally {
            context.deleteSharedPreferences(file.name)
            file.delete()
        }
    }

    @Test
    fun failedOpenLeavesPreferencesForRetry() {
        val legacy = context.getSharedPreferences("failed-import", Context.MODE_PRIVATE)
        try {
            legacy.edit().putBoolean("8", true).commit()
            assertThrows(app.rowanmaps.core.UserDataException.Storage::class.java) {
                openUserData(context.cacheDir, legacy)
            }
            assertTrue(legacy.getBoolean("8", false))
        } finally {
            context.deleteSharedPreferences("failed-import")
        }
    }
}
