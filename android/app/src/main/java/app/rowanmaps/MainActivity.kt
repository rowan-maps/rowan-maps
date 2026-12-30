package app.rowanmaps

import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView

class MainActivity : ComponentActivity() {
    private lateinit var mapView: MapView
    private var loadingFailed by mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        MapLibre.getInstance(this)
        mapView = MapView(this)
        mapView.onCreate(null)
        mapView.addOnDidFailLoadingMapListener { loadingFailed = true }
        mapView.getMapAsync { configureMap(it) }

        setContent {
            val browser = LocalUriHandler.current
            Box(Modifier.fillMaxSize()) {
                AndroidView(factory = { mapView }, modifier = Modifier.fillMaxSize())
                if (loadingFailed) {
                    BasicText(
                        "Не удалось открыть карту Петербурга",
                        Modifier.align(Alignment.Center).background(Color.White).padding(16.dp),
                    )
                }
                BasicText(
                    "© OpenStreetMap contributors · BBBike",
                    Modifier.align(Alignment.BottomStart)
                        .navigationBarsPadding().padding(8.dp)
                        .background(Color.White.copy(alpha = 0.9f), RoundedCornerShape(6.dp))
                        .clickable { browser.openUri("https://www.openstreetmap.org/copyright") }
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                    style = TextStyle(color = Color.Black, fontSize = 11.sp),
                )
            }
        }
    }

    private fun configureMap(map: MapLibreMap) {
        map.uiSettings.apply {
            isLogoEnabled = false
            isAttributionEnabled = false
            isCompassEnabled = false
            isTiltGesturesEnabled = false
        }
        map.setLatLngBoundsForCameraTarget(LatLngBounds.from(60.071, 30.63, 59.796, 30.042))
        map.setMinZoomPreference(11.0)
        map.setMaxZoomPreference(18.0)
        val camera = getSharedPreferences("camera", MODE_PRIVATE)
        map.cameraPosition = CameraPosition.Builder()
            .target(LatLng(
                camera.getFloat("latitude", 59.9395f).toDouble(),
                camera.getFloat("longitude", 30.314f).toDouble(),
            ))
            .zoom(camera.getFloat("zoom", 14.4f).toDouble())
            .bearing(camera.getFloat("bearing", 0f).toDouble())
            .build()
        map.addOnCameraIdleListener {
            val position = map.cameraPosition
            position.target?.let { center ->
                camera.edit()
                    .putFloat("latitude", center.latitude.toFloat())
                    .putFloat("longitude", center.longitude.toFloat())
                    .putFloat("zoom", position.zoom.toFloat())
                    .putFloat("bearing", position.bearing.toFloat())
                    .apply()
            }
        }
        val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        val style = if (night == Configuration.UI_MODE_NIGHT_YES) "dark" else "light"
        map.setStyle("asset://styles/$style.json") { loadingFailed = false }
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
