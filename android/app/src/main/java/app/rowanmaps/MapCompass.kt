package app.rowanmaps

import android.hardware.GeomagneticField
import android.hardware.Sensor
import android.hardware.SensorManager
import android.location.Location
import org.maplibre.android.location.CompassEngine
import org.maplibre.android.location.CompassListener
import org.maplibre.android.location.OnLocationCameraTransitionListener
import kotlin.math.abs

internal class HeadingFilter {
    var heading: Float? = null
        private set

    fun update(magnetic: Float, declination: Float): Float? {
        val next = (magnetic + declination).mod(360f)
        if (!next.isFinite()) return null
        heading?.let {
            // Compare against the last published value so slow turns accumulate.
            if (abs((next - it + 540f) % 360f - 180f) < 1.5f) return null
        }
        heading = next
        return next
    }
}

// Keep MapLibre's sensor fusion, screen rotation handling and shortest-arc
// animations. Correct magnetic north and suppress small changes before rendering.
internal class MapCompass(private val source: CompassEngine) :
    CompassEngine, CompassListener, OnLocationCameraTransitionListener {
    private val listeners = mutableSetOf<CompassListener>()
    private var filter = HeadingFilter()
    private var declination = 0f
    private var refresh = false

    fun setPosition(location: Location) {
        declination = GeomagneticField(location.latitude.toFloat(), location.longitude.toFloat(),
            location.altitude.toFloat(), System.currentTimeMillis()).declination
    }

    override fun addCompassListener(listener: CompassListener) {
        if (listeners.add(listener) && listeners.size == 1) source.addCompassListener(this)
    }

    override fun removeCompassListener(listener: CompassListener) {
        if (listeners.remove(listener) && listeners.isEmpty()) {
            source.removeCompassListener(this)
            filter = HeadingFilter()
        }
    }

    override fun onCompassChanged(heading: Float) {
        val value = filter.update(heading, declination) ?: filter.heading?.takeIf { refresh } ?: return
        refresh = false
        listeners.forEach { it.onCompassChanged(value) }
    }

    override fun onCompassAccuracyChange(status: Int) {
        listeners.forEach { it.onCompassAccuracyChange(status) }
    }

    // On resume the first reading may arrive during the camera transition.
    // MapLibre resets its animators after this callback. Forward the next
    // sensor reading even if the device has not moved in the meantime.
    override fun onLocationCameraTransitionFinished(mode: Int) {
        refresh = true
    }

    override fun onLocationCameraTransitionCanceled(mode: Int) = Unit

    override fun getLastHeading() = filter.heading ?: 0f
    override fun getLastAccuracySensorStatus() = source.lastAccuracySensorStatus
}

internal fun SensorManager.hasCompass() =
    getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR) != null ||
        (getDefaultSensor(Sensor.TYPE_ACCELEROMETER) != null && getDefaultSensor(Sensor.TYPE_MAGNETIC_FIELD) != null)
