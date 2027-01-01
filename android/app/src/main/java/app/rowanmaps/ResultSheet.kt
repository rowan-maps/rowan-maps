package app.rowanmaps

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.rowanmaps.core.SearchResult
import kotlin.math.abs

@Composable
internal fun BoxScope.ResultSheet(
    picker: MapSelection, query: String, rows: List<SearchResult>?, failed: Boolean,
    list: LazyListState, surface: Color, ink: Color, accent: Color,
    stops: List<Int>, level: Int, onLevel: (Int) -> Unit, edit: () -> Unit, close: () -> Unit,
    controls: @Composable (Float) -> Unit,
) {
    val density = LocalDensity.current
    val target = stops[level].toFloat()
    var drag by remember(stops) { mutableStateOf<Float?>(null) }
    val animated by animateFloatAsState(drag ?: target, tween(if (drag == null) 210 else 0), label = "Results height")
    fun move(delta: Float): Float {
        val before = drag ?: animated
        val after = (before - delta).coerceIn(stops.first().toFloat(), stops.last().toFloat())
        if (after != before) drag = after
        return before - after
    }
    fun settle(velocity: Float) {
        val height = drag ?: return
        val nearest = stops.indices.minBy { abs(stops[it] - height) }
        val threshold = with(density) { 400.dp.toPx() }
        val next = when {
            velocity > threshold -> minOf(nearest, level - 1)
            velocity < -threshold -> maxOf(nearest, level + 1)
            else -> nearest
        }
        drag = null
        onLevel(next.coerceIn(stops.indices))
    }
    // Expand before scrolling the list; drag down from its first row to collapse.
    val scroll = remember(stops, level, list) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y >= 0) return Offset.Zero
                return Offset(0f, move(available.y))
            }
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y <= 0) return Offset.Zero
                return Offset(0f, move(available.y))
            }
            override suspend fun onPreFling(available: Velocity): Velocity {
                if (drag == null) return Velocity.Zero
                settle(available.y)
                return available
            }
        }
    }
    controls(animated)
    Surface(
        Modifier.align(Alignment.BottomCenter).fillMaxWidth(),
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        color = surface, contentColor = ink, shadowElevation = 8.dp,
    ) {
        Column(Modifier.navigationBarsPadding().height(with(density) { animated.toDp() })) {
            Column(
                Modifier.draggable(rememberDraggableState { move(it) }, Orientation.Vertical,
                    onDragStopped = { settle(it) }),
            ) {
                Box(
                    Modifier.fillMaxWidth().height(24.dp).clickable(onClickLabel = "Изменить высоту списка") {
                        onLevel(if (level == 0) 1 else 0)
                    },
                    contentAlignment = Alignment.Center,
                ) {
                    Spacer(Modifier.size(42.dp, 5.dp).background(ink.copy(alpha = 0.2f), CircleShape))
                }
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 10.dp, bottom = 10.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Row(
                        Modifier.weight(1f).height(50.dp).clip(RoundedCornerShape(18.dp))
                            .background(ink.copy(alpha = 0.065f)).clickable(role = Role.Button, onClick = edit)
                            .padding(horizontal = 15.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        CardIcon(Glyph.Search, accent)
                        Text(query, Modifier.weight(1f).padding(horizontal = 12.dp), fontSize = 17.sp,
                            maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Spacer(Modifier.width(6.dp))
                    CardButton("Закрыть результаты", Glyph.Close, ink, close)
                }
            }
            when {
                failed -> Text("Не удалось выполнить поиск", Modifier.padding(22.dp))
                rows == null -> LinearProgressIndicator(Modifier.fillMaxWidth(), color = accent)
                rows.isEmpty() -> Text("Здесь ничего не найдено. Измените запрос или переместите карту.",
                    Modifier.padding(22.dp), color = ink.copy(alpha = 0.7f))
                else -> LazyColumn(Modifier.fillMaxWidth().nestedScroll(scroll), state = list) {
                    items(rows, key = { it.featureId }) { row ->
                        SearchPlaceRow(picker, row.featureId, row, accent)
                    }
                }
            }
        }
    }
}
