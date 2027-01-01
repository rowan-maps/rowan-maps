package app.rowanmaps

import android.graphics.PointF
import app.rowanmaps.core.NativeUserData
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.junit.Assert.*
import org.junit.Test

class SearchTest {
    @Test
    fun hiddenLocationChangesRankingButNotTheDisplayedDistance() {
        val view = SearchViewport(400, 900, 30, 600)
        val center = LatLng(59.93, 30.33)
        val user = LatLng(59.94, 30.33)
        assertEquals(user, view.rankFrom(center, user) { PointF(10f, 50f) })
        assertEquals(center, view.rankFrom(center, user) { PointF(200f, 640f) })
        assertEquals(center, view.rankFrom(center, user) { PointF(-2f, 450f) })
        assertEquals(center, view.rankFrom(center, null) { error("no projection without a fix") })
        assertEquals("1,1 км", displayDistance(user, center, 8))
        assertEquals("8 м", displayDistance(null, center, 8))
        assertNull(displayDistance(null, center))
    }

    @Test
    fun zoomOutExpandsAroundTheCameraRatherThanTheSheet() {
        // The map is 400 × 900, with 300 pixels covered by the sheet.
        val view = SearchViewport(400, 900, 30, 600)
        val corners = view.corners(2f)
        assertEquals(-200f, corners.minOf { it.x })
        assertEquals(600f, corners.maxOf { it.x })
        assertEquals(-390f, corners.minOf { it.y })
        assertEquals(750f, corners.maxOf { it.y })
        assertEquals(600f, view.corners(1f).maxOf { it.y })
    }

    @Test
    fun nearbyMarkersYieldToHigherRankedPlacesAtTheCurrentZoom() {
        val points = doubleArrayOf(100.0, 100.0, 120.0, 102.0, 149.0, 100.0, 149.0, 100.0)
        assertArrayEquals(booleanArrayOf(true, false, true, false), markerIcons(points, 1f))
        assertArrayEquals(booleanArrayOf(true, false, false, false), markerIcons(points, 2f))
        val zoomed = DoubleArray(points.size) { points[it] * 2 }
        assertArrayEquals(booleanArrayOf(true, true, true, false), markerIcons(zoomed, 1f))
    }

    @Test
    fun mapBudgetUsesLogicalDisplaySizeAndStaysBoundedOnTablets() {
        val bounds = LatLngBounds.from(60.0, 30.5, 59.9, 30.3)
        val phone = bounds.searchArea(400, 400, 1f)
        assertEquals(phone, bounds.searchArea(1200, 1200, 3f))
        assertEquals(8, phone.columns.toInt())
        assertEquals(8, phone.rows.toInt())
        val tablet = bounds.searchArea(3200, 2400, 1f)
        assertTrue(tablet.columns.toInt() * tablet.rows.toInt() + SEARCH_RESULT_LIMIT <= 200)
    }

    @Test
    fun namedBuildingsUseTheirOwnTitleAndCategory() {
        assertEquals("Здание", placeType("building"))
        assertEquals("Дом Бенуа", buildingTitle(mapOf("addr:housename" to "Дом Бенуа")))
        assertEquals("ЖК «Лето»", buildingTitle(mapOf("building:name" to "ЖК «Лето»")))
        assertEquals("Дом", buildingTitle(mapOf("name" to "Дом", "old_name" to "Приют")))
        assertNull(buildingTitle(mapOf("name:signed" to "yes")))
    }

    @Test
    fun historyKeepsSelectionsSeparateFromQueriesAndBookmarks() {
        NativeUserData.open(":memory:", listOf(8L)).use { store ->
            store.rememberQuery("region", "Кафе", 1)
            store.rememberPlace("region", 8, 2)
            store.rememberQuery("region", "кафе", 3)
            val rows = store.history("region")
            assertEquals(2, rows.size)
            assertEquals("кафе", rows.first().query)
            assertEquals(8L, rows.last().featureId)
            store.removeHistory(rows.first().id)
            assertEquals(listOf(rows.last()), store.history("region"))
            store.setHistoryEnabled(false)
            store.clearHistory()
            store.rememberQuery("region", "кофе", 4)
            assertTrue(store.history("region").isEmpty())
            assertEquals(listOf(8L), store.bookmarks())
        }
    }
}
