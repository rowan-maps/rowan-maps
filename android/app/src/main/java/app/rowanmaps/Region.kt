package app.rowanmaps

import android.content.Context
import android.net.Uri
import app.rowanmaps.core.FeatureInfo
import app.rowanmaps.core.NativeRegion
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.maplibre.android.geometry.LatLngBounds
import java.io.Closeable
import java.io.File

internal class Region(
    val id: String,
    val bounds: LatLngBounds,
    val style: String,
    val markers: JSONObject,
    private val directory: File,
    private val reader: NativeRegion,
) : Closeable {
    suspend fun lookup(featureId: Long): FeatureInfo? = withContext(Dispatchers.IO) {
        reader.lookup(featureId)
    }

    override fun close() = reader.close()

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
        return Region(info.regionId, bounds, style.toString(), markers, directory, reader)
    } catch (error: Throwable) {
        reader.close()
        throw error
    }
}
