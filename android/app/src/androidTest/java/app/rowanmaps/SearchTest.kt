package app.rowanmaps

import app.rowanmaps.core.NativeUserData
import org.junit.Assert.*
import org.junit.Test

class SearchTest {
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
