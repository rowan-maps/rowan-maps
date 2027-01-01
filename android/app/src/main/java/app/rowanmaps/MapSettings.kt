package app.rowanmaps

import android.content.Context
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import app.rowanmaps.core.RegionInfo
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import kotlinx.coroutines.launch

internal fun Context.openMapLicence() {
    open(Intent(Intent.ACTION_VIEW, "https://www.openstreetmap.org/copyright".toUri()))
}

private enum class Section(val title: String, val hint: String, val icon: Glyph) {
    Regions("Офлайн-карты", "Регионы и обновления", Glyph.Download),
    Map("Карта и управление", "Профиль карты, кнопки и жесты", Glyph.Map),
    Appearance("Оформление и язык", "Тема, интерфейс и подписи на карте", Glyph.Display),
    Search("Поиск и персонализация", "Знакомые места и история поиска", Glyph.Search),
    About("О приложении", "Rowan Maps, исходный код и лицензии", Glyph.Info),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MapSettings(
    dark: Boolean,
    region: RegionInfo?,
    showZoom: Boolean,
    onZoomChange: (Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    var section by rememberSaveable { mutableStateOf<Section?>(null) }
    val accent = if (dark) Color(0xffff9574) else Color(0xffcf4025)
    val surface = if (dark) Color(0xff202939) else Color.White
    val ink = if (dark) Color(0xffedf2fa) else Color(0xff202939)
    val context = LocalContext.current
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = state,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        containerColor = surface, contentColor = ink,
        dragHandle = { BottomSheetDefaults.DragHandle(color = ink.copy(alpha = 0.2f)) },
    ) {
        BackHandler(enabled = section != null) { section = null }
        Row(
            Modifier.fillMaxWidth().padding(start = if (section == null) 22.dp else 8.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (section != null) CardButton("Назад", Glyph.Back, ink, { section = null })
            Text(section?.title ?: "Настройки", Modifier.weight(1f), fontSize = 23.sp, fontWeight = FontWeight.Bold)
            CardButton("Закрыть", Glyph.Close, ink, onClick = {
                scope.launch {
                    state.hide()
                    onDismiss()
                }
            })
        }
        key(section) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 12.dp)) {
                when (section) {
                    null -> {
                        for (item in Section.entries) {
                            Row(
                                Modifier.fillMaxWidth().clickable { section = item }.padding(horizontal = 20.dp, vertical = 11.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Box(Modifier.size(40.dp).background(ink.copy(alpha = 0.065f), CircleShape),
                                    contentAlignment = Alignment.Center) {
                                    CardIcon(item.icon, ink)
                                }
                                Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                                    Text(item.title, fontSize = 17.sp, fontWeight = FontWeight.Medium)
                                    Text(item.hint, color = ink.copy(alpha = 0.7f), fontSize = 14.sp)
                                }
                                CardIcon(Glyph.Next, ink.copy(alpha = 0.55f), Modifier.size(18.dp))
                            }
                        }
                        HorizontalDivider(Modifier.padding(horizontal = 22.dp, vertical = 8.dp), color = ink.copy(alpha = 0.1f))
                        LicenceRow(accent)
                    }
                    Section.Regions -> {
                        val date = region?.osmTimestamp?.let {
                            Instant.ofEpochSecond(it).atZone(ZoneOffset.UTC).format(DateTimeFormatter.ofPattern("dd.MM.yyyy"))
                        }
                        if (region == null) {
                            SettingRow("Нет установленной карты")
                        } else {
                            SettingRow("Установленный регион", region.regionId)
                            if (date != null) SettingRow("Дата данных", date)
                        }
                        PreviewSetting("Скачать регион")
                        PreviewSetting("Автообновление карт")
                    }
                    Section.Map -> {
                        Toggle("Кнопки масштаба", showZoom, accent, onZoomChange)
                        SettingRow("Масштаб одной рукой", "Коснитесь карты дважды и, не отпуская палец, проведите вверх или вниз.")
                        PreviewSetting("Профиль карты", "Пешком, на велосипеде или на машине")
                        PreviewSetting("Управление левой рукой")
                    }
                    Section.Appearance -> {
                        PreviewSetting("Тема", "Как в системе")
                        PreviewSetting("Язык приложения", "Русский")
                        PreviewSetting("Язык подписей на карте", "Местные названия")
                        PreviewSetting("Размер подписей")
                    }
                    Section.Search -> SearchSettings(accent, surface)
                    Section.About -> {
                        SettingRow("Rowan Maps", "Офлайн-карты на основе OpenStreetMap")
                        TextButton(onClick = {
                            context.open(Intent(Intent.ACTION_VIEW, "https://github.com/rowan-maps/rowan-maps".toUri()))
                        }, modifier = Modifier.padding(horizontal = 14.dp)) {
                            Text("Исходный код · Apache 2.0", color = accent)
                        }
                        LicenceRow(accent)
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingRow(title: String, hint: String? = null, modifier: Modifier = Modifier, end: @Composable () -> Unit = {}) {
    val ink = LocalContentColor.current
    Row(modifier.fillMaxWidth().padding(horizontal = 22.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 8.dp)) {
            Text(title, fontSize = 16.sp, fontWeight = FontWeight.Medium)
            if (hint != null) Text(hint, fontSize = 14.sp, color = ink.copy(alpha = 0.7f))
        }
        end()
    }
}

@Composable
private fun PreviewSetting(title: String, hint: String? = null) {
    SettingRow(title, hint) {
        Text("Скоро", color = LocalContentColor.current.copy(alpha = 0.6f), fontSize = 13.sp)
    }
}

@Composable
private fun LicenceRow(accent: Color) {
    val context = LocalContext.current
    SettingRow("© OpenStreetMap contributors", "Open Database License (ODbL) 1.0",
        Modifier.clickable(onClickLabel = "Данные карты и лицензия") { context.openMapLicence() }) {
        CardIcon(Glyph.Link, accent)
    }
}

@Composable
private fun Toggle(title: String, checked: Boolean?, accent: Color, onChange: (Boolean) -> Unit) {
    SettingRow(title, modifier = Modifier.toggleable(
        value = checked == true, enabled = checked != null, role = Role.Switch, onValueChange = onChange,
    )) {
        Switch(
            checked = checked == true, enabled = checked != null, onCheckedChange = null,
            colors = SwitchDefaults.colors(checkedTrackColor = accent, checkedThumbColor = Color.White),
        )
    }
}

@Composable
private fun SearchSettings(accent: Color, surface: Color) {
    val enabled by UserData.enabled.collectAsState()
    val historyEnabled by UserData.historyEnabled.collectAsState()
    var confirming by rememberSaveable { mutableStateOf(false) }
    var clearingHistory by rememberSaveable { mutableStateOf(false) }
    val ink = LocalContentColor.current
    Toggle("Запоминать знакомые места", enabled, accent, UserData::setEnabled)
    Text(
        if (enabled == false) "Персонализация отключена. Статистика хранится на устройстве, пока вы её не удалите."
        else "Чтобы знакомые места находились быстрее, учитываем закладки, просмотры карточек и нажатия на телефон и сайт. Статистика хранится на устройстве.",
        Modifier.padding(horizontal = 22.dp), fontSize = 14.sp, color = ink.copy(alpha = 0.7f),
    )
    TextButton(onClick = { confirming = true }, enabled = enabled != null, modifier = Modifier.padding(horizontal = 14.dp)) {
        Text("Очистить статистику", color = accent)
    }
    HorizontalDivider(Modifier.padding(horizontal = 22.dp, vertical = 8.dp), color = ink.copy(alpha = 0.1f))
    Toggle("Сохранять историю поиска", historyEnabled, accent, UserData::setHistoryEnabled)
    Text("На устройстве сохраняются последние 100 выбранных мест и подтверждённых запросов.",
        Modifier.padding(horizontal = 22.dp), fontSize = 14.sp, color = ink.copy(alpha = 0.7f))
    TextButton(onClick = { clearingHistory = true }, enabled = historyEnabled != null,
        modifier = Modifier.padding(horizontal = 14.dp)) {
        Text("Очистить историю поиска", color = accent)
    }
    if (clearingHistory) ClearHistoryDialog(surface, ink, accent) { clearingHistory = false }
    if (confirming) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            containerColor = surface, titleContentColor = ink, textContentColor = ink,
            title = { Text("Очистить статистику?") },
            text = { Text("Статистика взаимодействий с местами будет удалена. Закладки сохранятся.") },
            dismissButton = { TextButton(onClick = { confirming = false }) { Text("Отмена", color = ink) } },
            confirmButton = {
                TextButton(onClick = {
                    UserData.clearStatistics()
                    confirming = false
                }) { Text("Удалить", color = accent) }
            },
        )
    }
}

@Composable
internal fun ClearHistoryDialog(surface: Color, ink: Color, accent: Color, close: () -> Unit) {
    AlertDialog(
        onDismissRequest = close,
        containerColor = surface, titleContentColor = ink, textContentColor = ink,
        title = { Text("Очистить историю поиска?") },
        text = { Text("Запросы и выбранные места исчезнут из истории всех регионов. Закладки и статистика сохранятся.") },
        dismissButton = { TextButton(onClick = close) { Text("Отмена", color = ink) } },
        confirmButton = {
            TextButton(onClick = {
                UserData.clearHistory()
                close()
            }) { Text("Удалить", color = accent) }
        },
    )
}
