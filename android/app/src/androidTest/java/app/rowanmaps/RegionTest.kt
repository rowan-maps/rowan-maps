package app.rowanmaps

import androidx.test.platform.app.InstrumentationRegistry
import app.rowanmaps.core.NativeRegion
import app.rowanmaps.core.NativeUserData
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.SearchArea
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
    fun categoryOnStreetShowsBuildingAddressWithoutChangingTags() = runBlocking {
        val installed = context.loadRegion("light")
        assumeTrue(installed?.id == "ru-saint-petersburg")
        checkNotNull(installed).use { region ->
            val center = Coordinates(303258949, 599358633)
            val cafes = region.search("кафе на Невском", center, 200)
            assertTrue(cafes.all { it.address == null })
            val rene = cafes.single { it.featureId == 3727277048L }
            val feature = checkNotNull(region.lookup(rene.featureId))
            assertEquals("Невский проспект, 28", feature.card.buildingAddress)
            assertEquals(null, feature.card.address)
            assertTrue("addr:street" !in feature.tags)
            assertTrue(cafes.indexOf(rene) > 0)
            val explicit = checkNotNull(region.lookup(cafes.first().featureId))
            assertTrue(explicit.card.address?.startsWith("Невский проспект") == true)
            assertEquals(null, explicit.card.buildingAddress)
        }
    }

    @Test
    fun addressesShareTheListAndRespectMapBounds() = runBlocking {
        val installed = context.loadRegion("light")
        assumeTrue(installed?.id == "ru-saint-petersburg")
        checkNotNull(installed).use { region ->
            val center = Coordinates(303331054, 599348194)
            val mixed = region.search("невский", center, 30)
            assertEquals("Невский проспект", mixed.first().address?.street)
            assertTrue(mixed.any { it.address == null && it.category == "subway_station" })
            val houses = region.search("пискаревский 2", center, 30)
            assertEquals(setOf("2 к2 литЩ", "2 к3"), houses.take(2).map { it.address?.number }.toSet())
            val target = houses.last { it.address != null }
            val area = SearchArea(target.position, target.position, 0u, 0u)
            assertEquals(target.featureId, region.search("пискаревский 2", center, 1, null, area).single().featureId)
            val singer = region.search("невский 28", center, 30)
            assertEquals(1, singer.count { it.featureId == 409221797L })
            assertEquals("28", singer.first().address?.number)
            assertTrue(region.search("кофе", center, 30).all { it.address == null })
        }
    }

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
    fun personalizationFollowsBookmarksAndTheSwitchWithoutReopeningTheMap() = runBlocking {
        val region = context.loadRegion("light")
        assumeTrue("Install the Petersburg map first", region != null)
        checkNotNull(region).use {
            assumeTrue(region.id == "ru-saint-petersburg")
            val center = Coordinates(303331054, 599348194)
            NativeUserData.open(":memory:", emptyList()).use { store ->
                val baseline = region.search("ozon", center, 5, user = null)
                assertTrue(baseline.size >= 2)
                val favorite = baseline[1]
                val area = SearchArea(favorite.position, favorite.position, 0u, 0u)
                val local = region.search("ozon", center, 1, user = null, area = area)
                assertEquals(favorite.featureId, local.single().featureId)
                store.setBookmark(favorite.featureId, true)
                val first = region.search("ozon", center, 5, store).first()
                assertEquals(favorite.featureId, first.featureId)
                assertEquals(favorite.distanceM, first.distanceM)
                store.setPersonalizationEnabled(false)
                assertEquals(baseline, region.search("ozon", center, 5, store))
                store.setPersonalizationEnabled(true)
                assertEquals(favorite.featureId, region.search("ozon", center, 1, store).first().featureId)
                store.setBookmark(favorite.featureId, false)
                assertEquals(baseline, region.search("ozon", center, 5, store))
            }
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
