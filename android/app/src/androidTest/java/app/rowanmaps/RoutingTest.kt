package app.rowanmaps

import androidx.test.platform.app.InstrumentationRegistry
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.RoutePolicy
import app.rowanmaps.core.RouteRequest
import app.rowanmaps.core.TravelMode
import com.valhalla.valhalla.ValhallaException
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

class RoutingTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val center = Coordinates(303258900, 599358600)
    private val station = Coordinates(303608300, 599312000)
    private val island = Coordinates(303079200, 599532700)
    private val request = RouteRequest(
        listOf(center, station), TravelMode.CAR, RoutePolicy.ALLOW, RoutePolicy.ALLOW,
    )

    @Test
    fun cancelRestoresChosenRouteAndUpdatedLocation() {
        val destination = RouteStop("Вокзал", station)
        val plan = Plan(listOf(currentStop(center), destination))
        plan.selected = 1
        plan.draft = plan.stops
        plan.picking = -1
        plan.choose(RouteStop("Остановка", island))
        assertEquals(destination, plan.draft?.last())
        plan.back { error("Editor should return to preview") }
        assertEquals(1, plan.selected)
        assertEquals(2, plan.stops.size)
        plan.draft = plan.stops.reversed()
        plan.updateLocation(island)
        assertEquals(currentStop(island), plan.draft?.last())
        assertEquals(currentStop(island), plan.stops.first())
        assertEquals(0, plan.selected)
    }

    private fun withRouting(test: suspend (Routing) -> Unit): Routing {
        val region = context.loadRegion("light")
        assumeTrue("Install a debug region first", region != null)
        return checkNotNull(region).use {
            assumeTrue(it.id == "ru-saint-petersburg" && it.info.hasRouting)
            val engine = checkNotNull(it.routing)
            runBlocking { test(engine) }
            engine
        }
    }

    @Test
    fun routesOfflineAndClosesWithRegion() {
        val routing = withRouting { engine ->
            // A stop outside this graph must not be silently moved into town.
            val outside = request.copy(stops = listOf(center, Coordinates(310000000, 600000000)))
            assertThrows(ValhallaException::class.java) { runBlocking { engine.route(outside) } }
            val routes = coroutineScope {
                TravelMode.entries.map { mode -> async { engine.route(request.copy(mode = mode)) } }.awaitAll()
            }
            for (route in routes) {
                assertTrue(route.summary.distanceM in 1800u..6000u)
                assertTrue(route.summary.durationS > 0)
                assertTrue(route.legs.single().shape.size > 1)
            }
            assertTrue(routes.map { it.legs.single().shape }.distinct().size > 1)
        }
        assertThrows(IllegalStateException::class.java) { runBlocking { routing.route(request) } }
    }

    @Test
    fun keepsIntermediateStopsAndHonorsHardExclusions() {
        withRouting { engine ->
            val via = engine.route(request.copy(stops = listOf(center, station, island)))
            assertEquals(2, via.legs.size)
            assertTrue(via.legs.all { it.shape.size > 1 })
            val west = request.copy(stops = listOf(
                Coordinates(302413500, 598491200), Coordinates(302058000, 599886700),
            ))
            assertTrue(engine.route(west).summary.hasToll)
            val options = engine.choices(west)
            assertTrue(options.any { it.summary.hasToll })
            assertTrue(options.any { !it.summary.hasToll })
            assertTrue(options.size <= 3)
            assertFalse(engine.route(west.copy(tolls = RoutePolicy.FORBID)).summary.hasToll)
            val river = request.copy(mode = TravelMode.WALKING, stops = listOf(center, island))
            assertTrue(engine.route(river).summary.hasFerry)
            assertFalse(engine.route(river.copy(ferries = RoutePolicy.FORBID)).summary.hasFerry)
        }
    }
}
