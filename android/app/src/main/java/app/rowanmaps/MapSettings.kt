package app.rowanmaps

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

@Composable
internal fun MapSettings(
    dark: Boolean,
    showZoom: Boolean,
    onZoomChange: (Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val enabled by UserData.enabled.collectAsState()
    var confirming by remember { mutableStateOf(false) }
    val accent = if (dark) Color(0xffff9574) else Color(0xffcf4025)
    val surface = if (dark) Color(0xff202939) else Color.White
    val ink = if (dark) Color(0xffedf2fa) else Color(0xff202939)
    val colors = SwitchDefaults.colors(checkedTrackColor = accent, checkedThumbColor = surface)
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = surface, titleContentColor = ink, textContentColor = ink,
        title = { Text(if (confirming) "Очистить статистику?" else "Настройки") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (confirming) {
                    Text("Статистика взаимодействий с местами будет удалена. Закладки сохранятся.")
                } else {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Кнопки масштаба", Modifier.weight(1f))
                        Switch(
                            checked = showZoom, onCheckedChange = onZoomChange,
                            modifier = Modifier.semantics { contentDescription = "Кнопки масштаба" },
                            colors = colors,
                        )
                    }
                    HorizontalDivider(Modifier.padding(vertical = 14.dp), color = ink.copy(alpha = 0.12f))
                    Text("Персонализация", style = MaterialTheme.typography.titleMedium)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Запоминать знакомые места", Modifier.weight(1f))
                        Switch(
                            checked = enabled == true, enabled = enabled != null,
                            onCheckedChange = UserData::setEnabled,
                            modifier = Modifier.semantics { contentDescription = "Запоминать знакомые места" },
                            colors = colors,
                        )
                    }
                    Spacer(Modifier.height(12.dp))
                    Text("Учитываем просмотры карточек и нажатия на телефон и сайт. Статистика хранится только на устройстве.")
                    if (enabled == false) {
                        Text("Сбор приостановлен. Старую статистику можно удалить.", Modifier.padding(top = 12.dp))
                    }
                }
            }
        },
        dismissButton = {
            TextButton(onClick = { confirming = !confirming }, enabled = enabled != null) {
                Text(if (confirming) "Отмена" else "Очистить статистику", color = ink)
            }
        },
        confirmButton = {
            TextButton(onClick = {
                if (confirming) UserData.clearStatistics()
                onDismiss()
            }) { Text(if (confirming) "Удалить" else "Готово", color = accent) }
        },
    )
}
