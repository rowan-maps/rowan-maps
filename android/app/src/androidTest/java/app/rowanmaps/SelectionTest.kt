package app.rowanmaps

import app.rowanmaps.core.ElementType
import org.junit.Assert.assertEquals
import org.junit.Test
import org.maplibre.android.geometry.LatLng

class SelectionTest {
    private val tap = LatLng(59.93, 30.33)
    private val cafe = Hit(40_000_000_005, "places", Shape.POINT, tap, null)
    private val building = Hit(10_000_000_001, "buildings", Shape.AREA, tap, ElementType.WAY)
    private val street = Hit(10_000_000_002, "streets", Shape.LINE, tap, ElementType.WAY)
    private val park = Hit(building.tileId, "land", Shape.AREA, tap, ElementType.RELATION)

    @Test
    fun tapPicksOneObjectEvenWhenSeveralOverlap() {
        assertEquals(listOf(cafe), orderedHits(listOf(park, building, cafe)))
        assertEquals(listOf(building), orderedHits(listOf(park, building)))
        assertEquals(listOf(street), orderedHits(listOf(park, street)))
        assertEquals(listOf(park), orderedHits(listOf(park)))
    }

    @Test
    fun longPressKeepsOverlappingObjectsAndCollapsesRepeatedGeometry() {
        val hits = listOf(park, street, building, cafe, street.copy(source = "street_labels"), street)
        assertEquals(listOf(cafe, building, street, park), orderedHits(hits, inspectAll = true))
    }

    @Test
    fun tapOnBackgroundDismissesButLongPressCanStillInspectIt() {
        assertEquals(emptyList<Hit>(), orderedHits(listOf(park), hasSelection = true))
        assertEquals(listOf(park), orderedHits(listOf(park), inspectAll = true, hasSelection = true))
        assertEquals(listOf(building), orderedHits(listOf(park, building), hasSelection = true))
    }
}
