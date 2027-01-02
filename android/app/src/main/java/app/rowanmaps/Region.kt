package app.rowanmaps

import android.content.Context
import android.net.Uri
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.FeatureInfo
import app.rowanmaps.core.NativeRegion
import app.rowanmaps.core.NativeUserData
import app.rowanmaps.core.RegionInfo
import app.rowanmaps.core.SearchArea
import app.rowanmaps.core.SearchResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.maplibre.android.geometry.LatLngBounds
import java.io.Closeable
import java.io.File

// The map supplements this ranked list with spatial representatives.
internal const val SEARCH_RESULT_LIMIT = 30

internal class Region(
    val info: RegionInfo,
    val bounds: LatLngBounds,
    val style: String,
    val markers: JSONObject,
    private val directory: File,
    private val reader: NativeRegion,
    val routing: Routing?,
) : Closeable {
    val id get() = info.regionId

    suspend fun search(query: String, center: Coordinates, limit: Int): List<SearchResult> =
        search(query, center, limit, UserData.current())

    suspend fun search(
        query: String, center: Coordinates, limit: Int, user: NativeUserData?, area: SearchArea? = null,
    ): List<SearchResult> =
        withContext(Dispatchers.IO) {
            require(limit >= 0)
            reader.search(query, center, limit.toUInt(), user, area)
        }

    suspend fun lookup(featureId: Long): FeatureInfo? = withContext(Dispatchers.IO) {
        reader.lookup(featureId)
    }

    suspend fun savedAddress(featureId: Long): SearchResult? = withContext(Dispatchers.IO) {
        reader.savedAddress(featureId)
    }

    override fun close() {
        try {
            routing?.close()
        } finally {
            reader.close()
        }
    }

    // The debug installer retains the previous map until MapLibre is ready.
    fun confirmInstall() {
        File(directory, ".pending").delete()
    }
}

// Open on a worker thread. Rust owns the catalog and validates the package;
// MapLibre reads the two local tile archives directly.
internal fun Context.loadRegion(theme: String): Region? {
    val root = File(noBackupFilesDir, "regions")
    val current = File(root, "current")
    if (!current.exists()) return null
    val slot = current.readText().trim()
    require(slot.matches(Regex("[0-9a-f]{32}"))) { "Invalid region pointer" }
    val directory = File(root, slot)
    val style = JSONObject(assets.open("styles/$theme.json").bufferedReader().use { it.readText() })
    val markers = JSONObject(assets.open("places/markers.json").bufferedReader().use { it.readText() })
    val sources = style.getJSONObject("sources")
    for (name in listOf("basemap", "places")) {
        val archive = File(directory, "$name.pmtiles")
        sources.getJSONObject(name).put("url", "pmtiles://${Uri.fromFile(archive)}")
    }
    val reader = NativeRegion.open(directory.absolutePath)
    try {
        val info = reader.info()
        val bounds = LatLngBounds.from(info.north, info.east, info.south, info.west)
        val routing = if (info.hasRouting) Routing(File(directory, "routing.tar"), cacheDir) else null
        return Region(info, bounds, style.toString(), markers, directory, reader, routing)
    } catch (error: Throwable) {
        reader.close()
        throw error
    }
}
