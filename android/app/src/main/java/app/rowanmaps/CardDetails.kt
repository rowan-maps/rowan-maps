package app.rowanmaps

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import app.rowanmaps.core.CardInfo
import app.rowanmaps.core.Fact
import app.rowanmaps.core.FactKind.*
import app.rowanmaps.core.OpenInterval
import app.rowanmaps.core.openingWeek
import java.time.DayOfWeek
import java.time.LocalDateTime
import java.time.ZoneId
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

internal data class Schedule(
    val days: List<String>,
    val today: Int,
    val status: String,
    val open: Boolean,
    val zone: String,
)

private fun clock(minutes: Int) = String.format(Locale.ROOT, "%02d:%02d", minutes / 60, minutes % 60)

internal fun schedule(week: List<List<OpenInterval>>, now: LocalDateTime, zone: String): Schedule? {
    if (week.size != 7) return null
    val today = now.dayOfWeek.value - 1
    val minute = now.hour * 60 + now.minute
    val period = week[today].firstOrNull { it.end > minute }
    val open = period != null && period.start <= minute
    val days = week.map { intervals ->
        when {
            intervals.isEmpty() -> "Выходной"
            intervals.singleOrNull()?.let { it.start == 0 && it.end == 1440 } == true -> "Круглосуточно"
            else -> intervals.joinToString(", ") { "${clock(it.start)} – ${clock(it.end)}" }
        }
    }
    val status = when {
        days.all { it == "Круглосуточно" } -> "Круглосуточно"
        period == null -> "Закрыто"
        !open -> "Закрыто до ${clock(period.start)}"
        period.end == 1440 -> "Открыто"
        else -> "Открыто до ${clock(period.end)}"
    }
    return Schedule(days, today, status, open, zone)
}

@Composable
internal fun rememberSchedule(card: CardInfo): Schedule? {
    val hours = card.hours ?: return null
    val result by produceState<Schedule?>(null, hours, card.timezone) {
        var firstDay: Long? = null
        var week = emptyList<List<OpenInterval>>()
        while (true) {
            val zone = card.timezone?.let { runCatching { ZoneId.of(it) }.getOrNull() }
                ?: return@produceState
            val now = LocalDateTime.now(zone)
            val monday = now.with(DayOfWeek.MONDAY).toLocalDate().toEpochDay()
            if (firstDay != monday) {
                week = withContext(Dispatchers.Default) { openingWeek(hours, monday.toInt()) }
                if (week.isEmpty()) return@produceState
                firstDay = monday
            }
            value = schedule(week, now, zone.id)
            delay((60L - now.second) * 1000)
        }
    }
    return result
}

internal val Fact.label: String
    get() = when (kind) {
        CUISINE -> "Кухня"
        LEVEL -> "Уровень"
        WIFI -> "Wi-Fi"
        TERRACE -> "Места на улице"
        TAKEAWAY -> "Еда навынос"
        WHEELCHAIR -> "Доступ на коляске"
        FEE -> "Вход"
        BRAND -> "Бренд"
        BUILDING -> "Тип здания"
        STOREYS -> "Количество этажей"
        BUILT -> "Дата постройки"
        BUILDING_MATERIAL, MATERIAL -> "Материал"
        POSTCODE -> "Индекс"
        SPEED -> "Ограничение скорости"
        LANES -> "Полосы движения"
        SURFACE -> "Покрытие"
        ONEWAY -> "Одностороннее движение"
        LIT -> "Освещение"
        SEATS -> "Количество мест"
        BACKREST -> "Спинка"
        ARMREST -> "Подлокотники"
    }

internal val Fact.display: String
    get() = when {
        kind == BRAND -> value
        kind == WIFI -> "Есть"
        kind == FEE && value == "yes" -> "Платный"
        kind == FEE && value == "no" -> "Бесплатный"
        kind == SPEED && value.toIntOrNull() != null -> "$value км/ч"
        kind == SPEED && value == "RU:urban" -> "По правилам населённого пункта"
        else -> value.split(';').joinToString(", ") {
            when (it.trim()) {
                "yes" -> "Да"
                "no" -> "Нет"
                "limited" -> "Частично"
                "office" -> "Офисное"
                "residential" -> "Жилое"
                "apartments" -> "Многоквартирный дом"
                "commercial" -> "Коммерческое"
                "asphalt" -> "Асфальт"
                "paving_stones" -> "Брусчатка"
                "gravel" -> "Гравий"
                "wood" -> "Дерево"
                "metal" -> "Металл"
                "granite" -> "Гранит"
                "concrete" -> "Бетон"
                "brick" -> "Кирпич"
                "breakfast" -> "Завтраки"
                "coffee_shop" -> "Кофе"
                "cake" -> "Десерты"
                "chicken" -> "Блюда из курицы"
                "friture" -> "Фритюр"
                "international" -> "Международная"
                "italian" -> "Итальянская"
                "russian" -> "Русская"
                "pizza" -> "Пицца"
                "japanese" -> "Японская"
                "asian" -> "Азиатская"
                else -> it.trim()
            }
        }
    }
