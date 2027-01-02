package app.rowanmaps

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.rowanmaps.core.ManeuverKind
import app.rowanmaps.core.ManeuverKind.*
import app.rowanmaps.core.NavigationProgress
import app.rowanmaps.core.NavigationStatus
import app.rowanmaps.core.Route
import app.rowanmaps.core.TravelMode
import kotlin.math.roundToLong

internal data class Maneuver(
    val leg: Int, val step: Int, val at: Double, val kind: ManeuverKind?, val street: String?,
    val exitNumber: UInt? = null,
)

internal data class Guidance(val next: Maneuver, val distance: Double, val then: Maneuver?, val imminent: Boolean)

// A Valhalla step describes the road *after* its maneuver. Keep changes of
// road name in the current-road label, but don't announce them as turns.
internal fun Route.maneuvers(): List<Maneuver> = buildList {
    legs.forEachIndexed { legIndex, leg ->
        leg.steps.forEachIndexed { index, step ->
            if (index > 0 && step.maneuver != CONTINUE) {
                add(Maneuver(legIndex, index, leg.steps[index - 1].endDistanceM,
                    step.maneuver, step.street, step.exitNumber))
            }
        }
        val label = if (legIndex == legs.lastIndex) "Финиш" else "Остановка ${legIndex + 1}"
        add(Maneuver(legIndex, leg.steps.size, leg.steps.last().endDistanceM, null, label))
    }
}

internal fun guidance(turns: List<Maneuver>, progress: NavigationProgress, mode: TravelMode): Guidance? {
    if (progress.status != NavigationStatus.TRACKING) return null
    val index = turns.indexOfFirst { it.leg == progress.legIndex.toInt() && it.step > progress.stepIndex.toInt() }
    if (index < 0) return null
    val next = turns[index]
    val (near, interval) = when (mode) {
        TravelMode.CAR -> 12 to 160
        TravelMode.BICYCLE -> 6 to 100
        TravelMode.WALKING -> 3 to 35
    }
    val distance = (next.at - progress.traveledM).coerceAtLeast(0.0)
    val then = turns.getOrNull(index + 1)?.takeIf {
        it.leg == next.leg && it.kind != null && it.at - next.at <= interval
    }
    return Guidance(next, distance, then, distance <= near)
}

private fun turnDistance(meters: Double): String {
    val unit = when {
        meters >= 100 -> 10
        meters >= 20 -> 5
        else -> 1
    }
    return formatMeters((meters / unit).roundToLong().coerceAtLeast(1) * unit)
}

private val Maneuver.action: String get() = when (kind) {
    RIGHT, SHARP_RIGHT -> "Направо"
    LEFT, SHARP_LEFT -> "Налево"
    SLIGHT_RIGHT, KEEP_RIGHT -> "Правее"
    SLIGHT_LEFT, KEEP_LEFT -> "Левее"
    U_TURN_RIGHT, U_TURN_LEFT -> "Разворот"
    EXIT_LEFT, EXIT_RIGHT, LEAVE_ROUNDABOUT -> "Съезд"
    RAMP_LEFT, RAMP_RIGHT -> "Въезд"
    ROUNDABOUT -> exitNumber?.let { "$it-й съезд" } ?: "Круг"
    MERGE -> "Слияние"
    STAIRS -> "Лестница"
    ESCALATOR -> "Эскалатор"
    ELEVATOR -> "Лифт"
    FERRY -> "Паром"
    LEAVE_FERRY -> "С парома"
    ENTER_BUILDING -> "Вход"
    LEAVE_BUILDING -> "Выход"
    CHANGE_LEVEL -> "Смена этажа"
    PARK -> "Парковка"
    CONTINUE, STRAIGHT -> "Прямо"
    null -> street.orEmpty()
}

