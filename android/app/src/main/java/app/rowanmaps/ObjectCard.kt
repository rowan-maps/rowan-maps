package app.rowanmaps

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.telephony.PhoneNumberUtils
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.rowanmaps.core.ElementType
import app.rowanmaps.core.Fact
import app.rowanmaps.core.FactKind
import app.rowanmaps.core.UserAction
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ObjectCard(
    picker: MapSelection,
    item: Selection,
    surface: Color,
    ink: Color,
    searching: Boolean,
    close: () -> Unit,
    onPeek: (Int) -> Unit,
) {
    val state = rememberStandardBottomSheetState(skipHiddenState = false)
    val scope = rememberCoroutineScope()
    val accent = if (picker.dark) Color(0xffff9574) else Color(0xffcf4025)
    val schedule = rememberSchedule(item.feature.card)
    val scroll = rememberScrollState()
    val backLabel = when {
        picker.options.size > 1 -> "Назад к списку"
        searching -> "Назад к поиску"
        else -> null
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val enabled by UserData.enabled.collectAsState()
    LaunchedEffect(item, lifecycle, enabled) {
        if (enabled == true) lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            delay(3_000)
            UserData.record(item.feature.featureId, UserAction.VIEW)
        }
    }
    LaunchedEffect(state.currentValue) {
        if (state.currentValue == SheetValue.Hidden) {
            if (picker.options.size > 1) picker.back() else close()
        }
        if (state.currentValue == SheetValue.PartiallyExpanded) scroll.scrollTo(0)
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val density = LocalDensity.current
        val limit = maxHeight * 0.90f
        var measured by remember { mutableIntStateOf(0) }
        val peek = minOf(measured, (constraints.maxHeight * 0.55f).toInt())
        LaunchedEffect(peek) { if (peek > 0) onPeek(peek) }
        val expand: () -> Unit = {
            scope.launch {
                // Re-measure newly revealed rows before looking up the expanded anchor.
                withFrameNanos { }
                if (state.hasExpandedState) state.expand()
            }
        }
        BottomSheetScaffold(
            scaffoldState = rememberBottomSheetScaffoldState(bottomSheetState = state),
            sheetPeekHeight = with(density) { peek.toDp() },
            sheetShape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
            sheetContainerColor = surface,
            sheetContentColor = ink,
            sheetShadowElevation = 8.dp,
            containerColor = Color.Transparent,
            sheetDragHandle = null,
            sheetContent = {
                Column(
                    Modifier.fillMaxWidth().heightIn(max = limit)
                        .onSizeChanged { measured = it.height }.navigationBarsPadding(),
                ) {
                    Box(
                        Modifier.fillMaxWidth().height(26.dp).clickable {
                            if (state.currentValue == SheetValue.Expanded) {
                                scope.launch { state.partialExpand() }
                            } else expand()
                        }.semantics { contentDescription = "Изменить высоту карточки" },
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(Modifier.size(40.dp, 5.dp).background(ink.copy(alpha = 0.18f), CircleShape))
                    }
                    val sticky = limit > 460.dp && density.fontScale <= 1.4f
                    if (sticky) CardHeader(picker, item, schedule, accent, backLabel, close)
                    Column(Modifier.verticalScroll(scroll).padding(bottom = 12.dp)) {
                        if (!sticky) CardHeader(picker, item, schedule, accent, backLabel, close)
                        if (picker.region.routing != null) {
                            Action("Маршрут", Glyph.Route, accent, Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                                picker.planning = true
                            }
                        }
                        CardContent(item, schedule, accent, expand)
                    }
                }
            },
        ) {}
        // The collapsed sheet extends below the window. Keep partially visible
        // rows clear of the system gesture indicator.
        if (measured > peek && state.currentValue == SheetValue.PartiallyExpanded) {
            Spacer(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                    .windowInsetsBottomHeight(WindowInsets.navigationBars)
                    .background(Brush.verticalGradient(listOf(surface.copy(alpha = 0f), surface, surface))),
            )
        }
    }
}

