package app.rowanmaps

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.dp
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.Route
import app.rowanmaps.core.RouteException
import app.rowanmaps.core.RoutePolicy
import app.rowanmaps.core.RouteRequest
import app.rowanmaps.core.TravelMode
import com.valhalla.valhalla.ValhallaException
import kotlinx.coroutines.delay
import org.maplibre.android.camera.CameraUpdateFactory
import java.util.Locale

internal data class RouteStop(val name: String, val point: Coordinates, val current: Boolean = false)

internal fun currentStop(point: Coordinates) = RouteStop("Моё местоположение", point, current = true)

internal val travelModes = listOf(TravelMode.CAR, TravelMode.WALKING, TravelMode.BICYCLE)

internal class Plan(initial: List<RouteStop?>) {
    var stops by mutableStateOf(initial)
        private set
    var draft by mutableStateOf(initial.takeIf { null in it })
    var picking by mutableStateOf<Int?>(null)
    var onMap by mutableStateOf(false)
    var mode by mutableStateOf(TravelMode.CAR)
    var selected by mutableIntStateOf(0)
    var collapsed by mutableStateOf(false)
    var started by mutableStateOf(false)
    var showSteps by mutableStateOf(false)

    // A cached fix can be refined while the user is choosing a destination.
    // Ignore GPS jitter and never move a manually placed stop.
    fun updateLocation(point: Coordinates) {
        if (started) return
        fun refresh(list: List<RouteStop?>) = list.map {
            if (it?.current == true && it.point.latLng().distanceTo(point.latLng()) >= 25) currentStop(point) else it
        }
        val updated = refresh(stops)
        if (updated != stops) selected = 0
        stops = updated
        draft = draft?.let(::refresh)
    }

    fun applyStops(points: List<RouteStop?>) {
        stops = points
        draft = null
        selected = 0
    }

    fun choose(stop: RouteStop) {
        val index = checkNotNull(picking)
        val updated = checkNotNull(draft).toMutableList()
        if (index == -1) updated.add(updated.lastIndex, stop) else updated[index] = stop
        draft = updated
        picking = null
        onMap = false
    }

    fun back(exit: () -> Unit) {
        when {
            onMap -> onMap = false
            picking != null -> picking = null
            draft != null && null !in stops -> draft = null
            started -> started = false
            collapsed -> collapsed = false
            else -> exit()
        }
    }
}

@Composable
private fun calculations(engine: Routing, stops: List<RouteStop?>, mode: TravelMode): Map<TravelMode, List<Route>> {
    val results = remember(stops) { mutableStateMapOf<TravelMode, List<Route>>() }
    LaunchedEffect(stops, mode) {
        if (null in stops) return@LaunchedEffect
        val points = stops.filterNotNull().map { it.point }
        // Prioritize the displayed mode. Cancellation discards stale results
        // after a stop changes, even if a native calculation was in flight.
        delay(120)
        for (next in listOf(mode) + (travelModes - mode)) {
            if (next in results) continue
            val request = RouteRequest(points, next, RoutePolicy.ALLOW, RoutePolicy.ALLOW)
            results[next] = try {
                engine.choices(request)
            } catch (_: ValhallaException) {
                emptyList()
            } catch (_: RouteException) {
                emptyList()
            }
        }
    }
    return results
}

@Composable
internal fun RoutePlanner(picker: MapSelection, location: MapLocation?, requestLocation: () -> Unit) {
    val map = picker.map
    val plan = remember(picker) {
        val start = picker.userPosition?.takeIf { picker.region.bounds.contains(it) }
        Plan(listOf(
            start?.let { currentStop(it.coordinates()) },
            picker.selected?.let { RouteStop(it.title, it.anchor.coordinates()) },
        ))
    }
    val fix = picker.userPosition
    LaunchedEffect(fix, plan.started) {
        if (fix != null && picker.region.bounds.contains(fix)) plan.updateLocation(fix.coordinates())
    }
    val camera = remember(map) { map.cameraPosition }
    val surface = if (picker.dark) Color(0xff202939) else Color.White
    val ink = if (picker.dark) Color(0xffedf2fa) else Color(0xff202939)
    val accent = if (picker.dark) Color(0xffff9574) else Color(0xffcf4025)
    fun exit() {
        picker.planning = false
        map.moveCamera(CameraUpdateFactory.newCameraPosition(camera))
    }
    BackHandler { plan.back(::exit) }
    val stops = plan.draft ?: plan.stops
    val results = calculations(checkNotNull(picker.region.routing), stops, plan.mode)
    val routes = results[plan.mode].orEmpty()
    val selected = if (plan.draft != null) 0 else plan.selected.coerceAtMost(routes.lastIndex.coerceAtLeast(0))
    val live = if (plan.started && location != null && routes.isNotEmpty()) {
        LaunchedEffect(Unit) { requestLocation() }
        liveNavigation(routes[selected], location.fixes)
    } else null
    var height by remember { mutableIntStateOf(0) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val choosing = plan.onMap
        RouteMap(picker, stops, routes, selected, plan, live?.progress, if (choosing) 0 else height, surface, ink)
        if (live != null) {
            ManeuverGuide(routes[selected], plan, live, height, surface, ink, picker.dark)
        }
        if (choosing) {
            Surface(Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = 12.dp),
                shape = CircleShape, color = surface, shadowElevation = 4.dp) {
                Text("Нажмите на точку карты", Modifier.padding(14.dp), color = ink)
            }
            Surface(Modifier.align(Alignment.BottomStart).navigationBarsPadding().padding(14.dp),
                shape = CircleShape, color = surface, shadowElevation = 4.dp) {
                CardButton("Назад", Glyph.Back, ink, { plan.back(::exit) })
            }
        } else {
            RoutePanel(plan, results, selected, live, surface, ink, accent,
                Modifier.align(Alignment.BottomCenter).widthIn(max = 540.dp).fillMaxWidth()
                    .heightIn(max = maxHeight * 0.72f).onSizeChanged { height = it.height }, ::exit)
        }
        if (plan.picking != null && !choosing) {
            val center = remember { (map.cameraPosition.target ?: picker.region.bounds.center).coordinates() }
            SearchScreen(picker, "", center, showOnMap = { plan.onMap = true },
                close = { plan.picking = null }, choose = plan::choose)
        }
    }
}

internal fun mapStop(point: Coordinates) = RouteStop(
    String.format(Locale.ROOT, "%.5f, %.5f", point.latE7 / 1e7, point.lonE7 / 1e7), point,
)
