package app.rowanmaps

import android.util.Log
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.rowanmaps.core.FeatureInfo
import app.rowanmaps.core.SearchHistoryEntry
import app.rowanmaps.core.SearchResult
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.util.Locale
import kotlinx.coroutines.CancellationException

// Display labels may be plural; queries must be complete category aliases.
private data class Shortcut(val category: String, val label: String, val query: String = label)

private val shortcuts = listOf(
    Shortcut("restaurant", "Поесть"), Shortcut("cafe", "Кофе"),
    Shortcut("supermarket", "Продукты"), Shortcut("pharmacy", "Аптеки"),
    Shortcut("subway_station", "Метро"), Shortcut("bus_stop", "Остановки"),
    Shortcut("parking", "Парковки"), Shortcut("fuel", "АЗС"),
    Shortcut("atm", "Банкоматы"), Shortcut("pickup_point", "Пункты выдачи", "Пункт выдачи"),
    Shortcut("toilets", "Туалеты"), Shortcut("hotel", "Отели"),
    Shortcut("park", "Парки"), Shortcut("museum", "Музеи"),
    Shortcut("cinema", "Кино"), Shortcut("playground", "Площадки", "Детские площадки"),
    Shortcut("bakery", "Пекарни"), Shortcut("bar", "Бары"),
    Shortcut("sports_centre", "Спортзалы", "Спортзал"), Shortcut("hospital", "Больницы"),
    Shortcut("railway_station", "Вокзалы"), Shortcut("airport", "Аэропорты"),
    Shortcut("bicycle_rental", "Велопрокат"), Shortcut("bicycle_parking", "Велопарковки"),
    Shortcut("car_wash", "Автомойки", "Автомойка"), Shortcut("car_repair", "Автосервис"),
    Shortcut("charging_station", "Зарядки", "Зарядная станция"), Shortcut("post_office", "Почта"),
    Shortcut("theatre", "Театры"), Shortcut("monument", "Памятники"),
    Shortcut("bench", "Скамейки"), Shortcut("drinking_water", "Питьевая вода"),
)

@Composable
private fun PlaceIcon(picker: MapSelection, category: String, modifier: Modifier) {
    if (category == "building") {
        Box(modifier.background(LocalContentColor.current.copy(alpha = 0.08f), CircleShape),
            contentAlignment = Alignment.Center) {
            CardIcon(Glyph.Building, LocalContentColor.current)
        }
        return
    }
    val bitmap = remember(picker, category) { picker.markerIcon(category)?.asImageBitmap() }
    if (bitmap != null) Image(bitmap, null, modifier)
    else CardIcon(Glyph.Pin, LocalContentColor.current, modifier)
}

@Composable
internal fun SearchCategories(picker: MapSelection, compact: Boolean, submit: (String) -> Unit) {
    val state = rememberLazyGridState()
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(state.isScrollInProgress) {
        if (state.isScrollInProgress) keyboard?.hide()
    }
    val fontScale = LocalDensity.current.fontScale
    LazyVerticalGrid(
        columns = GridCells.Adaptive(((if (compact) 160 else 94) * fontScale.coerceAtLeast(1f)).dp),
        state = state, modifier = Modifier.fillMaxSize(), contentPadding = PaddingValues(8.dp, 6.dp),
    ) {
        items(shortcuts, key = { it.category }) { item ->
            val cell = Modifier.fillMaxWidth().clickable { submit(item.query) }
            if (compact) {
                Row(cell.heightIn(min = 52.dp), verticalAlignment = Alignment.CenterVertically) {
                    PlaceIcon(picker, item.category, Modifier.size(36.dp))
                    Text(item.label, Modifier.padding(start = 8.dp), fontSize = 14.sp)
                }
            } else Column(
                cell.heightIn(min = 83.dp).padding(vertical = 4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                PlaceIcon(picker, item.category, Modifier.size(48.dp))
                Spacer(Modifier.height(5.dp))
                Text(item.label, fontSize = if (item.label.length > 12) 13.sp else 14.sp,
                    lineHeight = 16.sp, fontWeight = FontWeight.Medium, textAlign = TextAlign.Center)
            }
        }
    }
}

@Composable
internal fun SearchHistory(
    picker: MapSelection, surface: Color, accent: Color, submit: (String) -> Unit, close: () -> Unit,
) {
    val revision by UserData.historyRevision.collectAsState()
    val enabled by UserData.historyEnabled.collectAsState()
    val ink = LocalContentColor.current
    var entries by remember(picker) { mutableStateOf<List<SearchHistoryEntry>?>(null) }
    var failed by remember { mutableStateOf(false) }
    var confirming by remember { mutableStateOf(false) }
    LaunchedEffect(revision, enabled, picker) {
        try {
            entries = UserData.history(picker.region.id)
            failed = false
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Log.e("RowanMaps", "Cannot read search history", error)
            failed = true
        }
    }
    val rows = entries
    if (failed || rows.isNullOrEmpty()) {
        val message = when {
            failed -> "Не удалось загрузить историю"
            enabled == false -> "Сохранение истории отключено в настройках."
            rows == null -> return
            else -> "Здесь появятся выбранные места и подтверждённые запросы."
        }
        Text(message, Modifier.fillMaxSize().padding(24.dp), color = ink.copy(alpha = 0.7f))
        return
    }
    if (confirming) ClearHistoryDialog(surface, ink, accent) { confirming = false }
    val state = rememberLazyListState()
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(state.isScrollInProgress) {
        if (state.isScrollInProgress) keyboard?.hide()
    }
    val groups = remember(rows) {
        val today = LocalDate.now()
        rows.groupBy { entry ->
            when (Instant.ofEpochSecond(entry.timestamp).atZone(ZoneId.systemDefault()).toLocalDate()) {
                today -> "Сегодня"
                today.minusDays(1) -> "Вчера"
                else -> "Ранее"
            }
        }
    }
    LazyColumn(Modifier.fillMaxSize(), state = state) {
        groups.forEach { (day, group) ->
            item(key = day) {
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 22.dp, end = 12.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Text(day, Modifier.weight(1f), color = ink.copy(alpha = 0.7f), fontWeight = FontWeight.SemiBold)
                    if (day == groups.keys.first()) {
                        TextButton(onClick = { confirming = true }) { Text("Очистить", color = accent) }
                    }
                }
            }
            items(group, key = { it.id }) { entry ->
                val query = entry.query
                if (query != null) {
                    SearchRow(query, null, onClick = { submit(query) }, icon = {
                        Box(Modifier.size(36.dp).background(ink.copy(alpha = 0.07f), CircleShape),
                            contentAlignment = Alignment.Center) { CardIcon(Glyph.Clock, ink.copy(alpha = 0.7f)) }
                    }) { RemoveEntry(entry.id, query) }
                } else {
                    SearchPlaceRow(picker, checkNotNull(entry.featureId), null, accent, close, entry.id)
                }
            }
        }
    }
}

