package app.rowanmaps

import app.rowanmaps.core.ElementType
import org.junit.Assert.assertEquals
import org.junit.Test
import org.maplibre.android.geometry.LatLng

class SelectionTest {
    @Test
    fun prioritizeVisiblePlacesAndCollapseRepeatedGeometry() {
        val tap = LatLng(59.93, 30.33)
        val cafe = Hit(40_000_000_005, "places", Shape.POINT, tap, null)
        val building = Hit(10_000_000_001, "buildings", Shape.AREA, tap, ElementType.WAY)
        val street = Hit(10_000_000_002, "streets", Shape.LINE, tap, ElementType.WAY)
        val park = Hit(building.tileId, "land", Shape.AREA, tap, ElementType.RELATION)
        val hits = listOf(park, street, building, cafe, street.copy(source = "street_labels"), street)
        assertEquals(listOf(cafe, building, street, park), orderedHits(hits))
    }
}
