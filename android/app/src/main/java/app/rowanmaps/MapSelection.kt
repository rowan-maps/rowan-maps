package app.rowanmaps

import android.graphics.Bitmap
import android.graphics.RectF
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.graphics.toColorInt
import app.rowanmaps.core.ElementType
import app.rowanmaps.core.FeatureInfo
import app.rowanmaps.core.Geometry
import app.rowanmaps.core.SearchResult
import app.rowanmaps.core.osmFeatureId
import com.google.gson.JsonObject
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression as Expr
import org.maplibre.android.style.layers.FillLayer
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.PropertyFactory.*
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.VectorSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.Point

internal enum class Shape { POINT, LINE, AREA }

internal data class Hit(
    val tileId: Long,
    val source: String,
    val shape: Shape,
    val anchor: LatLng,
    val osmType: ElementType?,
    val streetName: String? = null,
)

private fun priority(source: String) = when (source) {
    "places" -> 0
    "infrastructure" -> 1
    "buildings" -> 2
    "streets", "water_lines" -> 3
    "sites" -> 5
    "land" -> 6
    else -> 4
}

internal fun orderedHits(
    hits: List<Hit>,
    inspectAll: Boolean = false,
    hasSelection: Boolean = false,
): List<Hit> {
    if (inspectAll) {
        // Keep a marker and its building, but collapse repeated tile fragments.
        return hits.sortedBy { priority(it.source) }.distinctBy { it.tileId to it.osmType }
    }
    val first = hits.minByOrNull { priority(it.source) } ?: return emptyList()
    // A background fill often covers what looks like empty space.
    if (hasSelection && first.source in backgroundFills) return emptyList()
    return listOf(first)
}

private val backgroundFills = setOf("land", "sites", "water_polygons")

internal class Selection(
    val hit: Hit,
    val feature: FeatureInfo,
    val color: Int,
    val icon: Bitmap?,
    val centerAboveCard: Boolean = false,
    val keepCamera: Boolean = false,
) {
    val anchor = feature.place?.position?.takeIf { hit.source == "places" }?.let {
        LatLng(it.latE7 / 1e7, it.lonE7 / 1e7)
    } ?: hit.anchor
}

