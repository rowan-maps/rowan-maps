package app.rowanmaps

import androidx.test.platform.app.InstrumentationRegistry
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.NativeNavigation
import app.rowanmaps.core.ManeuverKind
import app.rowanmaps.core.NavigationStatus
import app.rowanmaps.core.NavigationProgress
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
import org.maplibre.geojson.Point

class RoutingTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val center = Coordinates(303258900, 599358600)
    private val station = Coordinates(303608300, 599312000)
    private val island = Coordinates(303079200, 599532700)
    private val request = RouteRequest(
        listOf(center, station), TravelMode.CAR, RoutePolicy.ALLOW, RoutePolicy.ALLOW,
    )

    @Test
    fun navigationOnlyDrawsTheRemainingLegsFromTheMatchedPoint() {
        fun point(lon: Double) = Point.fromLngLat(lon, 60.0)
        val legs = listOf(listOf(point(30.0), point(30.01)), listOf(point(30.02), point(30.04)))
        val progress = NavigationProgress(NavigationStatus.TRACKING, 1u, 0u, 0.25, 0u, 0.0, 0.0, 0.0)
        val ahead = remainingRoute(legs, progress)
        assertEquals(30.025, ahead.single().first().longitude(), 1e-8)
        assertEquals(legs.last().last(), ahead.single().last())
        assertTrue(remainingRoute(legs, progress.copy(segmentFraction = 1.0)).isEmpty())
        assertEquals(legs, remainingRoute(legs, progress.copy(legIndex = 0u, segmentFraction = 0.0)))
    }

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
    fun nearbyTurnsAdvanceWithoutCrossingARequiredStop() {
        val turns = listOf(
            Maneuver(0, 1, 200.0, ManeuverKind.RIGHT, "Потёмкинская улица"),
            Maneuver(0, 2, 337.0, ManeuverKind.LEFT, "Шпалерная улица"),
            Maneuver(0, 3, 380.0, null, "Остановка"),
            Maneuver(1, 1, 400.0, ManeuverKind.RIGHT, "Литейный проспект"),
        )
        val progress = NavigationProgress(NavigationStatus.TRACKING, 0u, 0u, 0.0, 0u, 0.0, 500.0, 100.0)
        val first = checkNotNull(guidance(turns, progress, TravelMode.CAR))
        assertEquals(200.0, first.distance, 0.01)
        assertEquals(turns[1], first.then)
        assertEquals(null, guidance(turns, progress, TravelMode.WALKING)?.then)
        val after = progress.copy(stepIndex = 1u, traveledM = 260.0)
        assertEquals(77.0, checkNotNull(guidance(turns, after, TravelMode.CAR)).distance, 0.01)
        val stop = checkNotNull(guidance(turns, after.copy(stepIndex = 2u), TravelMode.CAR))
        assertEquals(turns[2], stop.next)
        assertEquals(null, stop.then)
        assertEquals(null, guidance(turns, after.copy(status = NavigationStatus.OFF_ROUTE), TravelMode.CAR))
    }

    @Test
    fun navigationFollowsTheSelectedAlternativeWithoutRecalculating() {
        withRouting { engine ->
            val west = request.copy(stops = listOf(
                Coordinates(302413500, 598491200), Coordinates(302058000, 599886700),
            ))
            val free = engine.choices(west).first { !it.summary.hasToll }
            val leg = free.legs.single()
            assertEquals(leg.shape.lastIndex, leg.steps.last().endIndex.toInt())
            NativeNavigation(free).use { navigation ->
                var elapsed = 0uL
                var previous = leg.shape.first()
                var progress = navigation.update(previous, elapsed, 5.0, 10.0)
                assertEquals(NavigationStatus.TRACKING, progress.status)
                assertEquals(free.summary.durationS, progress.remainingS, 1.0)
                for (point in leg.shape.drop(1)) {
                    val meters = previous.latLng().distanceTo(point.latLng())
                    elapsed += (meters * 100).toULong().coerceAtLeast(1uL)
                    val next = navigation.update(point, elapsed, 5.0, 10.0)
                    assertTrue(next.remainingM <= progress.remainingM)
                    assertTrue(next.remainingS <= progress.remainingS)
                    assertTrue(next.status != NavigationStatus.OFF_ROUTE)
                    previous = point
                    progress = next
                }
                val finish = navigation.update(previous, elapsed + 1000uL, 5.0, 0.0)
                assertEquals(NavigationStatus.ARRIVED, finish.status)
                assertEquals(0.0, finish.remainingM, 0.0)
                assertEquals(0.0, finish.remainingS, 0.0)
            }
        }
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
