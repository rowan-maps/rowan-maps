package app.rowanmaps

import android.graphics.PointF
import android.util.Log
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import app.rowanmaps.core.SearchArea
import app.rowanmaps.core.SearchResult
import kotlinx.coroutines.CancellationException
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import kotlin.math.abs
import kotlin.math.pow

@Composable
internal fun SearchFlow(picker: MapSelection, close: () -> Unit) {
    val editorState = rememberSaveableStateHolder()
    var query by rememberSaveable { mutableStateOf("") }
    var editing by rememberSaveable { mutableStateOf(true) }
    var generation by rememberSaveable { mutableIntStateOf(0) }
    var center by rememberSaveable { mutableStateOf(picker.map.cameraPosition.target ?: picker.region.bounds.center) }
    // Refresh visible distances on every fix, but don't reorder the list
    // or rebuild its markers for small GPS fluctuations.
    val position = picker.userPosition?.takeIf { picker.region.bounds.contains(it) }
    var rankingPosition by remember { mutableStateOf(position) }
    LaunchedEffect(position) {
        val previous = rankingPosition
        if (previous == null || position == null || previous.distanceTo(position) >= 25.0) rankingPosition = position
    }
    val showingCard = picker.selected != null
    // Keep the result set and list state alive behind the card and the editor.
    if (query.isNotEmpty()) key(generation) {
        MapResults(picker, query, center, rankingPosition, visible = !editing && !showingCard, edit = {
            center = picker.map.cameraPosition.target ?: center
            editing = true
        }, close = close)
    }
    if (editing && !showingCard) editorState.SaveableStateProvider("input") {
        val map = picker.map
        val density = LocalDensity.current
        val viewport = SearchViewport(map.width.toInt(), map.height.toInt(),
            WindowInsets.statusBars.getTop(density), map.height.toInt() - WindowInsets.navigationBars.getBottom(density))
        val focus = viewport.rankFrom(center, rankingPosition, project = map.projection::toScreenLocation)
        SearchScreen(picker, query, focus.coordinates(), showOnMap = {
            editorState.removeState("input")
            query = it
            generation++
            editing = false
        }, close = {
            editorState.removeState("input")
            if (query.isEmpty()) close() else editing = false
        })
    }
}

