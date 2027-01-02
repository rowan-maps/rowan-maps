package app.rowanmaps

import app.rowanmaps.core.Route
import app.rowanmaps.core.RouteRequest
import app.rowanmaps.core.routeRequest
import app.rowanmaps.core.routeResult
import com.valhalla.valhalla.Valhalla
import java.io.Closeable
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.withContext
import org.json.JSONObject

// One native actor per installed region. Rust owns the routing contract.
internal class Routing(private val graph: File, private val cache: File) : Closeable {
    @OptIn(ExperimentalCoroutinesApi::class)
    private val dispatcher = Dispatchers.IO.limitedParallelism(1)
    private var engine: Valhalla? = null
    private var closed = false

    suspend fun route(request: RouteRequest): Route = withContext(dispatcher) {
        val json = routeRequest(request)
        val actor = synchronized(this@Routing) {
            check(!closed) { "Routing region is closed" }
            engine ?: open().also { engine = it }
        }
        // Valhalla Mobile serializes native calls against close().
        routeResult(request, actor.routeRaw(json))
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
        config.getJSONObject("service_limits").put("allow_hard_exclusions", true)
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
