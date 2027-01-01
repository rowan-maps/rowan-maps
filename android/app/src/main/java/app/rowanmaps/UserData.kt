package app.rowanmaps

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import android.widget.Toast
import app.rowanmaps.core.NativeUserData
import app.rowanmaps.core.SearchHistoryEntry
import app.rowanmaps.core.UserAction
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal fun openUserData(file: File, legacy: SharedPreferences): NativeUserData {
    val ids = legacy.all.mapNotNull { (key, saved) ->
        if (saved == true) key.toLongOrNull() else null
    }
    val store = NativeUserData.open(file.path, ids)
    // Rust commits the import and its marker together before we remove the source.
    if (legacy.all.isNotEmpty()) legacy.edit().clear().commit()
    return store
}

// One process-wide handle. Closing a card or recreating the activity must not
// cancel a queued bookmark change or the contact action that launched a browser.
internal object UserData {
    @OptIn(ExperimentalCoroutinesApi::class)
    private val dispatcher = Dispatchers.IO.limitedParallelism(1)
    private val worker = CoroutineScope(SupervisorJob() + dispatcher)
    private var store: NativeUserData? = null
    private lateinit var app: Context
    private val saved = MutableStateFlow<Set<Long>?>(null)
    private val personalization = MutableStateFlow<Boolean?>(null)
    val bookmarks = saved.asStateFlow()
    val enabled = personalization.asStateFlow()
    private val saveHistory = MutableStateFlow<Boolean?>(null)
    private val historyChanges = MutableStateFlow(0L)
    val historyEnabled = saveHistory.asStateFlow()
    val historyRevision = historyChanges.asStateFlow()

    fun initialize(context: Context) {
        app = context.applicationContext
        submit { }
    }

    // Observe queued changes before searching, without holding up later writes
    // while the region reader ranks matches.
    suspend fun current(): NativeUserData? = withContext(dispatcher) { store }

    private fun submit(action: NativeUserData.() -> Unit) {
        worker.launch {
            try {
                val data = store ?: openUserData(
                    File(app.noBackupFilesDir, "user.sqlite"),
                    app.getSharedPreferences("bookmarks", Context.MODE_PRIVATE),
                ).also { data ->
                    saved.value = data.bookmarks().toSet()
                    personalization.value = data.personalizationEnabled()
                    saveHistory.value = data.historyEnabled()
                    store = data
                }
                data.action()
            } catch (error: Exception) {
                Log.e("RowanMaps", "Cannot access local user data", error)
                launch(Dispatchers.Main) {
                    Toast.makeText(app, "Не удалось открыть или изменить данные пользователя", Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    fun toggleBookmark(id: Long) = submit {
        val current = checkNotNull(saved.value)
        val add = id !in current
        setBookmark(id, add)
        saved.value = if (add) current + id else current - id
    }

    fun record(id: Long, action: UserAction) {
        val now = System.currentTimeMillis() / 1000
        submit { record(id, action, now) }
    }

    fun setEnabled(value: Boolean) = submit {
        setPersonalizationEnabled(value)
        personalization.value = value
    }

    fun clearStatistics() = submit { this.clearStatistics() }

    suspend fun history(region: String): List<SearchHistoryEntry> = withContext(dispatcher) {
        checkNotNull(store).history(region)
    }

    fun setHistoryEnabled(value: Boolean) = submit {
        this.setHistoryEnabled(value)
        saveHistory.value = value
    }

    fun rememberQuery(region: String, query: String) = submit {
        rememberQuery(region, query, System.currentTimeMillis() / 1000)
        historyChanges.value++
    }

    fun rememberPlace(region: String, id: Long) = submit {
        rememberPlace(region, id, System.currentTimeMillis() / 1000)
        historyChanges.value++
    }

    fun removeHistory(id: Long) = submit {
        this.removeHistory(id)
        historyChanges.value++
    }

    fun clearHistory() = submit {
        this.clearHistory()
        historyChanges.value++
    }
}