@Composable
private fun MapResults(
    picker: MapSelection, query: String, origin: LatLng, position: LatLng?, visible: Boolean,
    edit: () -> Unit, close: () -> Unit,
) {
    val map = picker.map
    var bounds by rememberSaveable { mutableStateOf<LatLngBounds?>(null) }
    val initialCenter = rememberSaveable { origin }
    // Keep the last complete list and markers visible while refreshing.
    var rows by remember { mutableStateOf<List<SearchResult>?>(null) }
    var markers by remember { mutableStateOf<MarkerWindow?>(null) }
    var displayedBounds by remember { mutableStateOf<LatLngBounds?>(null) }
    var displayedPosition by remember { mutableStateOf<LatLng?>(null) }
    var failed by remember(bounds) { mutableStateOf(false) }
    // Refit on a new map view (notably rotation), unless the user chose an area.
    var reference by remember(map) { mutableStateOf<CameraPosition?>(null) }
    var level by rememberSaveable { mutableIntStateOf(1) }
    val list = rememberLazyListState()
    if (!visible) return
    BackHandler { if (level == 2) level = 1 else close() }
    val hits = rows.orEmpty()
    val density = LocalDensity.current
    val top = WindowInsets.safeDrawing.getTop(density)
    val bottom = WindowInsets.navigationBars.getBottom(density)
    val imeVisible = WindowInsets.ime.getBottom(density) > 0
    val context = LocalContext.current
    val showZoom = remember { context.getSharedPreferences("controls", 0).getBoolean("zoom", true) }
    val accent = if (picker.dark) Color(0xffff9574) else Color(0xffcf4025)
    val surface = if (picker.dark) Color(0xff202939) else Color.White
    val ink = if (picker.dark) Color(0xffedf2fa) else Color(0xff202939)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        val safeHeight = height - top - bottom
        val header = with(density) { 86.dp.roundToPx() }
        fun previewHeight(count: Int): Int {
            val content = header + with(density) { (72.dp * count.coerceIn(1, 3)).roundToPx() }
            return (safeHeight * 0.39f).toInt().coerceIn(header, content)
        }
        val peek = previewHeight(hits.size)
        val expanded = (safeHeight * 0.91f).toInt().coerceAtLeast(peek)
        val stops = listOf(header, peek, expanded)
        val panel = stops[level] + bottom
        val margin = with(density) { 32.dp.roundToPx() }

        DisposableEffect(picker) {
            onDispose { picker.hideSearchMarkers() }
        }
        var moving by remember { mutableStateOf(false) }
        LaunchedEffect(markers, displayedBounds) {
            markers?.let { picker.searchMarkers.show(it) }
        }
        LaunchedEffect(bounds, imeVisible, width, height, moving, position) {
            if (imeVisible || moving || (rows != null && bounds == displayedBounds && position == displayedPosition)) return@LaunchedEffect
            try {
                val initial = rows == null && bounds == null
                val user = UserData.current()
                val leaders = if (initial) {
                    val center = SearchViewport(width, height, top, height - bottom)
                        .rankFrom(initialCenter, position, project = map.projection::toScreenLocation)
                    picker.region.search(query, center.coordinates(), SEARCH_RESULT_LIMIT, user)
                } else emptyList()
                // Expanding the list is not a request to shrink the search
                // area to the narrow strip above it on the next GPS update.
                val sheet = if (!initial) stops[level.coerceAtMost(1)] else if (level == 0) header else previewHeight(leaders.size)
                val mapBottom = height - bottom - sheet
                // A broad query should not zoom into a dense cluster when
                // the leading places already fit on the user's map.
                if (initial && leaders.isNotEmpty()) {
                    val alreadyVisible = leaders.size == SEARCH_RESULT_LIMIT && leaders.all {
                        val point = map.projection.toScreenLocation(it.position.latLng())
                        point.x in 0f..width.toFloat() && point.y in top.toFloat()..mapBottom.toFloat()
                    }
                    if (!alreadyVisible) map.fitResults(leaders, margin, top, sheet + bottom, width, height)
                }
                val camera = map.cameraPosition
                reference = camera
                val viewport = SearchViewport(width, height, top, mapBottom)
                val box = bounds ?: viewport.bounds(map)
                suspend fun searchBox(target: LatLngBounds, scale: Float = 1f): List<SearchResult> {
                    val grid = target.searchArea(width, mapBottom - top, density.density)
                    val budget = SEARCH_RESULT_LIMIT + grid.columns.toInt() * grid.rows.toInt()
                    val fallback = if (initial && scale == 1f) initialCenter else target.center
                    val pivot = viewport.rankFrom(fallback, position, scale, map.projection::toScreenLocation)
                    return picker.region.search(query, pivot.coordinates(), budget, user, grid)
                }
                val allFound = initial && leaders.size < SEARCH_RESULT_LIMIT
                val updated = if (allFound) leaders else searchBox(box)
                // Include an offscreen ring in the same source. The renderer
                // reveals these points during a pan or one full zoom-out step,
                // before the next idle event. Only visible hits enter the list.
                val step = (camera.zoom - map.minZoomLevel).coerceIn(0.0, 1.0)
                val scale = 2.0.pow(step).toFloat()
                val next = if (allFound || step == 0.0) updated else searchBox(viewport.bounds(map, scale), scale)
                val surrounding = next.filterNot { box.contains(it.position.latLng()) }
                if (rows != null && bounds != displayedBounds) list.requestScrollToItem(0)
                rows = updated
                markers = MarkerWindow(updated + surrounding, next, scale, camera)
                displayedBounds = bounds
                displayedPosition = position
                failed = false
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                Log.e("RowanMaps", "Cannot search map", error)
                failed = true
            }
        }
        val visibleBottom by rememberUpdatedState(height - panel)
        DisposableEffect(map, margin, width, height, top) {
            val started = MapLibreMap.OnCameraMoveStartedListener {
                if (rows != null && picker.selected == null) moving = true
            }
            // Fitting results and restoring the previous card camera also
            // generate move events. Compare with the settled search view.
            val listener = MapLibreMap.OnCameraIdleListener {
                moving = false
                if (picker.selected != null) return@OnCameraIdleListener
                val origin = reference ?: return@OnCameraIdleListener
                val current = map.cameraPosition
                val point = origin.target?.let(map.projection::toScreenLocation) ?: return@OnCameraIdleListener
                val target = current.target?.let(map.projection::toScreenLocation) ?: return@OnCameraIdleListener
                if (abs(current.zoom - origin.zoom) > 0.001 ||
                    abs(current.bearing - origin.bearing) > 0.1 ||
                    abs(point.x - target.x) > 1f || abs(point.y - target.y) > 1f
                ) {
                    bounds = SearchViewport(width, height, top, visibleBottom).bounds(map)
                    reference = current
                }
            }
            map.addOnCameraMoveStartedListener(started)
            map.addOnCameraIdleListener(listener)
            // Returning from a card can restore the camera before this
            // composable is mounted, so no idle callback is guaranteed.
            listener.onCameraIdle()
            onDispose {
                map.removeOnCameraMoveStartedListener(started)
                map.removeOnCameraIdleListener(listener)
            }
        }
        ResultSheet(
            picker, query, rows, failed, list, surface, ink, accent, stops, level,
            onLevel = { level = it }, edit = edit, close = close,
        ) { sheetHeight ->
            if (height - sheetHeight - bottom - top > margin * 5) {
                CameraControls(map, showZoom, true, surface, ink, accent,
                    Modifier.align(Alignment.BottomEnd).navigationBarsPadding()
                        .padding(end = 14.dp, bottom = with(density) { sheetHeight.toDp() } + 12.dp),
                    beforeZoomOut = picker.searchMarkers::zoomOut)
            }
        }
    }
}

