package app.rowanmaps

import android.Manifest.permission.ACCESS_COARSE_LOCATION
import android.Manifest.permission.ACCESS_FINE_LOCATION
import android.content.res.Configuration
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.doOnLayout
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style

class MainActivity : ComponentActivity() {
    private lateinit var mapView: MapView
    private var message by mutableStateOf<String?>(null)
    private var selection by mutableStateOf<MapSelection?>(null)
    private var mapLoaded by mutableStateOf(false)
    private var location by mutableStateOf<MapLocation?>(null)
    private val requestLocation = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        if (hasLocationPermission()) location?.locate()
        else Toast.makeText(this, "Нет доступа к местоположению. Разрешите его в настройках приложения.", Toast.LENGTH_LONG).show()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        UserData.initialize(applicationContext)
        MapLibre.getInstance(this)
        mapView = MapView(this)
        mapView.onCreate(null)
        mapView.addOnDidFailLoadingMapListener { error ->
            Log.e("RowanMaps", error)
            message = "Не удалось открыть карту"
        }
        val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        val theme = if (night == Configuration.UI_MODE_NIGHT_YES) "dark" else "light"
        lifecycleScope.launch(Dispatchers.IO) {
            val result = runCatching { loadRegion(theme) }
            // Own the handle here even if the activity is destroyed during open.
            result.getOrNull().use { region ->
                withContext(Dispatchers.Main) {
                    if (region != null) {
                        mapView.getMapAsync { map ->
                            mapView.doOnLayout { configureMap(map, region) }
                        }
                    } else if (result.isFailure) {
                        Log.e("RowanMaps", "Cannot read region", result.exceptionOrNull())
                        message = "Не удалось прочитать карту. Установите регион заново."
                    } else {
                        message = "Карта не установлена. Установите регион и откройте приложение снова."
                    }
                }
                if (region != null) awaitCancellation()
            }
        }

        setContent {
            var showCredit by rememberSaveable { mutableStateOf(true) }
            var searching by rememberSaveable { mutableStateOf(false) }
            val accessibility = LocalAccessibilityManager.current
            val picker = selection
            val planning = picker?.planning == true
            LaunchedEffect(searching, picker?.selected, planning, location) {
                location?.setBrowsing(searching || picker?.selected != null || planning)
            }
            // OSMF allows startup attribution to fade after five seconds or
            // on map interaction. Keep the licence available in Settings.
            LaunchedEffect(picker, picker?.selected, showCredit) {
                if (picker == null || !showCredit) return@LaunchedEffect
                if (picker.selected != null) {
                    showCredit = false
                    return@LaunchedEffect
                }
                val timeout = accessibility?.calculateRecommendedTimeoutMillis(
                    5_000L, containsText = true, containsControls = true,
                ) ?: 5_000L
                lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                    delay(timeout)
                    showCredit = false
                }
            }
            Box(Modifier.fillMaxSize()) {
                AndroidView(factory = { mapView }, modifier = Modifier.fillMaxSize())
                picker?.takeUnless { planning }?.let {
                    SelectionOverlay(it, searching) {
                        it.clear()
                        searching = false
                    }
                }
                // A restored search can precede MapLibre's sprite atlas after
                // rotation. Wait for the map before caching category icons.
                if (searching && picker != null && mapLoaded) {
                    SearchFlow(picker) { searching = false }
                } else if (!planning && picker?.selected == null) {
                    MapControls(picker, theme == "dark", showCredit, location, onLocate = {
                        if (hasLocationPermission()) location?.locate()
                        else requestLocation.launch(arrayOf(ACCESS_COARSE_LOCATION, ACCESS_FINE_LOCATION))
                    }) {
                        picker?.clear()
                        searching = true
                    }
                }
                if (picker != null && planning) {
                    RoutePlanner(picker, location) {
                        if (!hasLocationPermission()) {
                            requestLocation.launch(arrayOf(ACCESS_COARSE_LOCATION, ACCESS_FINE_LOCATION))
                        }
                    }
                }
                message?.let {
                    BasicText(
                        it,
                        Modifier.align(Alignment.Center).padding(24.dp)
                            .background(Color.White, RoundedCornerShape(12.dp)).padding(16.dp),
                        style = TextStyle(color = Color.Black, fontSize = 16.sp),
                    )
                }
            }
        }
    }

    private fun configureMap(map: MapLibreMap, region: Region) {
        map.uiSettings.apply {
            isLogoEnabled = false
            isAttributionEnabled = false
            isCompassEnabled = false
            isQuickZoomGesturesEnabled = true
            isTiltGesturesEnabled = false
        }
        map.setLatLngBoundsForCameraTarget(region.bounds)
        map.setMaxZoomPreference(18.0)
        val minZoom = map.getCameraForLatLngBounds(region.bounds, IntArray(4))
            ?.zoom?.coerceIn(0.0, 18.0) ?: 0.0
        map.setMinZoomPreference(minZoom)
        val camera = getSharedPreferences("camera", MODE_PRIVATE)
        val key = region.id
        val center = region.bounds.center
        val saved = LatLng(
            camera.getFloat("$key.latitude", center.latitude.toFloat()).toDouble(),
            camera.getFloat("$key.longitude", center.longitude.toFloat()).toDouble(),
        )
        map.cameraPosition = CameraPosition.Builder()
            .target(if (region.bounds.contains(saved)) saved else center)
            .zoom(camera.getFloat("$key.zoom", 14.4f).toDouble().coerceIn(minZoom, 18.0))
            .bearing(camera.getFloat("$key.bearing", 0f).toDouble())
            .build()
        map.addOnCameraIdleListener {
            if (!lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) || location?.following == true) {
                return@addOnCameraIdleListener
            }
            val position = map.cameraPosition
            position.target?.let { center ->
                camera.edit()
                    .putFloat("$key.latitude", center.latitude.toFloat())
                    .putFloat("$key.longitude", center.longitude.toFloat())
                    .putFloat("$key.zoom", position.zoom.toFloat())
                    .putFloat("$key.bearing", position.bearing.toFloat())
                    .apply()
            }
        }
        mapView.addOnDidFinishLoadingMapListener {
            mapLoaded = true
            if (message == null) lifecycleScope.launch(Dispatchers.IO) { region.confirmInstall() }
        }
        map.setStyle(Style.Builder().fromJson(region.style)) { style ->
            val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
            val picker = MapSelection(map, style, region, lifecycleScope,
                night == Configuration.UI_MODE_NIGHT_YES, resources.displayMetrics.density)
            selection = picker
            location = MapLocation(this, picker, style, camera)
            map.addOnMapClickListener(picker::tap)
            map.addOnMapLongClickListener(picker::longPress)
        }
    }

    override fun onStart() {
        super.onStart()
        mapView.onStart()
    }

    override fun onResume() {
        super.onResume()
        mapView.onResume()
    }

    override fun onPause() {
        mapView.onPause()
        super.onPause()
    }

    override fun onStop() {
        mapView.onStop()
        super.onStop()
    }

    override fun onDestroy() {
        mapView.onDestroy()
        super.onDestroy()
    }
}
