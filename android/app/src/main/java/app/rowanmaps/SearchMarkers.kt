package app.rowanmaps

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import androidx.core.graphics.PathParser
import androidx.core.graphics.createBitmap
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.SearchResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.location.LocationComponentConstants
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression as Expr
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.Layer
import org.maplibre.android.style.layers.Property
import org.maplibre.android.style.layers.PropertyFactory.*
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonOptions
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.FeatureCollection
import org.maplibre.geojson.Point
import kotlin.math.roundToInt

internal fun LatLng.coordinates() = Coordinates((longitude * 1e7).roundToInt(), (latitude * 1e7).roundToInt())
internal fun Coordinates.latLng() = LatLng(latE7 / 1e7, lonE7 / 1e7)

// Coordinates are screen pixels in rank order. Only full icons compete
// for space; a nearby dot must not prevent a later icon from being shown.
internal fun markerIcons(points: DoubleArray, density: Float): BooleanArray {
    val spacing = 36.0 * density
    val icons = BooleanArray(points.size / 2)
    for (index in icons.indices) {
        icons[index] = (0 until index).none { other ->
            if (!icons[other]) return@none false
            val dx = points[index * 2] - points[other * 2]
            val dy = points[index * 2 + 1] - points[other * 2 + 1]
            dx * dx + dy * dy < spacing * spacing
        }
    }
    return icons
}

internal data class MarkerWindow(
    val visibleAndBuffer: List<SearchResult>,
    val next: List<SearchResult>,
    val scale: Float,
    val camera: CameraPosition,
)

