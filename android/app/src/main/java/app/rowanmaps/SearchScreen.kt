package app.rowanmaps

import android.util.Log
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.rowanmaps.core.Coordinates
import app.rowanmaps.core.SearchResult
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@Composable
internal fun SearchScreen(picker: MapSelection, close: () -> Unit) {
    val region = picker.region
    val center = remember(picker) {
        val target = picker.map.cameraPosition.target ?: region.bounds.center
        Coordinates((target.longitude * 1e7).roundToInt(), (target.latitude * 1e7).roundToInt())
    }
    val ink = if (picker.dark) Color(0xffedf2fa) else Color(0xff202939)
    val surface = if (picker.dark) Color(0xff202939) else Color.White
    val accent = if (picker.dark) Color(0xffff9574) else Color(0xffcf4025)
    val field = if (picker.dark) Color(0xff303c50) else Color(0xfff1f3f6)
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val pager = rememberPagerState { 2 }
    val scope = rememberCoroutineScope()
    var input by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue()) }
    var editing by rememberSaveable { mutableStateOf(true) }
    val query = input.text.trim()
    val compact = with(LocalConfiguration.current) { screenWidthDp >= 550 && screenWidthDp > screenHeightDp }
    val offset = remember { Animatable(1f) }
    LaunchedEffect(Unit) {
        if (editing) {
            focus.requestFocus()
            keyboard?.show()
        }
        offset.animateTo(0f, tween(220))
    }
    fun dismiss() {
        manager.clearFocus()
        close()
    }
    fun submit(value: String) {
        if (!searchable(value)) return
        editing = false
        manager.clearFocus()
        input = TextFieldValue(value, TextRange(value.length))
        UserData.rememberQuery(region.id, value)
    }
    BackHandler { dismiss() }
    val tabs: @Composable (Modifier) -> Unit = { modifier ->
        Row(modifier.background(field, RoundedCornerShape(16.dp)).padding(3.dp)) {
            listOf("Категории", "История").forEachIndexed { index, title ->
                val selected = pager.currentPage == index
                Box(
                    Modifier.weight(1f).heightIn(min = 44.dp).clip(RoundedCornerShape(13.dp))
                        .background(if (selected) surface else Color.Transparent)
                        .selectable(selected, role = Role.Tab) { scope.launch { pager.animateScrollToPage(index) } },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(title, fontSize = 16.sp, fontWeight = FontWeight.SemiBold,
                        color = if (selected) ink else ink.copy(alpha = 0.65f))
                }
            }
        }
    }
    Surface(
        Modifier.fillMaxSize().graphicsLayer { translationY = offset.value * size.height },
        color = surface, contentColor = ink,
    ) {
        Column(Modifier.safeDrawingPadding().padding(top = if (compact) 2.dp else 12.dp)) {
            Row(
                Modifier.padding(horizontal = 15.dp).fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    Modifier.weight(1f).heightIn(min = if (compact) 48.dp else 54.dp)
                        .background(field, RoundedCornerShape(20.dp)).padding(horizontal = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = ::dismiss, modifier = Modifier.semantics { contentDescription = "Закрыть поиск" }) {
                        CardIcon(Glyph.Back, ink)
                    }
                    BasicTextField(
                        value = input,
                        onValueChange = { input = it; editing = true },
                        singleLine = true,
                        modifier = Modifier.weight(1f).focusRequester(focus).heightIn(min = 48.dp)
                            .semantics { contentDescription = "Поиск" },
                        textStyle = TextStyle(ink, 18.sp),
                        cursorBrush = SolidColor(accent),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { submit(query) }),
                        decorationBox = { inner ->
                            Box(contentAlignment = Alignment.CenterStart) {
                                if (input.text.isEmpty()) {
                                    Text("Искать на карте", fontSize = 17.sp, color = ink.copy(alpha = 0.65f))
                                }
                                inner()
                            }
                        },
                    )
                    if (input.text.isNotEmpty()) {
                        IconButton(onClick = {
                            input = TextFieldValue()
                            editing = true
                            focus.requestFocus()
                            keyboard?.show()
                        }, modifier = Modifier.semantics { contentDescription = "Очистить запрос" }) {
                            CardIcon(Glyph.Close, ink)
                        }
                    }
                }
                if (compact && query.isEmpty()) tabs(Modifier.width(268.dp).padding(start = 12.dp))
            }
            Spacer(Modifier.height(if (compact) 2.dp else 12.dp))
            if (query.isEmpty()) {
                if (!compact) tabs(Modifier.fillMaxWidth().padding(horizontal = 16.dp))
                HorizontalPager(pager, Modifier.weight(1f), verticalAlignment = Alignment.Top) { page ->
                    if (page == 0) SearchCategories(picker, compact, ::submit)
                    else SearchHistory(picker, surface, accent, ::submit, ::dismiss)
                }
            } else {
                SearchResults(picker, center, query, accent, editing, compact, { submit(query) }, ::dismiss)
            }
        }
    }
}

private fun searchable(query: String) =
    query.codePoints().filter { Character.isLetterOrDigit(it) }.limit(2).count() == 2L

@Composable
private fun ColumnScope.SearchResults(
    picker: MapSelection,
    center: Coordinates,
    query: String,
    accent: Color,
    editing: Boolean,
    compact: Boolean,
    submit: () -> Unit,
    close: () -> Unit,
) {
    val ink = LocalContentColor.current
    if (!searchable(query)) {
        Text("Введите хотя бы две буквы или цифры", Modifier.padding(22.dp), color = ink.copy(alpha = 0.7f))
        return
    }
    // Drop the previous list immediately. A cancelled IO request must never
    // populate the state of a newer query.
    var hits by remember(query) { mutableStateOf<List<SearchResult>?>(null) }
    var failed by remember(query) { mutableStateOf(false) }
    LaunchedEffect(query, center) {
        if (editing) delay(100)
        try {
            hits = picker.region.search(query, center, 30)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Log.e("RowanMaps", "Cannot search the installed region", error)
            failed = true
        }
    }
    val rows = hits
    when {
        failed -> Text("Не удалось выполнить поиск", Modifier.padding(22.dp))
        rows == null -> return
        rows.isEmpty() -> Text("Ничего не найдено. Попробуйте другое название или категорию.",
            Modifier.padding(22.dp), color = ink.copy(alpha = 0.7f))
        else -> {
            key(query) {
                LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                    items(rows, key = { it.featureId }) { result ->
                        SearchPlaceRow(picker, result.featureId, result, accent, close)
                    }
                }
            }
            if (editing && !compact) {
                Button(
                    onClick = submit, modifier = Modifier.align(Alignment.CenterHorizontally)
                        .padding(vertical = 10.dp).heightIn(min = 48.dp),
                    shape = CircleShape, colors = ButtonDefaults.buttonColors(containerColor = accent, contentColor = if (picker.dark) Color.Black else Color.White),
                ) {
                    Text("Найти", fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}
