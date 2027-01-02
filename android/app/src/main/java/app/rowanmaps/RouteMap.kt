package app.rowanmaps

import android.graphics.PointF
import android.graphics.RectF
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.rowanmaps.core.NavigationProgress
import app.rowanmaps.core.Route
import app.rowanmaps.core.TravelMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.location.LocationComponentConstants
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.Property
import org.maplibre.android.style.layers.PropertyFactory.*
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.FeatureCollection
import org.maplibre.geojson.LineString
import org.maplibre.geojson.Point
import kotlin.math.hypot
import kotlin.math.roundToInt

private val TravelMode.otherLayer get() = "route-other-$name"

// Keep leg boundaries: the two sides of a stop can snap to different roads.
internal fun remainingRoute(
    legs: List<List<Point>>, progress: NavigationProgress,
): List<List<Point>> {
    val leg = progress.legIndex.toInt()
    val index = progress.segmentIndex.toInt()
    val points = legs[leg]
    val fraction = progress.segmentFraction
    val a = points[index]
    val b = points[index + 1]
    val longitude = b.longitude() - a.longitude()
    val split = Point.fromLngLat(
        Math.IEEEremainder(a.longitude() + Math.IEEEremainder(longitude, 360.0) * fraction, 360.0),
        a.latitude() + (b.latitude() - a.latitude()) * fraction,
    )
    val ahead = mutableListOf<List<Point>>()
    if (fraction < 1) ahead.add(listOf(split) + points.subList(index + 1, points.size))
    else if (index + 2 < points.size) ahead.add(points.subList(index + 1, points.size))
    ahead.addAll(legs.subList(leg + 1, legs.size))
    return ahead
}

private fun List<List<Point>>.lines(index: Int) = map { points ->
    Feature.fromGeometry(LineString.fromLngLats(points)).apply { addNumberProperty("index", index) }
}

@Composable
private fun RouteLines(picker: MapSelection, routes: List<Route>, active: Int, plan: Plan, progress: NavigationProgress?) {
    val style = picker.style
    // MapLibre transitions paint values when a layer ID is reused in the
    // same frame. Give each mode its own layers so dashes never carry over.
    val mode = plan.mode
    val sources = remember(style, mode) {
        listOf(GeoJsonSource(mode.otherLayer), GeoJsonSource("route-active-${mode.name}"))
    }
    DisposableEffect(sources) {
        val location = LocationComponentConstants.BACKGROUND_LAYER
        fun add(layer: LineLayer) {
            if (style.getLayer(location) != null) style.addLayerBelow(layer, location) else style.addLayer(layer)
        }
        sources.forEach { source ->
            style.addSource(source)
            val id = source.id
            val color = if (id == mode.otherLayer) "#8595ac" else if (picker.dark) "#72afff" else "#215ef5"
            add(LineLayer("$id-outline", id).withProperties(lineWidth(9f),
                lineColor(if (picker.dark) "#142339" else "#ffffff"), lineJoin(Property.LINE_JOIN_ROUND)))
            val line = LineLayer(id, id).withProperties(lineWidth(6f), lineColor(color),
                lineCap(Property.LINE_CAP_ROUND), lineJoin(Property.LINE_JOIN_ROUND))
            if (mode == TravelMode.WALKING) line.setProperties(lineDasharray(arrayOf(0.05f, 1.5f)))
            add(line)
        }
        onDispose {
            if (style.isFullyLoaded) sources.forEach {
                style.removeLayer(it.id)
                style.removeLayer("${it.id}-outline")
                style.removeSource(it.id)
            }
        }
    }
    // Drop the previous shape immediately on a mode/stop change. A new
    // session's segment index is only meaningful for its own geometry.
    val geometry by key(routes) {
        produceState<List<List<List<Point>>>>(emptyList()) {
            value = withContext(Dispatchers.Default) {
                routes.map { route ->
                    route.legs.map { leg ->
                        leg.shape.map { Point.fromLngLat(it.lonE7 / 1e7, it.latE7 / 1e7) }
                    }
                }
            }
        }
    }
    LaunchedEffect(geometry, sources, active, plan.started) {
        val started = plan.started
        val paths = geometry
        val other = if (started) emptyList() else withContext(Dispatchers.Default) {
            paths.flatMapIndexed { i, legs ->
                if (i == active) emptyList() else legs.lines(i)
            }
        }
        sources[0].setGeoJson(FeatureCollection.fromFeatures(other))
    }
    LaunchedEffect(geometry, sources, active, progress?.traveledM) {
        val chosen = geometry.getOrNull(active).orEmpty()
        val current = withContext(Dispatchers.Default) {
            val visible = if (progress != null && chosen.isNotEmpty()) remainingRoute(chosen, progress) else chosen
            visible.lines(active)
        }
        sources[1].setGeoJson(FeatureCollection.fromFeatures(current))
    }
}

