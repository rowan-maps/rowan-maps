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
import androidx.compose.foundation.ScrollState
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
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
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
internal fun SelectionOverlay(picker: MapSelection, searching: Boolean, close: () -> Unit) {
    val selected = picker.selected
    val surface = if (picker.dark) Color(0xff202939) else Color.White
    val ink = if (picker.dark) Color(0xffedf2fa) else Color(0xff202939)
    val listScroll = key(picker.options) { rememberScrollState() }
    BackHandler(enabled = selected != null) { picker.back() }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        AnimatedContent(
            modifier = Modifier.fillMaxSize(),
            targetState = selected?.takeIf { it.hit.shape == Shape.POINT },
            contentKey = { it?.feature?.featureId },
            // Screen coordinates must not move when the target becomes empty.
            transitionSpec = {
                (fadeIn(tween(110)) togetherWith fadeOut(tween(100, delayMillis = 110))).using(null)
            },
            label = "Place selection",
        ) { point ->
            if (point != null) {
                val progress by transition.animateFloat({ tween(210) }, label = "Pin growth") {
                    if (it == EnterExitState.Visible) 1f else 0f
                }
                Pin(picker, point, progress, surface, ink, close)
            }
        }
        if (selected != null) key(selected, picker.showingList) {
            var panelHeight by remember { mutableIntStateOf(0) }
            val height = constraints.maxHeight
            val width = constraints.maxWidth
            val density = LocalDensity.current
            val top = WindowInsets.safeDrawing.getTop(density)
            val pin = selected.hit.shape == Shape.POINT
            LaunchedEffect(selected, panelHeight, height, width, top) {
                if (panelHeight == 0 || selected.keepCamera) return@LaunchedEffect
                val map = picker.map
                val p = map.projection.toScreenLocation(selected.anchor)
                val margin = with(density) { (if (pin) 21.dp else 12.dp).toPx() }
                val minY = top + with(density) { (if (pin) 64.dp else 12.dp).toPx() }
                val bottom = if (picker.showingList) margin else with(density) { 43.dp.toPx() }
                val maxY = height - panelHeight - bottom
                if (minY > maxY || width < 2 * margin) return@LaunchedEffect
                val dx = p.x - p.x.coerceIn(margin, width - margin)
                val dy = p.y - if (selected.centerAboveCard) (minY + maxY) / 2 else p.y.coerceIn(minY, maxY)
                if (dx != 0f || dy != 0f) {
                    val center = map.projection.fromScreenLocation(PointF(width / 2f + dx, height / 2f + dy))
                    map.easeCamera(CameraUpdateFactory.newLatLng(center), 240)
                }
            }
            if (picker.showingList) {
                ObjectList(picker, surface, ink, listScroll) { panelHeight = it }
            } else {
                ObjectCard(picker, selected, surface, ink, searching, close) { panelHeight = it }
            }
        }
    }
}

@Composable
private fun BoxWithConstraintsScope.ObjectList(
    picker: MapSelection,
    surface: Color,
    ink: Color,
    scroll: ScrollState,
    onHeight: (Int) -> Unit,
) {
    val listHeight = maxHeight * 0.4f
    Column(
        Modifier.align(Alignment.BottomCenter).fillMaxWidth()
            .onSizeChanged { onHeight(it.height) }
            .navigationBarsPadding().padding(start = 12.dp, end = 12.dp, bottom = 40.dp)
            .shadow(6.dp, RoundedCornerShape(20.dp)).background(surface)
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        Row(
            Modifier.fillMaxWidth().padding(start = 18.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicText("Объекты в этой точке", Modifier.weight(1f),
                style = TextStyle(ink, 17.sp, FontWeight.SemiBold))
            CardButton("Закрыть", Glyph.Close, ink, picker::clear)
        }
        Column(
            Modifier.padding(horizontal = 8.dp).padding(bottom = 8.dp)
                .heightIn(max = listHeight).verticalScroll(scroll),
        ) {
            for (option in picker.options) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 56.dp).clip(RoundedCornerShape(12.dp))
                        .clickable(onClickLabel = "Открыть карточку") { picker.select(option) }
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (option.icon != null) {
                        Image(option.icon.asImageBitmap(), null, Modifier.size(30.dp))
                    } else {
                        CardIcon(Glyph.Pin, ink.copy(alpha = 0.65f))
                    }
                    ObjectLabel(option, ink, Modifier.weight(1f).padding(horizontal = 12.dp))
                    CardIcon(Glyph.Next, ink.copy(alpha = 0.65f))
                }
            }
        }
    }
}

@Composable
private fun ObjectLabel(option: Selection, ink: Color, modifier: Modifier) {
    Column(modifier, verticalArrangement = Arrangement.Center) {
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
private fun Pin(picker: MapSelection, point: Selection, progress: Float, surface: Color, ink: Color, onClose: () -> Unit) {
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
        onClick = onClose,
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
                .size(36.dp, 46.dp).then(gestures),
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val center = size.width / 2
                val base = size.height - 13.dp.toPx() * progress
                drawPath(Path().apply {
                    moveTo(center - 8.dp.toPx() * progress, base)
                    lineTo(center, size.height - 3.dp.toPx() * progress)
                    lineTo(center + 8.dp.toPx() * progress, base)
                    close()
                }, color, alpha = progress)
                val tip = Offset(center, size.height)
                drawCircle(surface, 3.5.dp.toPx(), tip, progress)
                drawCircle(color, 2.5.dp.toPx(), tip, progress)
            }
            Box(
                Modifier.size(36.dp).graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                    translationY = 28.dp.toPx() * (1f - progress)
                }.shadow(3.dp, CircleShape).background(color),
                contentAlignment = Alignment.Center,
            ) {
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
