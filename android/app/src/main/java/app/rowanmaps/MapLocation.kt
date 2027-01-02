package app.rowanmaps

import android.Manifest.permission.ACCESS_COARSE_LOCATION
import android.Manifest.permission.ACCESS_FINE_LOCATION
import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.hardware.SensorManager
import android.location.Location
import android.location.LocationManager
import android.os.Build
import android.os.Looper
import android.os.SystemClock
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.core.location.LocationListenerCompat
import androidx.core.location.LocationManagerCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.location.LocationComponentActivationOptions
import org.maplibre.android.location.LocationComponentOptions
import org.maplibre.android.location.OnCameraTrackingChangedListener
import org.maplibre.android.location.modes.CameraMode
import org.maplibre.android.location.modes.RenderMode
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.Style
import java.util.concurrent.TimeUnit

internal fun Context.hasLocationPermission() =
    checkSelfPermission(ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

internal fun resumeFollowing(following: Boolean, paused: Long, now: Long) =
    following || paused == 0L || now - paused > TimeUnit.DAYS.toMillis(1)

internal fun resumeHeading(following: Boolean, heading: Boolean, paused: Long, now: Long) =
    following && heading && paused > 0 && now - paused in 0..TimeUnit.DAYS.toMillis(1)

// Android throttles approximate updates to roughly one per ten minutes.
private fun fixLifetime(approximate: Boolean) = if (approximate) 600_000L else 60_000L

internal fun Location.usableFix(now: Long, previous: Location?, approximate: Boolean = false): Boolean {
    if (!hasAccuracy() || !accuracy.isFinite() || accuracy < 0 ||
        now - elapsedRealtimeNanos !in 0..TimeUnit.MILLISECONDS.toNanos(fixLifetime(approximate))) return false
    if (previous == null) return true
    val elapsed = elapsedRealtimeNanos - previous.elapsedRealtimeNanos
    return elapsed >= 0 && (accuracy <= previous.accuracy + 50 || elapsed > TimeUnit.SECONDS.toNanos(15))
}

// Android supplies fixes only while the activity is resumed. MapLibre renders
// the dot and accuracy radius, but never starts a second location provider.
internal class MapLocation(
    private val context: ComponentActivity,
    private val picker: MapSelection,
    private val style: Style,
    private val camera: SharedPreferences,
) : DefaultLifecycleObserver, LocationListenerCompat {
    private val manager = checkNotNull(context.getSystemService(LocationManager::class.java))
    private val component = picker.map.locationComponent
    private val key = picker.region.id
    private var active = false
    private var browsing = false
    private var approximate = false
    private var requested = false
    private var pending = false
    private var resumeZoom: Double? = null
    private var restoreHeading = false
    private var compass: MapCompass? = null
    var headingUp by mutableStateOf(false)
        private set
    // Navigation needs the timestamp and accuracy even when coordinates repeat.
    private val latest = MutableStateFlow<Location?>(null)
    val fixes = latest.asStateFlow()
    private var expiry: Job? = null
    private var timeout: Job? = null
    var following by mutableStateOf(false)
        private set
    var waiting by mutableStateOf(false)
        private set

    init {
        picker.map.addOnCameraMoveStartedListener { reason ->
            if (reason == MapLibreMap.OnCameraMoveStartedListener.REASON_API_GESTURE) browse()
        }
        context.lifecycle.addObserver(this)
    }

    private fun notify(text: String) = Toast.makeText(context, text, Toast.LENGTH_SHORT).show()

    override fun onResume(owner: LifecycleOwner) {
        active = true
        if (!context.hasLocationPermission()) return
        val wasFollowing = camera.getBoolean("$key.follow", false)
        val paused = camera.getLong("$key.paused", 0L)
        val now = System.currentTimeMillis()
        restoreHeading = !requested && resumeHeading(wasFollowing, camera.getBoolean("$key.heading", false), paused, now)
        resumeZoom = if (wasFollowing && !requested) camera.getFloat("$key.followZoom", 15f).toDouble() else null
        pending = requested || !browsing && resumeFollowing(wasFollowing, paused, now)
        start()
    }

    override fun onPause(owner: LifecycleOwner) {
        active = false
        camera.edit {
            putLong("$key.paused", System.currentTimeMillis())
            putBoolean("$key.follow", following || pending)
            putBoolean("$key.heading", headingUp || (pending && restoreHeading))
            if (following) putFloat("$key.followZoom", picker.map.cameraPosition.zoom.toFloat())
        }
        manager.removeUpdates(this)
        browse()
        hide()
    }

    fun setBrowsing(value: Boolean) {
        browsing = value
        if (value) browse()
    }

    private fun browse() {
        pending = false
        restoreHeading = false
        requested = false
        waiting = false
        timeout?.cancel()
        if (following) component.cameraMode = CameraMode.NONE
        following = false
        headingUp = false
    }

    fun locate() {
        if (following) {
            if (!headingUp && compass == null) {
                notify("На устройстве нет компаса")
                return
            }
            follow(!headingUp, null)
            return
        }
        resumeZoom = null
        restoreHeading = false
        requested = true
        pending = true
        if (active) start()
    }

    private fun follow(rotate: Boolean, zoom: Double?) {
        val mode = if (rotate) CameraMode.TRACKING_COMPASS else CameraMode.TRACKING
        val bearing = if (rotate) compass?.lastHeading?.toDouble() else 0.0
        // MapLibre applies the transition bearing only on entry into tracking.
        if (following) component.cameraMode = CameraMode.NONE
        component.setCameraMode(mode, 350L, zoom, bearing, 0.0, if (rotate) compass else null)
    }

    @SuppressLint("MissingPermission")
    private fun start() {
        if (!context.hasLocationPermission()) return
        if (!LocationManagerCompat.isLocationEnabled(manager)) {
            if (requested) notify("Включите геолокацию в настройках устройства")
            browse()
            hide()
            return
        }
        if (requested) {
            waiting = true
            timeout?.cancel()
            timeout = context.lifecycleScope.launch {
                delay(20_000)
                if (waiting) {
                    notify("Не удалось определить местоположение. Попробуйте ещё раз.")
                    browse()
                }
            }
        }
        approximate = context.checkSelfPermission(ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED
        // Register even for temporarily unavailable providers, so a change
        // in provider availability does not require restarting the app.
        val providers = manager.allProviders.filter {
            it == LocationManager.NETWORK_PROVIDER || (!approximate && it == LocationManager.GPS_PROVIDER) ||
                (approximate && Build.VERSION.SDK_INT >= 31 && it == LocationManager.FUSED_PROVIDER)
        }
        try {
            manager.removeUpdates(this)
            for (provider in providers) {
                manager.requestLocationUpdates(provider, 2000L, 0f, this, Looper.getMainLooper())
            }
            val last = providers.filter(manager::isProviderEnabled).mapNotNull(manager::getLastKnownLocation)
                .filter { it.usableFix(SystemClock.elapsedRealtimeNanos(), latest.value, approximate) }
                .minByOrNull { it.accuracy }
            if (last != null) onLocationChanged(last)
        } catch (_: SecurityException) {
            browse()
            hide()
        }
    }

    private fun hide() {
        expiry?.cancel()
        picker.userPosition = null
        latest.value = null
        hideMarker()
    }

    private fun hideMarker() {
        if (component.isLocationComponentActivated && component.isLocationComponentEnabled) {
            component.isLocationComponentEnabled = false
        }
    }

    override fun onProviderDisabled(provider: String) {
        if (!LocationManagerCompat.isLocationEnabled(manager)) {
            browse()
            hide()
        }
    }

    @SuppressLint("MissingPermission")
    override fun onLocationChanged(location: Location) {
        val now = SystemClock.elapsedRealtimeNanos()
        if (!active || !context.hasLocationPermission() || !location.usableFix(now, latest.value, approximate)) return
        val point = LatLng(location.latitude, location.longitude)
        val inside = picker.region.bounds.contains(point)
        if (!inside) {
            if (requested) notify("Вы за пределами установленной карты")
            browse()
            hideMarker()
        }
        // Even outside the installed region the fix is useful for distances.
        latest.value = location
        picker.userPosition = point
        expiry?.cancel()
        expiry = context.lifecycleScope.launch {
            delay(fixLifetime(approximate) - TimeUnit.NANOSECONDS.toMillis(now - location.elapsedRealtimeNanos))
            picker.userPosition = null
            latest.value = null
        }
        if (!inside) return
        if (!component.isLocationComponentActivated) {
            val blue = 0xff2879f6.toInt()
            val options = LocationComponentOptions.builder(context)
                .foregroundTintColor(blue).backgroundTintColor(android.graphics.Color.WHITE)
                .accuracyColor(blue).accuracyAlpha(0.16f)
                .bearingDrawable(R.drawable.location_sector).bearingOnTop(false)
                .compassAnimationEnabled(true)
                .enableStaleState(true).staleStateTimeout(fixLifetime(approximate)).build()
            component.activateLocationComponent(LocationComponentActivationOptions.builder(context, style)
                .useDefaultLocationEngine(false).locationComponentOptions(options).build())
            if (context.getSystemService(SensorManager::class.java)?.hasCompass() == true) {
                component.compassEngine?.let { source ->
                    val engine = MapCompass(source)
                    compass = engine
                    component.compassEngine = engine
                    component.renderMode = RenderMode.COMPASS
                }
            }
            component.addOnCameraTrackingChangedListener(object : OnCameraTrackingChangedListener {
                override fun onCameraTrackingChanged(mode: Int) {
                    following = mode != CameraMode.NONE
                    headingUp = mode == CameraMode.TRACKING_COMPASS
                }
                override fun onCameraTrackingDismissed() {
                    following = false
                    headingUp = false
                }
            })
        }
        compass?.setPosition(location)
        if (!component.isLocationComponentEnabled) component.isLocationComponentEnabled = true
        component.forceLocationUpdate(location)
        if (pending && !browsing && picker.selected == null) {
            val zoom = resumeZoom ?: if (location.accuracy > 500) 12.0 else maxOf(15.0, picker.map.cameraPosition.zoom)
            follow(restoreHeading && compass != null, zoom)
        }
        pending = false
        requested = false
        waiting = false
        timeout?.cancel()
    }
}
