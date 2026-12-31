package app.rowanmaps

import android.graphics.PointF
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.maps.MapLibreMap
import kotlin.math.roundToInt

@Composable
internal fun SelectionOverlay(picker: MapSelection) {
    val selected = picker.selected
    val surface = if (picker.dark) Color(0xff202939) else Color.White
    val ink = if (picker.dark) Color(0xffedf2fa) else Color(0xff202939)
    BackHandler(enabled = selected != null) { picker.clear() }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        AnimatedContent(
            modifier = Modifier.fillMaxSize(),
            targetState = selected?.takeIf { it.hit.shape == Shape.POINT },
            contentKey = { it?.feature?.featureId },
            transitionSpec = { fadeIn(tween(110)) togetherWith fadeOut(tween(130)) },
            label = "Place selection",
        ) { point ->
            if (point != null) {
                val progress by transition.animateFloat({ tween(210) }, label = "Pin growth") {
                    if (it == EnterExitState.Visible) 1f else 0f
                }
                Pin(picker, point, progress, surface, ink)
            }
        }
        if (selected != null) {
            var panelHeight by remember { mutableIntStateOf(0) }
            val height = constraints.maxHeight
            val width = constraints.maxWidth
            val density = LocalDensity.current
            val top = WindowInsets.safeDrawing.getTop(density)
            val pin = selected.hit.shape == Shape.POINT
            LaunchedEffect(selected, panelHeight, height, width, top) {
                if (panelHeight == 0) return@LaunchedEffect
                val map = picker.map
                val p = map.projection.toScreenLocation(selected.anchor)
                val margin = with(density) { (if (pin) 21.dp else 12.dp).toPx() }
                val minY = top + with(density) { (if (pin) 64.dp else 12.dp).toPx() }
                val maxY = height - panelHeight - margin
                if (minY > maxY || width < 2 * margin) return@LaunchedEffect
                val dx = p.x - p.x.coerceIn(margin, width - margin)
                val dy = p.y - p.y.coerceIn(minY, maxY)
                if (dx != 0f || dy != 0f) {
                    val center = map.projection.fromScreenLocation(PointF(width / 2f + dx, height / 2f + dy))
                    map.easeCamera(CameraUpdateFactory.newLatLng(center), 240)
                }
            }
            val listHeight = maxHeight * 0.4f
            Column(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                    .onSizeChanged { panelHeight = it.height }
                    .navigationBarsPadding().padding(start = 12.dp, end = 12.dp, bottom = 40.dp)
                    .shadow(6.dp, RoundedCornerShape(20.dp)).background(surface)
                    .pointerInput(Unit) { detectTapGestures { } },
            ) {
                val multiple = picker.options.size > 1
                Row(
                    Modifier.fillMaxWidth().padding(start = 18.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (multiple) {
                        BasicText("Объекты в этой точке", Modifier.weight(1f),
                            style = TextStyle(ink, 17.sp, FontWeight.SemiBold))
                    } else {
                        ObjectLabel(selected, ink, Modifier.weight(1f).padding(vertical = 4.dp))
                    }
                    Box(
                        Modifier.size(48.dp).clip(CircleShape).clickable { picker.clear() }
                            .semantics { contentDescription = "Закрыть" },
                        contentAlignment = Alignment.Center,
                    ) {
                        BasicText("×", style = TextStyle(ink, 25.sp))
                    }
                }
                if (multiple) key(picker.options) {
                    Column(
                        Modifier.padding(horizontal = 8.dp).padding(bottom = 8.dp)
                            .heightIn(max = listHeight).verticalScroll(rememberScrollState()).selectableGroup(),
                    ) {
                        for (option in picker.options) {
                            val active = option === selected
                            val accent = Color(option.color)
                            Row(
                                Modifier.fillMaxWidth().heightIn(min = 56.dp).clip(RoundedCornerShape(12.dp))
                                    .background(if (active) accent.copy(alpha = 0.14f) else Color.Transparent)
                                    .selectable(active, role = Role.RadioButton) { picker.select(option) }
                                    .padding(horizontal = 12.dp, vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                ObjectLabel(option, ink, Modifier.weight(1f))
                                if (active) {
                                    BasicText("✓", style = TextStyle(lerp(ink, accent, 0.7f), 20.sp, FontWeight.Bold))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ObjectLabel(option: Selection, ink: Color, modifier: Modifier) {
    Column(modifier) {
        BasicText(
            option.title, maxLines = 2, overflow = TextOverflow.Ellipsis,
            style = TextStyle(ink, 17.sp, FontWeight.SemiBold),
        )
        if (option.title != option.kind) {
            BasicText(option.kind, style = TextStyle(ink.copy(alpha = 0.7f), 14.sp))
        }
    }
}

@Composable
private fun Pin(picker: MapSelection, point: Selection, progress: Float, surface: Color, ink: Color) {
    val map = picker.map
    val anchor = point.anchor
    // Long-pressing the active pin changes the panel, not the marker. Keep
    // its original symbol hidden throughout that transition.
    var position by remember(map, anchor) { mutableStateOf(map.projection.toScreenLocation(anchor)) }
    DisposableEffect(map, anchor, point.hit.source, point.hit.tileId) {
        picker.replaceMarker(point.hit, hidden = true)
        val listener = MapLibreMap.OnCameraMoveListener {
            position = map.projection.toScreenLocation(anchor)
        }
        map.addOnCameraMoveListener(listener)
        onDispose {
            map.removeOnCameraMoveListener(listener)
            picker.replaceMarker(point.hit, hidden = false)
        }
    }
    val color = Color(point.color)
    val gestures = Modifier.combinedClickable(
        onClick = picker::clear,
        onLongClickLabel = "Все объекты в этой точке",
        onLongClick = { picker.longPress(anchor) },
    )
    val scale = 0.53f + 0.47f * progress
    val x = position.x.roundToInt()
    val y = position.y.roundToInt()
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val right = x <= constraints.maxWidth / 2
        var labelSize by remember { mutableStateOf(IntSize.Zero) }
        BasicText(
            point.title,
            Modifier.offset {
                val gap = 12.dp.roundToPx()
                IntOffset(if (right) x + gap else x - gap - labelSize.width,
                    y - 28.dp.roundToPx() - labelSize.height / 2)
            }.widthIn(max = maxWidth / 2 - 20.dp).onSizeChanged { labelSize = it }
                .graphicsLayer { alpha = progress }
                .shadow(3.dp, RoundedCornerShape(12.dp)).background(surface)
                .then(gestures).padding(horizontal = 12.dp, vertical = 6.dp),
            style = TextStyle(lerp(ink, color, 0.65f), 15.sp, FontWeight.SemiBold),
            maxLines = 2, overflow = TextOverflow.Ellipsis,
        )
        // Grow from the original circle, lifting its center while the tip stays
        // on the map coordinate. The dot marks the exact location.
        Box(
            Modifier.offset { IntOffset(x - 18.dp.roundToPx(), y - 46.dp.roundToPx()) }
                .size(36.dp, 46.dp).graphicsLayer {
                    transformOrigin = TransformOrigin(0.5f, 1f)
                    scaleX = scale
                    scaleY = scale
                    translationY = 28.dp.toPx() * scale * (1f - progress)
                }.then(gestures),
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val center = size.width / 2
                drawPath(Path().apply {
                    moveTo(center - 8.dp.toPx(), 33.dp.toPx())
                    lineTo(center, 43.dp.toPx())
                    lineTo(center + 8.dp.toPx(), 33.dp.toPx())
                    close()
                }, color, alpha = progress)
                val tip = Offset(center, size.height)
                drawCircle(surface, 3.5.dp.toPx(), tip, progress)
                drawCircle(color, 2.5.dp.toPx(), tip, progress)
            }
            Box(Modifier.size(36.dp).shadow(3.dp, CircleShape).background(color), contentAlignment = Alignment.Center) {
                if (point.icon != null) {
                    Image(point.icon.asImageBitmap(), null, Modifier.size(36.dp).clip(CircleShape).graphicsLayer {
                        scaleX = 1.17f
                        scaleY = 1.17f
                    })
                } else {
                    Box(Modifier.size(13.dp).background(surface, CircleShape))
                }
            }
        }
    }
}
