package app.rowanmaps

import app.rowanmaps.core.Route
import app.rowanmaps.core.RouteRequest
import app.rowanmaps.core.RouteException
import app.rowanmaps.core.RoutePolicy
import app.rowanmaps.core.routeChoices
import app.rowanmaps.core.routeChoicesRequest
import app.rowanmaps.core.routeRequest
import app.rowanmaps.core.routeResult
import com.valhalla.valhalla.Valhalla
import com.valhalla.valhalla.ValhallaException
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
        routeResult(request, runQuery(routeRequest(request)))
    }

    suspend fun choices(request: RouteRequest): List<Route> = withContext(dispatcher) {
        val routes = routeChoices(request, runQuery(routeChoicesRequest(request)))
        // Native alternatives can all use the same toll road (e.g. WHSD).
        if (request.tolls == RoutePolicy.FORBID || routes.any { !it.summary.hasToll }) return@withContext routes
        val free = try {
            route(request.copy(tolls = RoutePolicy.FORBID))
        } catch (_: ValhallaException) {
            null
        } catch (_: RouteException) {
            null
        }
        if (free == null) routes else routes.take(2) + free
    }

    private fun runQuery(json: String): String {
        val actor = synchronized(this) {
            check(!closed) { "Routing region is closed" }
            engine ?: open().also { engine = it }
        }
        // Valhalla Mobile serializes native calls against close().
        return actor.routeRaw(json)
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