@Composable
private fun CardHeader(
    picker: MapSelection, item: Selection, schedule: Schedule?, accent: Color,
    backLabel: String?, close: () -> Unit,
) {
    val ink = LocalContentColor.current
    val bookmarks by UserData.bookmarks.collectAsState()
    val id = item.feature.featureId
    val saved = bookmarks?.contains(id) == true
    val position = picker.userPosition
    val distance = remember(position, item.anchor) { displayDistance(position, item.anchor) }
    Row(Modifier.fillMaxWidth().padding(start = if (backLabel != null) 6.dp else 20.dp, end = 12.dp, bottom = 10.dp)) {
        if (backLabel != null) CardButton(backLabel, Glyph.Back, ink, picker::back)
        Column(Modifier.weight(1f).padding(top = 4.dp)) {
            BasicText(item.title, maxLines = 3, overflow = TextOverflow.Ellipsis,
                style = TextStyle(ink, 24.sp, FontWeight.Bold, letterSpacing = (-0.5).sp))
            FlowRow(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val summary = listOfNotNull(item.kind.takeUnless { it == item.title }, distance).joinToString("  ·  ")
                if (summary.isNotEmpty()) {
                    BasicText(summary, style = TextStyle(ink.copy(alpha = 0.72f), 15.sp))
                }
                if (schedule != null) {
                    val color = if (!schedule.open) ink.copy(alpha = 0.8f)
                        else if (picker.dark) Color(0xff6addac) else Color(0xff107952)
                    val separator = if (summary.isEmpty()) "" else "·  "
                    BasicText(separator + schedule.status, style = TextStyle(color, 15.sp, FontWeight.SemiBold))
                }
            }
        }
        CardButton(if (saved) "Удалить из закладок" else "Сохранить", Glyph.Bookmark,
            if (saved) accent else ink, onClick = { UserData.toggleBookmark(id) }, filled = saved)
        CardButton("Закрыть", Glyph.Close, ink, close)
    }
}

internal fun Context.open(intent: Intent, onOpened: () -> Unit = {}) {
    try {
        startActivity(intent)
        onOpened()
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(this, "Нет приложения для этого действия", Toast.LENGTH_SHORT).show()
    }
}

private fun Context.copy(value: String) {
    getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("Rowan Maps", value))
    if (android.os.Build.VERSION.SDK_INT < 33) Toast.makeText(this, "Скопировано", Toast.LENGTH_SHORT).show()
}

