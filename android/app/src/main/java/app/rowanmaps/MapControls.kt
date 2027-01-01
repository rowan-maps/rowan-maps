package app.rowanmaps

import android.content.Context
import android.widget.Toast
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.Surface
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.edit
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.maps.MapLibreMap

@Composable
internal fun MapControls(
    picker: MapSelection?, dark: Boolean, showCredit: Boolean, location: MapLocation?,
    onLocate: () -> Unit, onSearch: () -> Unit,
) {
    val map = picker?.map
    val context = LocalContext.current
    val preferences = remember { context.getSharedPreferences("controls", Context.MODE_PRIVATE) }
    var showZoom by remember { mutableStateOf(preferences.getBoolean("zoom", true)) }
    var settings by rememberSaveable { mutableStateOf(false) }
    val surface = if (dark) Color(0xff202939) else Color.White
    val ink = if (dark) Color(0xffedf2fa) else Color(0xff202939)
    val accent = if (dark) Color(0xffff9574) else Color(0xffcf4025)
    fun preview(label: String) {
        Toast.makeText(context, "$label — в разработке", Toast.LENGTH_SHORT).show()
    }

    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val compact = maxHeight < 400.dp
        val barHeight = if (compact) 54.dp else 62.dp
        val bottom = if (compact) 6.dp else 14.dp
        AnimatedVisibility(
            visible = showCredit && map != null,
            modifier = Modifier.align(Alignment.BottomStart).padding(start = 14.dp, bottom = bottom + barHeight + 10.dp),
            enter = EnterTransition.None,
            exit = fadeOut(),
        ) {
            BasicText(
                "© OpenStreetMap",
                Modifier.background(surface.copy(alpha = 0.92f), RoundedCornerShape(6.dp))
                    .clickable { context.openMapLicence() }
                    .padding(horizontal = 7.dp, vertical = 4.dp),
                style = TextStyle(ink, 12.sp),
            )
        }
        if (map != null) {
            CameraControls(
                map, showZoom, compact, surface, ink, accent,
                Modifier.align(Alignment.BottomEnd)
                    .padding(end = 14.dp, bottom = bottom + barHeight + if (compact) 8.dp else 22.dp),
                onLayers = { preview("Слои карты") },
                onLocate = onLocate,
                locating = location?.waiting == true,
                following = location?.following == true,
            )
        }
        Surface(
            modifier = Modifier.align(Alignment.BottomCenter).padding(horizontal = 14.dp)
                .padding(bottom = bottom).widthIn(max = 540.dp).fillMaxWidth().height(barHeight),
            shape = RoundedCornerShape(28.dp), color = surface, shadowElevation = 6.dp,
        ) {
            Row(Modifier.padding(end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(
                    Modifier.weight(1f).fillMaxHeight()
                        .clickable(enabled = picker != null, role = Role.Button, onClick = onSearch)
                        .padding(start = 18.dp, end = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CardIcon(Glyph.Search, accent, Modifier.size(24.dp))
                    BasicText(
                        "Искать на карте", Modifier.padding(start = 12.dp),
                        style = TextStyle(ink.copy(alpha = 0.68f), 17.sp, FontWeight.Medium),
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
                Spacer(Modifier.size(1.dp, 24.dp).background(ink.copy(alpha = 0.12f)))
                Control("Закладки", Glyph.Bookmark, ink) { preview("Закладки") }
                Control("Настройки", Glyph.Settings, ink) { settings = true }
            }
        }
    }
    if (settings) {
        MapSettings(dark, picker?.region?.info, showZoom, onZoomChange = {
            showZoom = it
            preferences.edit { putBoolean("zoom", it) }
        }, onDismiss = { settings = false })
    }
}

@Composable
internal fun CameraControls(
    map: MapLibreMap,
    showZoom: Boolean,
    compact: Boolean,
    surface: Color,
    ink: Color,
    accent: Color,
    modifier: Modifier,
    onLayers: (() -> Unit)? = null,
    onLocate: (() -> Unit)? = null,
    locating: Boolean = false,
    following: Boolean = false,
    beforeZoomOut: () -> Unit = {},
) {
    var bearing by remember(map) { mutableFloatStateOf(map.cameraPosition.bearing.toFloat()) }
    val maxZoom = remember(map) { map.maxZoomLevel }
    val minZoom = remember(map) { map.minZoomLevel }
    var zoomIn by remember(map) { mutableStateOf(map.cameraPosition.zoom < maxZoom) }
    var zoomOut by remember(map) { mutableStateOf(map.cameraPosition.zoom > minZoom) }
    fun zoomBy(delta: Double) {
        if (following) {
            map.locationComponent.zoomWhileTracking((map.cameraPosition.zoom + delta).coerceIn(minZoom, maxZoom), 200)
        } else {
            map.easeCamera(CameraUpdateFactory.zoomBy(delta), 200)
        }
    }
    DisposableEffect(map) {
        val listener = MapLibreMap.OnCameraMoveListener {
            val camera = map.cameraPosition
            bearing = camera.bearing.toFloat()
            zoomIn = camera.zoom < maxZoom
            zoomOut = camera.zoom > minZoom
        }
        map.addOnCameraMoveListener(listener)
        onDispose { map.removeOnCameraMoveListener(listener) }
    }
    Column(
        modifier, horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(if (compact) 6.dp else 16.dp),
    ) {
        val rotated = bearing in 1f..359f
        if (rotated) {
            Surface(shape = CircleShape, color = surface, shadowElevation = 4.dp) {
                Control("На север", Glyph.North, accent, angle = -bearing) {
                    // Unlike resetNorth(), a camera update also notifies the
                    // listeners that refresh controls and persist the bearing.
                    map.easeCamera(CameraUpdateFactory.bearingTo(0.0), 250)
                }
            }
        }
        if (onLayers != null && (!compact || !rotated)) {
            Surface(shape = CircleShape, color = surface, shadowElevation = 4.dp) {
                Control("Слои карты", Glyph.Layers, ink, onClick = onLayers)
            }
        }
        if (showZoom) {
            Surface(shape = RoundedCornerShape(24.dp), color = surface, shadowElevation = 4.dp) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Control("Увеличить масштаб", Glyph.Plus, ink, enabled = zoomIn) {
                        zoomBy(1.0)
                    }
                    Spacer(Modifier.size(26.dp, 1.dp).background(ink.copy(alpha = 0.13f)))
                    Control("Уменьшить масштаб", Glyph.Minus, ink, enabled = zoomOut) {
                        beforeZoomOut()
                        zoomBy(-1.0)
                    }
                }
            }
        }
        if (onLocate != null) {
            Surface(shape = CircleShape, color = surface, shadowElevation = 4.dp) {
                Box(contentAlignment = Alignment.Center) {
                    Control("Моё положение", Glyph.Locate, if (following) Color(0xff2879f6) else accent,
                        enabled = !locating, onClick = onLocate)
                    if (locating) CircularProgressIndicator(Modifier.size(39.dp), color = accent, strokeWidth = 2.dp)
                }
            }
        }
    }
}

@Composable
private fun Control(
    label: String, icon: Glyph, color: Color, enabled: Boolean = true,
    angle: Float = 0f, onClick: () -> Unit,
) {
    val locate = icon == Glyph.Locate
    Box(
        Modifier.size(if (locate) 52.dp else 48.dp).clip(CircleShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        CardIcon(icon, if (enabled) color else color.copy(alpha = 0.32f),
            Modifier.size(if (locate) 25.dp else 23.dp).rotate(angle), filled = locate)
    }
}
