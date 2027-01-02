package app.rowanmaps

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import app.rowanmaps.core.Route
import app.rowanmaps.core.TravelMode
import kotlinx.coroutines.delay
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import kotlin.math.roundToInt

internal fun Route.duration() = durationLabel(summary.durationS)

private fun durationLabel(seconds: Double): String {
    val minutes = (seconds / 60).roundToInt().coerceAtLeast(1)
    return if (minutes < 60) "$minutes мин" else "${minutes / 60} ч ${(minutes % 60).toString().padStart(2, '0')}"
}

private fun Route.details() = listOfNotNull(
    formatMeters(summary.distanceM.toLong()),
    "Платный".takeIf { summary.hasToll }, "Паром".takeIf { summary.hasFerry },
).joinToString(" · ")

@Composable
internal fun RoutePanel(
    plan: Plan, results: Map<TravelMode, List<Route>>, selected: Int, live: LiveNavigation?,
    surface: Color, ink: Color, accent: Color, modifier: Modifier, exit: () -> Unit,
) {
    val routes = results[plan.mode]
    val current = routes?.getOrNull(selected)
    val editor = plan.draft
    Surface(modifier, shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        color = surface, contentColor = ink, shadowElevation = 8.dp) {
        Column(Modifier.navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 12.dp)) {
            Box(Modifier.fillMaxWidth().height(26.dp)
                .clickable(enabled = editor == null && !plan.started) { plan.collapsed = !plan.collapsed }
                .pointerInput(editor, plan.started) {
                    if (editor == null && !plan.started) {
                        var dy = 0f
                        detectVerticalDragGestures(onDragStart = { dy = 0f }, onDragEnd = {
                            if (kotlin.math.abs(dy) > 10.dp.toPx()) plan.collapsed = dy > 0
                        }) { _, delta -> dy += delta }
                    }
                }, contentAlignment = Alignment.Center) {
                Box(Modifier.size(40.dp, 5.dp).background(ink.copy(alpha = 0.18f), CircleShape))
            }
            if (editor != null) {
                StopEditor(plan, editor, current, accent, exit)
                return@Column
            }
            val small = (plan.collapsed || plan.started) && current != null
            val back = { plan.back(exit) }
            if (!small) {
                Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        CardButton("Назад", Glyph.Back, ink, back)
                        Column(
                            Modifier.weight(1f).heightIn(min = 48.dp).clickable { plan.draft = plan.stops }.padding(4.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            Text("Откуда: ${plan.stops.first()?.name}", color = ink.copy(alpha = .7f),
                                maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp)
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Spacer(Modifier.width(16.dp))
                                Text("Куда: ${plan.stops.last()?.name}", Modifier.weight(1f, false),
                                    fontSize = 14.sp, fontWeight = FontWeight.SemiBold,
                                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                                CardIcon(Glyph.Down, ink, Modifier.size(16.dp))
                            }
                            if (plan.stops.size > 2) Text("Остановки: ${plan.stops.size - 2}", fontSize = 12.sp)
                        }
                        CardButton("Поменять местами", Glyph.Swap, ink, { plan.applyStops(plan.stops.reversed()) })
                    }
                    Modes(plan, results, surface, accent)
                    when {
                        routes == null -> LinearProgressIndicator(Modifier.fillMaxWidth().padding(vertical = 16.dp), color = accent)
                        routes.isEmpty() -> Text("Нет маршрута рядом с указанными точками. Измените точки или транспорт.",
                            Modifier.padding(bottom = 12.dp))
                        routes.size > 1 -> Alternatives(routes, selected, ink) { plan.selected = it }
                        current != null -> Text("${current.duration()} · ${current.details()}",
                            Modifier.padding(bottom = 12.dp), fontWeight = FontWeight.SemiBold)
                    }
                }
            }
            if (current != null) {
                val seconds = live?.progress?.remainingS ?: current.summary.durationS
                val arrival by produceState("", seconds) {
                    val format = DateTimeFormatter.ofPattern("HH:mm")
                    while (true) {
                        value = LocalTime.now().plusSeconds(seconds.roundToInt().toLong()).format(format)
                        delay(30_000)
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (small) {
                        CardButton("Назад", Glyph.Back, ink, back)
                        Spacer(Modifier.width(4.dp))
                    }
                    if (small) Column(Modifier.weight(1f).clickable(enabled = live == null || (!live.arrived && live.notice == null)) {
                        if (plan.started) plan.showSteps = true else plan.collapsed = false
                    }) {
                        if (live == null) {
                            Text(current.duration(), fontSize = 21.sp, fontWeight = FontWeight.Bold)
                            Text(current.details(), fontSize = 14.sp)
                        } else if (live.arrived) {
                            Text("Вы прибыли", fontSize = 19.sp, fontWeight = FontWeight.Bold)
                        } else {
                            val distance = live.progress?.remainingM?.roundToInt()?.toLong() ?: current.summary.distanceM.toLong()
                            Text("${durationLabel(seconds)} · ${formatMeters(distance)}",
                                fontSize = 17.sp, fontWeight = FontWeight.Bold)
                            Text(live.notice ?: "Прибытие в $arrival", fontSize = 14.sp,
                                color = if (live.notice == null) ink.copy(alpha = .7f) else accent)
                        }
                    }
                    Button(onClick = {
                        // Replanning from the live fix at the destination would
                        // immediately produce a zero-length route.
                        if (live?.arrived == true) exit() else {
                            plan.started = !plan.started
                            plan.collapsed = false
                        }
                    }, modifier = (if (small) Modifier else Modifier.fillMaxWidth()).heightIn(min = 56.dp),
                        shape = RoundedCornerShape(17.dp), colors = ButtonDefaults.buttonColors(
                            containerColor = accent, contentColor = if (accent.luminance() < .3f) Color.White else Color(0xff27140c))) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(if (plan.started) "Завершить" else "Начать", fontWeight = FontWeight.Bold, fontSize = 17.sp)
                            if (!small) Text("Прибытие в $arrival", fontSize = 13.sp, lineHeight = 16.sp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Modes(plan: Plan, results: Map<TravelMode, List<Route>>, surface: Color, accent: Color) {
    val ink = LocalContentColor.current
    Row(Modifier.fillMaxWidth().padding(vertical = 12.dp)
        .background(ink.copy(alpha = .065f), RoundedCornerShape(18.dp)).padding(4.dp)) {
        for (mode in travelModes) {
            val (icon, name) = when (mode) {
                TravelMode.CAR -> Glyph.Car to "На машине"
                TravelMode.WALKING -> Glyph.Walk to "Пешком"
                TravelMode.BICYCLE -> Glyph.Bike to "На велосипеде"
            }
            val active = mode == plan.mode
            val color = if (active) accent else ink
            Row(Modifier.weight(1f).heightIn(min = 46.dp).clip(RoundedCornerShape(14.dp))
                .background(if (active) surface else Color.Transparent)
                .clickable { if (!active) { plan.mode = mode; plan.selected = 0 } }
                .semantics { contentDescription = name; selected = active },
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
                CardIcon(icon, color)
                Spacer(Modifier.width(5.dp))
                val times = results[mode]
                Text(if (times == null) "…" else times.firstOrNull()?.duration() ?: "—",
                    fontSize = 14.sp, color = color, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun Alternatives(routes: List<Route>, active: Int, ink: Color, select: (Int) -> Unit) {
    val blue = if (ink.luminance() < .3f) Color(0xff215ef5) else Color(0xff79adff)
    val toll = routes.any { it.summary.hasToll }
    val ferry = routes.any { it.summary.hasFerry }
    Row(Modifier.fillMaxWidth().padding(bottom = 14.dp).pointerInput(routes, active) {
        var drag = 0f
        detectHorizontalDragGestures(onDragStart = { drag = 0f }, onDragEnd = {
            if (kotlin.math.abs(drag) > 24.dp.toPx()) {
                select((active + if (drag < 0) 1 else -1).coerceIn(routes.indices))
            }
        }) { _, delta -> drag += delta }
    }, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        routes.forEachIndexed { index, route ->
            val chosen = active == index
            val shape = RoundedCornerShape(17.dp)
            Column(Modifier.weight(1f).clip(shape).border(if (chosen) 2.dp else 1.dp,
                if (chosen) blue else ink.copy(alpha = .16f), shape)
                .background(if (chosen) blue.copy(alpha = .08f) else Color.Transparent)
                .clickable { select(index) }.semantics { selected = chosen }.padding(11.dp)) {
                Text(route.duration(), fontSize = 18.sp, fontWeight = FontWeight.Bold, color = if (chosen) blue else ink)
                Text(formatMeters(route.summary.distanceM.toLong()),
                    color = ink.copy(alpha = .72f), fontSize = 14.sp)
                if (toll) Text(if (route.summary.hasToll) "Платный" else "Бесплатный", fontSize = 13.sp)
                if (ferry) Text(if (route.summary.hasFerry) "С паромом" else "Без парома", fontSize = 13.sp)
            }
        }
    }
}

@Composable
private fun ColumnScope.StopEditor(plan: Plan, stops: List<RouteStop?>, current: Route?, accent: Color, exit: () -> Unit) {
    val ink = LocalContentColor.current
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween) {
        CardButton("Отменить", Glyph.Close, ink, { plan.back(exit) })
        Text("Точки маршрута", fontWeight = FontWeight.Bold, fontSize = 18.sp)
        TextButton(onClick = { plan.applyStops(stops) }, enabled = null !in stops) {
            Text("Готово", color = if (null in stops) ink.copy(alpha = .35f) else accent)
        }
    }
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        stops.forEachIndexed { i, stop ->
            var drag by remember(stops, i) { mutableFloatStateOf(0f) }
            val label = when (i) { 0 -> "Откуда"; stops.lastIndex -> "Куда"; else -> "Через" }
            fun move(to: Int) {
                plan.draft = stops.toMutableList().apply { add(to.coerceIn(indices), removeAt(i)) }
            }
            Row(Modifier.zIndex(if (drag == 0f) 0f else 1f).offset { IntOffset(0, drag.roundToInt()) }
                .background(MaterialTheme.colorScheme.surface.copy(alpha = if (drag == 0f) 0f else .15f))
                .height(62.dp), verticalAlignment = Alignment.CenterVertically) {
                StopBadge(i, stops.size, ink)
                Column(Modifier.weight(1f).clickable { plan.picking = i }.padding(horizontal = 10.dp, vertical = 4.dp)) {
                    Text(label, fontSize = 13.sp, color = ink.copy(alpha = .7f))
                    Text(stop?.name ?: "Выбрать точку", fontWeight = FontWeight.Medium, fontSize = 16.sp,
                        color = if (stop == null) accent else ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (stops.size > 2) CardButton("Удалить точку ${i + 1}", Glyph.Close, ink, {
                    plan.draft = stops.toMutableList().apply { removeAt(i) }
                })
                Box(Modifier.size(48.dp).semantics {
                    contentDescription = "Переместить точку ${i + 1}"
                    customActions = buildList {
                        if (i > 0) add(CustomAccessibilityAction("Выше") { move(i - 1); true })
                        if (i < stops.lastIndex) add(CustomAccessibilityAction("Ниже") { move(i + 1); true })
                    }
                }.pointerInput(stops, i) {
                    detectDragGestures(onDragCancel = { drag = 0f }, onDragEnd = {
                        move(i + (drag / 62.dp.toPx()).roundToInt())
                        drag = 0f
                    }) { change, delta -> change.consume(); drag += delta.y }
                }, contentAlignment = Alignment.Center) { CardIcon(Glyph.Grip, ink.copy(alpha = .65f)) }
            }
            HorizontalDivider(color = ink.copy(alpha = .1f))
        }
    }
    Row(Modifier.align(Alignment.CenterHorizontally).horizontalScroll(rememberScrollState())) {
        if (stops.size < 20) TextButton(onClick = { plan.picking = -1 }) {
            CardIcon(Glyph.Plus, accent)
            Text("Добавить точку", color = accent)
        }
        TextButton(onClick = { plan.draft = stops.reversed() }) {
            CardIcon(Glyph.Swap, ink)
            Text("Обратный путь", color = ink)
        }
    }
    if (current != null) Text("${current.duration()} · ${current.details()}", fontSize = 14.sp, color = ink.copy(alpha = .7f))
}

@Composable
internal fun StopBadge(index: Int, count: Int, ink: Color) {
    Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) {
        when (index) {
            0 -> Box(Modifier.size(19.dp).background(Color(0xff2675fa), CircleShape).border(3.dp, Color.White, CircleShape))
            count - 1 -> Box(Modifier.size(18.dp).background(Color(0xffed5034), RoundedCornerShape(5.dp))
                .border(2.dp, Color.White, RoundedCornerShape(5.dp)))
            else -> Box(Modifier.fillMaxSize().background(ink, CircleShape), contentAlignment = Alignment.Center) {
                Text("$index", color = if (ink.luminance() < .3f) Color.White else Color.Black, fontSize = 13.sp)
            }
        }
    }
}
