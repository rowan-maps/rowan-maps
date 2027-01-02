package app.rowanmaps

import android.location.Location
import android.os.SystemClock
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.NativeNavigation
import app.rowanmaps.core.NavigationProgress
import app.rowanmaps.core.NavigationStatus
import app.rowanmaps.core.Route
import app.rowanmaps.core.RouteException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

internal data class LiveNavigation(
    val progress: NavigationProgress? = null,
    val stale: Boolean = true,
    val failed: Boolean = false,
) {
    val arrived get() = progress?.status == NavigationStatus.ARRIVED
    val notice get() = when {
        failed -> "Ошибка навигации"
        stale -> "Ждём сигнал GPS"
        progress?.status == NavigationStatus.OFF_ROUTE -> "Вне маршрута"
        progress?.status == NavigationStatus.UNCERTAIN -> "Уточняем позицию"
        else -> null
    }
}

// The map may show an older fix, but navigation must not treat it as current.
private const val SIGNAL_TIMEOUT_MS = 10_000L

@Composable
internal fun liveNavigation(route: Route, fixes: StateFlow<Location?>): LiveNavigation {
    val state by produceState(LiveNavigation(), route, fixes) {
        withContext(Dispatchers.Default) {
            try {
                NativeNavigation(route).use { session ->
                    fixes.collectLatest { fix ->
                        if (value.arrived) return@collectLatest
                        val timestamp = (fix?.elapsedRealtimeNanos ?: 0L) / 1_000_000
                        val age = SystemClock.elapsedRealtime() - timestamp
                        if (fix == null || age !in 0L until SIGNAL_TIMEOUT_MS) {
                            value = value.copy(stale = true)
                            return@collectLatest
                        }
                        val progress = session.update(
                            Coordinates((fix.longitude * 1e7).roundToInt(), (fix.latitude * 1e7).roundToInt()),
                            timestamp.toULong(), fix.accuracy.toDouble(),
                            if (fix.hasSpeed()) fix.speed.toDouble() else null,
                        )
                        value = LiveNavigation(progress, stale = false)
                        if (!value.arrived) {
                            delay(SIGNAL_TIMEOUT_MS - age)
                            value = value.copy(stale = true)
                        }
                    }
                }
            } catch (_: RouteException) {
                value = LiveNavigation(failed = true)
            }
        }
    }
    return state
}