@Composable
private fun ManeuverIcon(turn: Maneuver, color: Color, size: Dp) {
    val glyph = when (turn.kind) {
        RIGHT, LEFT -> Glyph.Turn
        SHARP_LEFT, SHARP_RIGHT -> Glyph.Sharp
        SLIGHT_LEFT, SLIGHT_RIGHT, LEAVE_ROUNDABOUT -> Glyph.Slight
        KEEP_LEFT, KEEP_RIGHT, RAMP_RIGHT, RAMP_LEFT, EXIT_RIGHT, EXIT_LEFT -> Glyph.Fork
        U_TURN_LEFT, U_TURN_RIGHT -> Glyph.Reverse
        ROUNDABOUT -> Glyph.CircleJunction
        FERRY, LEAVE_FERRY -> Glyph.Ferry
        STAIRS, ESCALATOR -> Glyph.Stairs
        CHANGE_LEVEL, ELEVATOR -> Glyph.Swap
        ENTER_BUILDING, LEAVE_BUILDING -> Glyph.Building
        null, PARK -> Glyph.Finish
        MERGE, STRAIGHT, CONTINUE -> Glyph.Straight
    }
    val flip = when (turn.kind) {
        LEFT, SHARP_LEFT, SLIGHT_LEFT, KEEP_LEFT, U_TURN_LEFT, RAMP_LEFT, EXIT_LEFT -> -1f
        else -> 1f
    }
    CardIcon(glyph, color, Modifier.size(size).scale(flip, 1f).semantics { contentDescription = turn.action })
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun BoxWithConstraintsScope.ManeuverGuide(
    route: Route, plan: Plan, live: LiveNavigation, panel: Int, surface: Color, ink: Color, dark: Boolean,
) {
    val turns = remember(route) { route.maneuvers() }
    val progress = live.progress
    val guide = if (progress != null && !live.stale) guidance(turns, progress, plan.mode) else null
    if (guide == null || progress == null) {
        LaunchedEffect(Unit) { plan.showSteps = false }
        return
    }
    val blue = if (dark) Color(0xff245bca) else Color(0xff2060e8)
    val road = route.legs[progress.legIndex.toInt()].steps[progress.stepIndex.toInt()].street
    val next = guide.next
    val subtitle = next.street ?: next.action
    Surface(
        Modifier.align(Alignment.TopStart).statusBarsPadding().padding(start = 14.dp, top = 10.dp)
            .widthIn(max = 234.dp).width(IntrinsicSize.Max),
        color = blue, contentColor = Color.White, shape = RoundedCornerShape(17.dp), shadowElevation = 6.dp,
    ) {
        Column(Modifier.clickable(onClickLabel = "Все манёвры") { plan.showSteps = true }) {
            Row(Modifier.padding(start = 10.dp, end = 14.dp, top = 10.dp, bottom = 5.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ManeuverIcon(next, Color.White, 37.dp)
                Text(if (guide.imminent) next.action else turnDistance(guide.distance),
                    fontSize = if (guide.imminent) 25.sp else 30.sp, fontWeight = FontWeight.Bold)
            }
            if (!guide.imminent || subtitle != next.action) {
                Text(subtitle, Modifier.padding(horizontal = 12.dp).padding(bottom = 10.dp),
                    fontSize = 15.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium,
                    maxLines = 2, overflow = TextOverflow.Ellipsis)
            } else Spacer(Modifier.height(5.dp))
            guide.then?.let { after ->
                Row(Modifier.fillMaxWidth().background(Color(0x450b2458)).padding(horizontal = 12.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    Text("Затем", fontSize = 13.sp)
                    ManeuverIcon(after, Color.White, 18.dp)
                    Text("через ${turnDistance(after.at - next.at)}", fontSize = 13.sp, fontWeight = FontWeight.Medium)
                }
            }
        }
    }
    if (road != null && maxHeight > 450.dp) {
        val offset = with(LocalDensity.current) { panel.toDp() }
        Surface(Modifier.align(Alignment.BottomCenter).padding(bottom = offset + 26.dp).widthIn(max = 320.dp),
            shape = CircleShape, shadowElevation = 3.dp, color = surface, contentColor = ink) {
            Row(Modifier.padding(horizontal = 11.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                val icon = when (plan.mode) {
                    TravelMode.CAR -> Glyph.Car
                    TravelMode.WALKING -> Glyph.Walk
                    TravelMode.BICYCLE -> Glyph.Bike
                }
                CardIcon(icon, ink, Modifier.size(16.dp))
                Text(road, Modifier.padding(start = 6.dp), fontSize = 12.sp, fontWeight = FontWeight.Medium,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
    if (plan.showSteps) {
        ModalBottomSheet(onDismissRequest = { plan.showSteps = false }, containerColor = surface, contentColor = ink) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Дальше по маршруту", Modifier.weight(1f), fontSize = 20.sp, fontWeight = FontWeight.Bold)
                CardButton("К карте", Glyph.Close, ink, { plan.showSteps = false })
            }
            val remaining = turns.subList(turns.indexOf(next), turns.size)
            LazyColumn(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 18.dp)) {
                itemsIndexed(remaining) { i, turn ->
                    val distance = if (i == 0) guide.distance else turn.at - remaining[i - 1].at
                    Row(Modifier.fillMaxWidth().padding(vertical = 13.dp), verticalAlignment = Alignment.CenterVertically) {
                        ManeuverIcon(turn, if (dark) Color(0xff72afff) else blue, 30.dp)
                        Column(Modifier.padding(start = 14.dp)) {
                            Text("Через ${turnDistance(distance)}", fontSize = 14.sp, color = ink.copy(alpha = .7f))
                            Text(listOfNotNull(turn.action, turn.street?.takeUnless { it == turn.action }).joinToString(" · "),
                                fontWeight = FontWeight.Medium, fontSize = 16.sp)
                        }
                    }
                    HorizontalDivider(color = ink.copy(alpha = .1f))
                }
            }
        }
    }
}