internal class SearchViewport(
    private val width: Int, private val height: Int, private val top: Int, private val bottom: Int,
) {
    // Test in screen space: the bounding box of a rotated map includes
    // offscreen corners, and part of the map is covered by the sheet.
    fun rankFrom(center: LatLng, user: LatLng?, scale: Float = 1f, project: (LatLng) -> PointF): LatLng {
        if (user == null) return center
        val point = project(user)
        val x = width / 2f + (point.x - width / 2f) / scale
        val y = height / 2f + (point.y - height / 2f) / scale
        return if (x in 0f..width.toFloat() && y in top.toFloat()..bottom.toFloat()) user else center
    }

    // MapLibre zooms around the full view's center, not the visible portion.
    fun corners(scale: Float): List<PointF> {
        val cx = width / 2f
        val cy = height / 2f
        return listOf(cx - cx * scale, cx + cx * scale).flatMap { x ->
            listOf(top, bottom).map { y -> PointF(x, cy + (y - cy) * scale) }
        }
    }

    fun bounds(map: MapLibreMap, scale: Float = 1f): LatLngBounds =
        LatLngBounds.Builder().includes(corners(scale).map(map.projection::fromScreenLocation)).build()
}

// Keep the ordinary ranked list, then sample the rest of the viewport
// at roughly one representative per 48 dp. Cap the total at 200 on tablets.
internal fun LatLngBounds.searchArea(width: Int, height: Int, density: Float): SearchArea {
    val capacity = 200 - SEARCH_RESULT_LIMIT
    val side = maxOf(48f * density, kotlin.math.sqrt(width.toFloat() * height / capacity))
    val columns = (width / side).toInt().coerceIn(1, capacity)
    val rows = (height / side).toInt().coerceIn(1, capacity / columns)
    return SearchArea(southWest.coordinates(), northEast.coordinates(), columns.toUByte(), rows.toUByte())
}

private fun MapLibreMap.fitResults(
    hits: List<SearchResult>, margin: Int, top: Int, bottom: Int, width: Int, height: Int,
) {
    val points = hits.map { it.position.latLng() }.distinct()
    if (points.size == 1) {
        moveCamera(CameraUpdateFactory.newLatLngZoom(points.first(), 16.0))
        val center = projection.fromScreenLocation(PointF(width / 2f, (height + bottom - top) / 2f))
        moveCamera(CameraUpdateFactory.newLatLng(center))
    } else {
        val bounds = LatLngBounds.Builder().includes(points).build()
        moveCamera(CameraUpdateFactory.newLatLngBounds(bounds, margin, top + margin, margin * 3, bottom + margin))
        // MapLibre keeps asymmetric fit padding on the camera. Bake the
        // offset into the target so later gestures and cards use the full map.
        val center = projection.fromScreenLocation(PointF(width / 2f, height / 2f))
        cameraPosition = CameraPosition.Builder(cameraPosition).target(center).padding(0.0, 0.0, 0.0, 0.0).build()
    }
}