@Composable
private fun RemoveEntry(id: Long, title: String) {
    IconButton(onClick = { UserData.removeHistory(id) },
        modifier = Modifier.semantics { contentDescription = "Удалить из истории: $title" }) {
        CardIcon(Glyph.Close, LocalContentColor.current.copy(alpha = 0.55f), Modifier.size(17.dp))
    }
}

@Composable
internal fun SearchPlaceRow(
    picker: MapSelection, id: Long, result: SearchResult?, accent: Color, close: () -> Unit,
    historyId: Long? = null,
) {
    val bookmarks by UserData.bookmarks.collectAsState()
    // Load address and card details only for visible rows, including after a map update.
    var loaded by remember(picker, id) { mutableStateOf(false) }
    val feature by produceState<FeatureInfo?>(null, picker, id) {
        try {
            value = picker.region.lookup(id)
            loaded = true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Log.e("RowanMaps", "Cannot read place $id", error)
            loaded = true
        }
    }
    val place = feature
    val category = result?.category ?: place?.place?.categories?.firstOrNull()
    val kind = placeType(category)
    val title = if (category == "building" && place != null) buildingTitle(place.tags) ?: kind
        else result?.name ?: place?.tags?.get("name") ?: place?.tags?.get("brand")
        ?: place?.tags?.get("operator") ?: kind
    val subtitle = if (loaded && place?.place == null) "Место недоступно на этой карте"
        else listOfNotNull(kind.takeUnless { it == title }, place?.card?.address ?: place?.card?.city)
            .joinToString("  ·  ").ifBlank { null }
    SearchRow(title, subtitle, onClick = if (place?.place == null) null else ({
        UserData.rememberPlace(picker.region.id, id)
        close()
        picker.openPlace(place)
    }), icon = {
        if (category != null) PlaceIcon(picker, category, Modifier.size(38.dp))
    }) {
        if (bookmarks?.contains(id) == true) {
            CardIcon(Glyph.Bookmark, accent, Modifier.size(17.dp).semantics { contentDescription = "В закладках" }, filled = true)
            Spacer(Modifier.width(6.dp))
        }
        if (historyId != null) RemoveEntry(historyId, title)
        if (result != null) {
            val meters = result.distanceM.toLong()
            val distance = if (meters < 1000) "$meters м"
                else String.format(Locale.forLanguageTag("ru"), "%.1f км", meters / 1000.0)
            Text(distance, Modifier.padding(end = 14.dp), fontSize = 14.sp, color = LocalContentColor.current.copy(alpha = 0.7f))
        }
    }
}

@Composable
private fun SearchRow(
    title: String, subtitle: String?, onClick: (() -> Unit)?, icon: @Composable () -> Unit,
    trailing: @Composable RowScope.() -> Unit,
) {
    val ink = LocalContentColor.current
    Row(Modifier.fillMaxWidth().heightIn(min = 68.dp).clickable(enabled = onClick != null) { onClick?.invoke() }
        .padding(start = 20.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(38.dp), contentAlignment = Alignment.Center) { icon() }
        Column(Modifier.weight(1f).padding(horizontal = 13.dp, vertical = 10.dp)) {
            Text(title, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (subtitle != null) {
                Text(subtitle, fontSize = 14.sp, color = ink.copy(alpha = 0.7f), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing()
    }
    HorizontalDivider(Modifier.padding(start = 71.dp, end = 20.dp), color = ink.copy(alpha = 0.09f))
}