internal class SearchMarkers(
    private val style: Style,
    private val map: MapLibreMap,
    private val places: SymbolLayer,
    private val region: Region,
    private val density: Float,
    private val dark: Boolean,
) {
    private val source = "search-results"
    private val symbols = "result-icons"
    private val labels = "result-labels"
    private val circles = "result-circles"
    private val building = "search-building"
    private val street = "search-street"
    private var results = emptyList<SearchResult>()
    private var data: GeoJsonSource? = null
    private var prepared: Pair<MarkerWindow, FeatureCollection>? = null
    val active get() = data != null

    private fun screenPoints(rows: List<SearchResult>): DoubleArray {
        val input = DoubleArray(rows.size * 2) { index ->
            val p = rows[index / 2].position
            (if (index % 2 == 0) p.latE7 else p.lonE7) / 1e7
        }
        return DoubleArray(input.size).also {
            if (input.isNotEmpty()) map.projection.toScreenLocations(input, it)
        }
    }

    private suspend fun collection(rows: List<SearchResult>, scale: Float): FeatureCollection {
        val points = screenPoints(rows)
        return withContext(Dispatchers.Default) {
            val icons = markerIcons(points, density * scale)
            val streetName = rows.firstOrNull()?.address?.street
            val sameStreet = streetName != null && rows.all { it.address?.street == streetName }
            FeatureCollection.fromFeatures(rows.mapIndexed { index, row ->
                val point = row.position.latLng()
                Feature.fromGeometry(Point.fromLngLat(point.longitude, point.latitude)).apply {
                    val marker = region.markers.optJSONObject(row.category)
                    addStringProperty("color", marker?.getString(if (dark) "dark" else "light") ?: "#40536a")
                    if (icons[index]) {
                        addStringProperty("icon", marker?.getString("icon") ?: if (row.category == "street") street else building)
                        addStringProperty("category", row.category)
                        addStringProperty("feature_id", row.featureId.toString())
                        val label = if (sameStreet) row.address?.number ?: row.name else row.name
                        label?.takeIf { it.isNotBlank() }?.let { addStringProperty("name", it) }
                    }
                }
            })
        }
    }

    suspend fun show(window: MarkerWindow) {
        prepared = null
        val rows = window.visibleAndBuffer
        val current = collection(rows, 1f)
        results = rows
        // Keep the layers attached through zoom changes. Recreating the
        // style layers resets MapLibre's symbol placement and fade state.
        val source = data
        if (source == null) attach(current) else source.setGeoJson(current)
        if (window.scale > 1f) {
            prepared = window to collection(window.next, window.scale)
        }
    }

    fun zoomOut() {
        val (window, collection) = prepared ?: return
        prepared = null
        if (window.camera != map.cameraPosition) return
        results = window.next
        data?.setGeoJson(collection)
    }

    private fun attach(collection: FeatureCollection) {
        for ((key, glyph) in listOf(building to Glyph.Building, street to Glyph.Road)) {
            if (style.getImage(key) != null) continue
            val bitmap = createBitmap(76, 76)
            bitmap.density = 640
            val canvas = Canvas(bitmap)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(64, 83, 106) }
            canvas.drawCircle(38f, 38f, 36f, paint)
            canvas.translate(14f, 14f)
            canvas.scale(2f, 2f)
            paint.color = Color.WHITE
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 2f
            canvas.drawPath(PathParser.createPathFromPathData(glyph.path), paint)
            style.addImage(key, bitmap)
        }
        places.setProperties(visibility(Property.NONE))
        // Reuse z12 tiles above city zoom instead of splitting this small
        // in-memory result set into fresh tiles at every zoom level.
        val options = GeoJsonOptions().withMaxZoom(12)
        data = GeoJsonSource(source, collection, options).also(style::addSource)
        // A nearby result can be at exactly the GPS position. Keep the
        // user's dot above it, including when the fix preceded the search.
        val location = LocationComponentConstants.BACKGROUND_LAYER
        val hasLocation = style.getLayer(location) != null
        fun add(layer: Layer) {
            if (hasLocation) style.addLayerBelow(layer, location) else style.addLayer(layer)
        }
        add(CircleLayer(circles, source).withProperties(
            circleRadius(4.5f), circleColor(Expr.get("color")),
            circleStrokeWidth(1.5f), circleStrokeColor(if (dark) Color.DKGRAY else Color.WHITE),
        ))
        // Reserve icon space before placing labels. The GeoJSON already
        // follows relevance order; a unique sort key per label breaks batching.
        add(SymbolLayer(labels, source).withFilter(Expr.has("name")).withProperties(
            symbolZOrder(Property.SYMBOL_Z_ORDER_SOURCE),
            textField(Expr.get("name")),
            textFont(arrayOf("OpenSans")), textSize(12.5f), textMaxWidth(8f),
            textVariableAnchor(arrayOf("left", "right", "top", "bottom")),
            textRadialOffset(1.55f), textPadding(3f),
            textColor(places.textColor.expression ?: Expr.literal(if (dark) "#edf2fa" else "#202939")),
            places.textHaloColor, places.textHaloWidth,
        ))
        add(SymbolLayer(symbols, source).withFilter(Expr.has("icon")).withProperties(
            iconImage(Expr.get("icon")), iconSize(1.55f),
            iconAllowOverlap(true), iconIgnorePlacement(false), iconPadding(1f),
        ))
    }

    fun hide() {
        prepared = null
        data = null
        results = emptyList()
        if (!style.isFullyLoaded) return
        style.removeLayer(symbols)
        style.removeLayer(labels)
        style.removeLayer(circles)
        style.removeSource(source)
        places.setProperties(visibility(Property.VISIBLE))
    }

    // Resolve against the original 64-bit IDs, including overlapping points.
    fun hit(location: LatLng): SearchResult? {
        val projection = map.projection
        val tap = projection.toScreenLocation(location)
        // Rendered symbol hit testing includes the actual label bounds,
        // including when MapLibre moves the text to the other side.
        map.queryRenderedFeatures(tap, symbols, labels).firstOrNull()
            ?.getStringProperty("feature_id")?.toLongOrNull()?.let { id ->
                results.firstOrNull { it.featureId == id }?.let { return it }
            }
        val points = screenPoints(results)
        var best = 23.0 * density
        var result: SearchResult? = null
        for ((index, row) in results.withIndex()) {
            val distance = kotlin.math.hypot(points[index * 2] - tap.x, points[index * 2 + 1] - tap.y)
            if (distance < best) {
                best = distance
                result = row
            }
        }
        return result
    }
}
