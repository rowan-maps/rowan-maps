package app.rowanmaps

import com.valhalla.valhalla.Valhalla
import java.io.Closeable
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.withContext
import org.json.JSONObject

// Keep the native actor local to one installed region. Requests and responses
// cross this adapter as Valhalla JSON, without a second set of Kotlin models.
internal class Routing(private val graph: File, private val cache: File) : Closeable {
    @OptIn(ExperimentalCoroutinesApi::class)
    private val dispatcher = Dispatchers.IO.limitedParallelism(1)
    private var engine: Valhalla? = null
    private var closed = false

    suspend fun route(request: String): String = withContext(dispatcher) {
        val actor = synchronized(this@Routing) {
            check(!closed) { "Routing region is closed" }
            engine ?: open().also { engine = it }
        }
        // Valhalla Mobile serializes native calls against close().
        actor.routeRaw(request)
    }

    private fun open(): Valhalla {
        val defaults = checkNotNull(Valhalla::class.java.getResourceAsStream("default.json"))
        val config = defaults.bufferedReader().use { JSONObject(it.readText()) }
        config.getJSONObject("mjolnir").apply {
            put("tile_extract", graph.absolutePath)
            put("tile_dir", "")
            remove("tile_url")
            remove("traffic_extract")
        }
        config.getJSONObject("thor").put("clear_reserved_memory", true)
        val file = File.createTempFile("valhalla-", ".json", cache)
        try {
            file.writeText(config.toString())
            // The constructor reads the configuration synchronously.
            return Valhalla(file.absolutePath)
        } finally {
            file.delete()
        }
    }

    @Synchronized
    override fun close() {
        closed = true
        engine?.close()
        engine = null
    }
}
