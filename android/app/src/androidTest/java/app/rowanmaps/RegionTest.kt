package app.rowanmaps

import androidx.test.platform.app.InstrumentationRegistry
import app.rowanmaps.core.NativeRegion
import app.rowanmaps.core.RegionException
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.assertThrows
import org.junit.Assume.assumeTrue
import org.junit.Test

class RegionTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun missingRegionIsReportedAsAnOpenError() {
        assertThrows(RegionException.Open::class.java) {
            NativeRegion.open(File(context.cacheDir, "absent-region").path)
        }
    }

    @Test
    fun installedRegionRejectsInvalidIds() {
        val root = File(context.noBackupFilesDir, "regions")
        val pointer = File(root, "current")
        assumeTrue("Install a debug region first", pointer.isFile)
        val directory = File(root, pointer.readText().trim())
        NativeRegion.open(directory.path).use { reader ->
            assertThrows(RegionException.InvalidId::class.java) { reader.lookup(7) }
            assertTrue(reader.info().regionId.isNotBlank())
        }
    }

    @Test
    fun readsInstalledFeature() = runBlocking {
        val args = InstrumentationRegistry.getArguments()
        assumeTrue("Pass -e featureId with a packed Rowan ID", args.containsKey("featureId"))
        val id = checkNotNull(args.getString("featureId")).toLong()
        checkNotNull(context.loadRegion("light")).use { region ->
            val feature = checkNotNull(region.lookup(id))
            assertEquals(id, feature.featureId)
            assertEquals(id shr 2, feature.osmId)
            args.getString("name")?.let { assertEquals(it, feature.tags["name"]) }
            args.getString("category")?.let { assertEquals(it, feature.place?.categories?.first()) }
            Unit
        }
    }
}
