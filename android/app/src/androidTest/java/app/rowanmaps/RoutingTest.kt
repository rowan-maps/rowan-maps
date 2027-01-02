package app.rowanmaps

import androidx.test.platform.app.InstrumentationRegistry
import com.valhalla.valhalla.ValhallaException
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

class RoutingTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun routesOfflineAndClosesWithRegion() {
        val region = context.loadRegion("light")
        assumeTrue("Install a debug region first", region != null)
        val routing = checkNotNull(region).use {
            assumeTrue(it.id == "ru-saint-petersburg" && it.info.hasRouting)
            val engine = checkNotNull(it.routing)
            // A rejected request must not poison the actor for subsequent calls.
            assertThrows(ValhallaException::class.java) { runBlocking { engine.route("{}") } }
            val routes = runBlocking {
                listOf("auto", "bicycle", "pedestrian").map { mode ->
                    async {
                        val request = """{"locations":[{"lat":59.93586,"lon":30.32589},
                            {"lat":59.93120,"lon":30.36083}],"costing":"$mode","language":"ru-RU"}"""
                        val trip = JSONObject(engine.route(request)).getJSONObject("trip")
                        assertEquals(0, trip.getInt("status"))
                        val summary = trip.getJSONObject("summary")
                        assertTrue(summary.getDouble("length") in 1.8..6.0)
                        assertTrue(summary.getDouble("time") > 0)
                        trip.getJSONArray("legs").getJSONObject(0).getString("shape")
                    }
                }.awaitAll()
            }
            assertTrue(routes.all { shape -> shape.isNotEmpty() })
            assertTrue(routes.distinct().size > 1)
            engine
        }
        assertThrows(IllegalStateException::class.java) { runBlocking { routing.route("{}") } }
    }
}