@Composable
private fun CardContent(item: Selection, schedule: Schedule?, accent: Color, expand: () -> Unit) {
    val context = LocalContext.current
    val feature = item.feature
    val card = feature.card
    val site = card.website?.let { (if ("://" in it) it else "https://$it").toUri() }
        ?.takeIf { it.scheme in listOf("https", "http") && !it.host.isNullOrBlank() }
    val link = "https://www.openstreetmap.org/${feature.osmType.name.lowercase()}/${feature.osmId}"
    val coordinates = (feature.position ?: feature.place?.position)?.let { "${it.latE7 / 1e7}, ${it.lonE7 / 1e7}" }
    val location = card.address ?: card.buildingAddress
    val address = location?.let { listOfNotNull(it, card.city).joinToString(", ") }
    fun contact(intent: Intent) = context.open(intent) {
        UserData.record(feature.featureId, UserAction.CONTACT)
    }
    fun dial(number: String) = contact(Intent(Intent.ACTION_DIAL, Uri.fromParts("tel", number, null)))
    FlowRow(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val phone = card.phones.firstOrNull()
        if (phone != null) {
            Action("Позвонить", Glyph.Phone, accent, Modifier.weight(1f)) { dial(phone) }
        }
        if (site != null) {
            Action("Сайт", Glyph.Web, accent.takeIf { phone == null }, if (phone == null) Modifier.weight(1f) else Modifier) {
                contact(Intent(Intent.ACTION_VIEW, site))
            }
        }
        if (phone == null && site == null) {
            val label = when {
                address != null -> "Адрес"
                coordinates != null -> "Координаты"
                else -> "Ссылка"
            }
            Action(label, Glyph.Copy, accent, Modifier.weight(1f)) {
                context.copy(address ?: coordinates ?: link)
            }
        }
        Action("Поделиться", Glyph.Share, null, Modifier.weight(1f)) {
            val share = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                val sharedAddress = card.buildingAddress?.let { "Адрес: $it" } ?: card.address
                putExtra(Intent.EXTRA_TEXT, listOfNotNull(item.title, sharedAddress, card.city, link).distinct().joinToString("\n"))
            }
            context.open(Intent.createChooser(share, null))
        }
    }
    Column(Modifier.padding(horizontal = 20.dp)) {
        if (address != null && card.buildingAddress != null) {
            Detail(Glyph.Pin, "Адрес", address, Glyph.Copy) { context.copy(address) }
        } else if (address != null && card.address != item.title) {
            Detail(Glyph.Pin, card.address ?: address, card.city, Glyph.Copy) { context.copy(address) }
        } else {
            card.city?.let { Detail(Glyph.Pin, it) }
        }
        card.hours?.let { Hours(it, schedule, expand) }
        val contacts = card.phones.isNotEmpty() || site != null || card.email != null
        val (important, other) = card.facts.partition { !contacts || it.kind in keyFacts }
        for (fact in important) FactRow(fact)
        if (contacts) {
            Section("Контакты")
            for (number in card.phones) {
                val formatted = remember(number) {
                    PhoneNumberUtils.formatNumber(number, Locale.getDefault().country) ?: number
                }
                Detail(Glyph.Phone, formatted, trailing = Glyph.Next) { dial(number) }
            }
            if (site != null) {
                Detail(Glyph.Web, site.host.orEmpty(), trailing = Glyph.Link) {
                    contact(Intent(Intent.ACTION_VIEW, site))
                }
            }
            card.email?.let { email ->
                Detail(Glyph.Mail, email, trailing = Glyph.Next) {
                    context.open(Intent(Intent.ACTION_SENDTO, Uri.fromParts("mailto", email, null)))
                }
            }
        }
        if (other.isNotEmpty()) {
            Section("Подробности")
            for (fact in other) FactRow(fact)
        }
        var tagsVisible by remember { mutableStateOf(false) }
        val type = when (feature.osmType) {
            ElementType.NODE -> "Точка"
            ElementType.WAY -> "Контур или линия"
            ElementType.RELATION -> "Отношение"
        }
        val version = feature.osmVersion?.let { " · версия $it" }.orEmpty()
        Detail(Glyph.Code, "Теги OpenStreetMap (${feature.tags.size})",
            trailing = if (tagsVisible) Glyph.Up else Glyph.Down) {
            tagsVisible = !tagsVisible
            if (tagsVisible) expand()
        }
        if (tagsVisible) {
            Detail(Glyph.Info, "$type ${feature.osmId}$version", "Открыть в OpenStreetMap", Glyph.Link) {
                context.open(Intent(Intent.ACTION_VIEW, link.toUri()))
            }
            if (coordinates != null) Detail(Glyph.Coordinates, coordinates, "Координаты", Glyph.Copy) {
                context.copy(coordinates)
            }
            SelectionContainer {
                Column {
                    for ((key, value) in remember(feature) { feature.tags.toSortedMap() }) {
                        val ink = LocalContentColor.current
                        BasicText(key, Modifier.padding(top = 10.dp), style = TextStyle(
                            ink.copy(alpha = 0.7f), 13.sp, fontFamily = FontFamily.Monospace))
                        BasicText(value, Modifier.padding(vertical = 3.dp), style = TextStyle(ink, 15.sp))
                    }
                }
            }
        }
    }
}

private val keyFacts = setOf(FactKind.CUISINE, FactKind.LEVEL, FactKind.FEE, FactKind.STOREYS, FactKind.SPEED)