@Composable
internal fun BoxWithConstraintsScope.RouteMap(
    picker: MapSelection, stops: List<RouteStop?>, routes: List<Route>, active: Int,
    plan: Plan, progress: NavigationProgress?, panel: Int, surface: Color, ink: Color,
) {
    val map = picker.map
    val density = LocalDensity.current
    val margin = with(density) { 43.dp.roundToPx() }
    val top = WindowInsets.safeDrawing.getTop(density)
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val paths = remember(routes) { routes.map { route -> route.legs.flatMap { leg -> leg.shape.map { it.latLng() } } } }
    RouteLines(picker, routes, active, plan, progress)
    DisposableEffect(map, paths) {
        picker.routeTap = { location ->
            if (plan.onMap) {
                plan.choose(mapStop(location.coordinates()))
            } else if (plan.draft == null && !plan.started && paths.size > 1) {
                val p = map.projection.toScreenLocation(location)
                val radius = 10f * density.density
                val box = RectF(p.x - radius, p.y - radius, p.x + radius, p.y + radius)
                map.queryRenderedFeatures(box, plan.mode.otherLayer).firstOrNull()?.getNumberProperty("index")?.toInt()
                    ?.takeIf { it in paths.indices }?.let { plan.selected = it }
            }
        }
        onDispose { picker.routeTap = null }
    }
    var camera by remember(map) { mutableStateOf(map.cameraPosition) }
    DisposableEffect(map) {
        val listener = MapLibreMap.OnCameraMoveListener { camera = map.cameraPosition }
        map.addOnCameraMoveListener(listener)
        onDispose { map.removeOnCameraMoveListener(listener) }
    }
    LaunchedEffect(paths, panel, width, height, plan.started) {
        if (panel == 0 || paths.isEmpty() || height - top - panel <= margin * 2) return@LaunchedEffect
        val points = if (plan.started) paths[active] else paths.flatten()
        val bounds = LatLngBounds.Builder().includes(points).build()
        val guideSpace = if (plan.started) with(density) { 118.dp.roundToPx() }
            .coerceAtMost((height - top - panel) / 4) else 0
        map.moveCamera(CameraUpdateFactory.newLatLngBounds(bounds, margin, top + margin + guideSpace, margin, panel + margin))
        val center = map.projection.fromScreenLocation(PointF(width / 2f, height / 2f))
        map.cameraPosition = CameraPosition.Builder(map.cameraPosition).target(center)
            .padding(0.0, 0.0, 0.0, 0.0).build()
        camera = map.cameraPosition
    }
    val points = remember(camera, stops, routes, active) {
        val legs = routes.getOrNull(active)?.legs
        stops.mapIndexed { i, stop ->
            val point = legs?.getOrNull(i)?.shape?.first()
                ?: legs?.lastOrNull()?.shape?.last() ?: stop?.point
            point?.let { map.projection.toScreenLocation(it.latLng()) }
        }
    }
    points.forEachIndexed { i, p ->
        if (p == null || (plan.started && i <= (progress?.legIndex?.toInt() ?: 0))) return@forEachIndexed
        if (i == points.lastIndex) {
            Canvas(Modifier.offset { IntOffset(p.x.roundToInt() - 17.dp.roundToPx(), p.y.roundToInt() - 42.dp.roundToPx()) }
                .size(34.dp, 42.dp)) {
                val x = center.x
                val y = size.height
                val pin = Path().apply {
                    moveTo(x, y)
                    cubicTo(x * .75f, y * .77f, 0f, y * .68f, 0f, x)
                    cubicTo(0f, -x * .33f, 2 * x, -x * .33f, 2 * x, x)
                    cubicTo(2 * x, y * .68f, x * 1.25f, y * .77f, x, y)
                }
                drawPath(pin, Color(0xffed5034))
                drawPath(pin, Color.White, style = Stroke(2.dp.toPx()))
                drawCircle(Color.White, 6.dp.toPx(), center.copy(y = x))
            }
        } else if (i != 0 || stops[i]?.current != true || picker.userPosition == null) {
            Box(Modifier.offset { IntOffset(p.x.roundToInt() - 12.dp.roundToPx(), p.y.roundToInt() - 12.dp.roundToPx()) }) {
                StopBadge(i, points.size, ink)
            }
        }
    }
    if (paths.size < 2 || plan.started || plan.draft != null) return
    // Sample a bounded set of points per route. Favor separated branches
    // rather than placing all times on the shared start or finish.
    val labels = remember(paths, camera, panel) {
        val samples = paths.map { path ->
            path.indices.step((path.size / 20).coerceAtLeast(1)).map { map.projection.toScreenLocation(path[it]) }
        }
        val used = points.filterNotNull().toMutableList()
        samples.mapIndexed { index, candidates ->
            val others = samples.filterIndexed { i, _ -> i != index }.flatten()
            val anchor = candidates.filter { p ->
                p.x > margin && p.x < width - margin && p.y > top + margin && p.y < height - panel &&
                    used.none { kotlin.math.abs(it.x - p.x) < margin * 2 && kotlin.math.abs(it.y - p.y) < margin }
            }.maxByOrNull { p -> others.minOf { hypot(it.x - p.x, it.y - p.y) } }
            anchor?.also(used::add)
        }
    }
    labels.forEachIndexed { i, p ->
        if (p != null) Surface(
            onClick = { plan.selected = i },
            modifier = Modifier.offset { IntOffset(p.x.roundToInt() - 40.dp.roundToPx(), p.y.roundToInt() - 38.dp.roundToPx()) }
                .width(80.dp),
            shape = RoundedCornerShape(13.dp), shadowElevation = 4.dp,
            color = if (i == active) Color(0xff215ef5) else surface,
            contentColor = if (i == active) Color.White else ink,
        ) {
            Text(routes[i].duration(), Modifier.padding(vertical = 7.dp), fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        }
    }
}
