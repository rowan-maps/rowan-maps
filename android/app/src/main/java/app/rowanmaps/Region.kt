package app.rowanmaps

import android.content.Context
import android.net.Uri
import org.json.JSONObject
import org.maplibre.android.geometry.LatLngBounds
import java.io.File

internal class Region(
    val id: String,
    val bounds: LatLngBounds,
    val style: String,
    private val directory: File,
) {
    // The debug installer retains the previous map until MapLibre is ready.
    fun confirmInstall() {
        File(directory, ".pending").delete()
    }
}

// The installer verifies SHA-256 before switching the pointer. Startup only
// reads the manifest and file sizes, never the full archives.
internal fun Context.loadRegion(theme: String): Region? {
    val root = File(noBackupFilesDir, "regions")
    val current = File(root, "current")
    if (!current.exists()) return null
    val slot = current.readText().trim()
    require(slot.matches(Regex("[0-9a-f]{32}"))) { "Invalid region pointer" }
    val directory = File(root, slot)
    val manifest = JSONObject(File(directory, "manifest.json").readText())
    require(manifest.getInt("format_version") == 1) { "Unsupported region format" }
    val id = manifest.getString("region_id")
    require(id.isNotBlank())
    val coordinates = manifest.getJSONArray("bounds")
    require(coordinates.length() == 4)
    val west = coordinates.getDouble(0)
    val south = coordinates.getDouble(1)
    val east = coordinates.getDouble(2)
    val north = coordinates.getDouble(3)
    require(west >= -180 && west < east && east <= 180 && south >= -90 && south < north && north <= 90)
    val files = manifest.getJSONObject("files")
    for (name in listOf("basemap.pmtiles", "places.pmtiles", "features.sqlite")) {
        val file = File(directory, name)
        val size = files.getJSONObject(name).getLong("size_bytes")
        require(size > 0 && file.isFile && file.length() == size) { "Missing or incomplete $name" }
    }

    val style = JSONObject(assets.open("styles/$theme.json").bufferedReader().use { it.readText() })
    val sources = style.getJSONObject("sources")
    for (name in listOf("basemap", "places")) {
        val archive = File(directory, "$name.pmtiles")
        sources.getJSONObject(name).put("url", "pmtiles://${Uri.fromFile(archive)}")
    }
    return Region(id, LatLngBounds.from(north, east, south, west), style.toString(), directory)
}