@Composable
private fun Action(text: String, icon: Glyph, accent: Color?, modifier: Modifier, click: () -> Unit) {
    val ink = LocalContentColor.current
    val color = if (accent == null) ink else if (accent.luminance() < 0.3f) Color.White else Color(0xff27140c)
    Row(
        modifier.heightIn(min = 48.dp).clip(RoundedCornerShape(15.dp))
            .background(accent ?: ink.copy(alpha = 0.065f)).clickable(onClick = click)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        CardIcon(icon, color, Modifier.size(18.dp))
        BasicText(text, Modifier.padding(start = 6.dp), style = TextStyle(color, 14.sp, FontWeight.SemiBold))
    }
}

@Composable
private fun Section(title: String) {
    BasicText(title, Modifier.padding(top = 16.dp, bottom = 8.dp),
        style = TextStyle(LocalContentColor.current, 18.sp, FontWeight.Bold))
}

@Composable
private fun FactRow(fact: Fact) {
    val icon = when (fact.kind) {
        FactKind.WIFI -> Glyph.Wifi
        FactKind.CUISINE, FactKind.TAKEAWAY -> Glyph.Food
        FactKind.STOREYS, FactKind.LEVEL, FactKind.LANES -> Glyph.Layers
        else -> null
    }
    val value = fact.display
    if (value.length > 18 || fact.kind == FactKind.CUISINE) {
        Detail(icon, fact.label, value)
    } else {
        Detail(icon, fact.label, value = value)
    }
}

@Composable
private fun Detail(
    icon: Glyph?,
    title: String,
    subtitle: String? = null,
    trailing: Glyph? = null,
    value: String? = null,
    click: (() -> Unit)? = null,
) {
    val ink = LocalContentColor.current
    val secondary = ink.copy(alpha = 0.72f)
    HorizontalDivider(color = ink.copy(alpha = 0.10f))
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp)
            .then(if (click != null) Modifier.clickable(onClick = click) else Modifier)
            .padding(vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) CardIcon(icon, secondary)
        Column(Modifier.weight(1f).padding(start = if (icon == null) 0.dp else 14.dp, end = 14.dp)) {
            BasicText(title, style = TextStyle(ink, 16.sp, FontWeight.Medium))
            if (subtitle != null) {
                BasicText(subtitle, Modifier.padding(top = 3.dp), style = TextStyle(secondary, 14.sp))
            }
        }
        if (trailing != null) CardIcon(trailing, secondary, Modifier.size(18.dp))
        if (value != null) BasicText(value, Modifier.widthIn(max = 145.dp), style = TextStyle(secondary, 15.sp))
    }
}

@Composable
private fun Hours(raw: String, schedule: Schedule?, expand: () -> Unit) {
    if (schedule == null) {
        Detail(Glyph.Clock, "Часы работы", raw)
        return
    }
    val days = listOf("Понедельник", "Вторник", "Среда", "Четверг", "Пятница", "Суббота", "Воскресенье")
    val daily = schedule.days.distinct().size == 1
    var expanded by remember { mutableStateOf(false) }
    Detail(Glyph.Clock, schedule.days[schedule.today], if (daily) "Ежедневно" else "Сегодня",
        if (expanded) Glyph.Up else Glyph.Down) {
        expanded = !expanded
        if (expanded) expand()
    }
    if (expanded) {
        val ink = LocalContentColor.current
        Column(Modifier.padding(start = 35.dp, bottom = 12.dp)) {
            schedule.days.forEachIndexed { index, hours ->
                val weight = if (index == schedule.today) FontWeight.Bold else FontWeight.Normal
                Row(Modifier.fillMaxWidth().padding(vertical = 5.dp)) {
                    BasicText(days[index], Modifier.weight(1f), style = TextStyle(ink, 14.sp, weight))
                    BasicText(hours, Modifier.widthIn(max = 145.dp), style = TextStyle(ink, 14.sp, weight))
                }
            }
            BasicText(schedule.zone, Modifier.padding(top = 6.dp), style = TextStyle(ink.copy(alpha = 0.65f), 13.sp))
        }
    }
}