internal class MapSelection(
    val map: MapLibreMap,
    val style: Style,
    val region: Region,
    private val scope: CoroutineScope,
    val dark: Boolean,
    private val density: Float,
) {
    // Foreground fix only. Unlike the camera, this is never saved or restored.
    var userPosition by mutableStateOf<LatLng?>(null)
    var planning by mutableStateOf(false)
    var routeTap: ((LatLng) -> Unit)? = null
    var selected by mutableStateOf<Selection?>(null)
        private set
    var options by mutableStateOf(emptyList<Selection>())
        private set
    var showingList by mutableStateOf(false)
        private set
    private var request: Job? = null
    private var returnCamera: CameraPosition? = null
    private val places = checkNotNull(style.getLayerAs<SymbolLayer>("poi-places"))
    val searchMarkers = SearchMarkers(style, map, places, region, density, dark)
    private val placeSource = checkNotNull(style.getSourceAs<VectorSource>("places"))
    private val accent = if (dark) "#ff9464" else "#ef4524"

    init {
        val opacity = Expr.switchCase(Expr.toBool(Expr.featureState("selected")), Expr.literal(0), Expr.literal(1))
        places.setProperties(iconOpacity(opacity), textOpacity(opacity))
    }

    // Android query results do not include source-layer names.
    private val groups = style.layers.mapNotNull { layer ->
        val source = when (layer) {
            is FillLayer -> layer.sourceLayer
            is LineLayer -> layer.sourceLayer
            is SymbolLayer -> layer.sourceLayer
            else -> null
        }
        source?.takeUnless { it == "ocean" }?.let { it to layer.id }
    }.groupBy({ it.first }, { it.second }).map { (source, layers) ->
        source to layers.toTypedArray()
    }.sortedBy { priority(it.first) }

    fun hideSearchMarkers() {
        if (!searchMarkers.active) return
        request?.cancel()
        searchMarkers.hide()
    }

    fun tap(location: LatLng): Boolean {
        if (planning) {
            routeTap?.invoke(location)
            return true
        }
        if (!searchMarkers.active) return pick(location, inspectAll = false)
        request?.cancel()
        val result = searchMarkers.hit(location) ?: return true
        val id = result.featureId
        request = scope.launch {
            try {
                region.lookup(id)?.let { openPlace(it, result, fromMarker = true) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                Log.e("RowanMaps", "Cannot read search result $id", error)
            }
        }
        return true
    }

    fun longPress(location: LatLng) = if (planning) tap(location) else pick(location, inspectAll = true)

    private fun pick(location: LatLng, inspectAll: Boolean): Boolean {
        val center = map.projection.toScreenLocation(location)
        val radius = 6f * density
        val area = RectF(center.x - radius, center.y - radius, center.x + radius, center.y + radius)
        val candidates = mutableListOf<Hit>()
        for ((source, layers) in groups) {
            val useRadius = when (source) {
                "infrastructure" -> inspectAll
                "places", "streets", "water_lines" -> true
                else -> false
            }
            val features = if (useRadius) map.queryRenderedFeatures(area, *layers)
                else map.queryRenderedFeatures(center, *layers)
            for (feature in features) {
                feature.hit(source, location)?.let(candidates::add)
            }
            if (!inspectAll && candidates.isNotEmpty()) break
        }
        val hits = orderedHits(candidates, inspectAll, hasSelection = selected != null)
        request?.cancel()
        if (hits.isEmpty()) {
            clear()
        } else {
            request = scope.launch {
                options = hits.mapNotNull { load(it) }
                showingList = options.size > 1
                val first = options.firstOrNull()
                if (first == null) clear() else show(first)
            }
        }
        return true
    }

    private fun Feature.hit(source: String, location: LatLng): Hit? {
        val raw = id()?.toLongOrNull() ?: return null
        val type = if (source == "places") null else when (getStringProperty("osm_type")) {
            "node" -> ElementType.NODE
            "way" -> ElementType.WAY
            "relation" -> ElementType.RELATION
            else -> return null
        }
        val geometry = geometry() ?: return null
        if (geometry is Point) {
            return Hit(raw, source, Shape.POINT, LatLng(geometry.latitude(), geometry.longitude()), type)
        }
        val shape = if (geometry.type().endsWith("Polygon")) Shape.AREA else Shape.LINE
        return Hit(raw, source, shape, location, type)
    }

    private suspend fun load(hit: Hit): Selection? {
        val feature = try {
            val id = if (hit.osmType == null) hit.tileId else osmFeatureId(hit.osmType, hit.tileId)
            id?.let { region.lookup(it) }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Log.e("RowanMaps", "Cannot read ${hit.source}/${hit.tileId}", error)
            null
        } ?: return null
        return selectionFor(hit, feature)
    }

    // A style owns one sprite atlas. Reuse its icons when a zoom refresh
    // replaces the visible list rows instead of reading them via JNI again.
    private val markerIcons = mutableMapOf<String, Bitmap>()

    fun markerIcon(category: String): Bitmap? {
        val name = region.markers.optJSONObject(category)?.getString("icon") ?: return null
        return markerIcons[name] ?: style.getImage(name)?.also { markerIcons[name] = it }
    }

    private fun selectionFor(hit: Hit, feature: FeatureInfo, centerAboveCard: Boolean = false, keepCamera: Boolean = false): Selection {
        val category = feature.place?.categories?.firstOrNull()?.takeIf { hit.shape == Shape.POINT }
        val marker = category?.let(region.markers::optJSONObject)
        val color = marker?.getString(if (dark) "dark" else "light") ?: accent
        return Selection(hit, feature, color.toColorInt(), category?.let(::markerIcon), centerAboveCard, keepCamera)
    }

    fun openPlace(feature: FeatureInfo, result: SearchResult? = null, fromMarker: Boolean = false) {
        val point = (result?.position ?: feature.place?.position)?.latLng() ?: return
        val address = result?.address
        val street = address != null && address.number == null
        // Search-only buildings have no POI tile. Select their basemap
        // geometry using its unpacked OSM identity, just as a map tap does.
        val building = feature.geometryType == Geometry.AREA && (feature.place?.categories?.firstOrNull() == "building" ||
            (address != null && feature.tags["building"]?.let { it != "no" } == true))
        val hit = if (street) {
            Hit(feature.osmId, "street_labels", Shape.LINE, point, feature.osmType, address.street)
        } else if (building) {
            Hit(feature.osmId, "buildings", Shape.AREA, point, feature.osmType)
        } else if (address != null) {
            Hit(feature.osmId, "addresses", Shape.POINT, point, feature.osmType)
        } else {
            Hit(feature.featureId, "places", Shape.POINT, point, null)
        }
        clear()
        UserData.rememberPlace(region.id, feature.featureId)
        if (!fromMarker) {
            map.cancelTransitions()
            returnCamera = map.cameraPosition
            val zoom = when {
                street -> 15.0
                building -> 16.0
                else -> maxOf(16.0, map.cameraPosition.zoom)
            }
            map.moveCamera(CameraUpdateFactory.newLatLngZoom(point, zoom))
        }
        show(selectionFor(hit, feature, centerAboveCard = building || street, keepCamera = fromMarker))
    }

    fun select(option: Selection) {
        if (option !in options) return
        request?.cancel()
        showingList = false
        show(option)
    }

    fun back() {
        request?.cancel()
        if (!showingList && options.size > 1) {
            showingList = true
        } else {
            // Only Back retraces a list selection. Closing a card keeps
            // the current map position, including any manual adjustments.
            val previous = returnCamera
            clear()
            previous?.let { map.moveCamera(CameraUpdateFactory.newCameraPosition(it)) }
        }
    }

    private fun show(option: Selection) {
        resetStyle()
        if (option.hit.shape != Shape.POINT) highlight(option.hit, option.feature)
        selected = option
    }

    fun clear() {
        request?.cancel()
        options = emptyList()
        showingList = false
        resetStyle()
        selected = null
        returnCamera = null
    }

    // Hide the original symbol without changing collisions or moving nearby labels.
    fun replaceMarker(hit: Hit, hidden: Boolean) {
        if (hit.source != "places" || !style.isFullyLoaded) return
        if (hidden) {
            placeSource.setFeatureState(hit.source, hit.tileId.toString(), JsonObject().apply {
                addProperty("selected", true)
            })
        } else {
            placeSource.removeFeatureState(hit.source, hit.tileId.toString(), "selected")
        }
    }

    private fun resetStyle() {
        for (id in listOf("selected-line", "selected-base")) {
            if (style.getLayer(id) != null) style.removeLayer(id)
        }
    }

    private fun highlight(hit: Hit, feature: FeatureInfo) {
        // Numeric literals in the Android expression API can round to Float.
        // Compare decimal strings to preserve 64-bit OSM IDs across all tiles.
        // A street comprises multiple OSM ways. Only the label layer carries
        // their original names; ordinary map inspection still selects one way.
        val filter = if (hit.streetName != null) {
            Expr.eq(Expr.get("name"), hit.streetName)
        } else Expr.all(
            Expr.eq(Expr.toString(Expr.id()), feature.osmId.toString()),
            Expr.eq(Expr.get("osm_type"), feature.osmType.name.lowercase()),
        )
        val area = hit.shape == Shape.AREA
        val base = if (area) {
            FillLayer("selected-base", "basemap").withSourceLayer(hit.source)
                .withFilter(filter).withProperties(fillColor(accent), fillOpacity(0.27f))
        } else {
            LineLayer("selected-base", "basemap").withSourceLayer(hit.source)
                .withFilter(filter).withProperties(lineColor(if (dark) "#141c29" else "#ffffff"),
                    lineWidth(8f), lineCap("round"), lineJoin("round"))
        }
        style.addLayerBelow(base, places.id)
        style.addLayerBelow(
            LineLayer("selected-line", "basemap").withSourceLayer(hit.source)
                .withFilter(filter).withProperties(lineColor(accent), lineWidth(if (area) 2.5f else 4.5f),
                    lineCap("round"), lineJoin("round")),
            places.id,
        )
    }
}
