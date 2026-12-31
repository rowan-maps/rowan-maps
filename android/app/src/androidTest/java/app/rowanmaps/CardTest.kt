package app.rowanmaps

import app.rowanmaps.core.openingWeek
import java.time.LocalDateTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CardTest {
    @Test
    fun showsLocalHoursAcrossLunchBreakAndAtClosing() {
        val monday = LocalDateTime.of(2026, 12, 21, 12, 30)
        val week = openingWeek("Mo-Fr 09:00-13:00,14:00-18:00; Sa,Su off", monday.toLocalDate().toEpochDay().toInt())
        fun at(time: LocalDateTime) = checkNotNull(schedule(week, time, "Europe/Moscow"))
        assertEquals("Открыто до 13:00", at(monday).status)
        assertEquals("Закрыто до 14:00", at(monday.withHour(13)).status)
        assertEquals("Закрыто", at(monday.withHour(18).withMinute(0)).status)
        assertEquals("Выходной", at(monday).days[6])
        assertEquals("Закрыто", at(monday.plusDays(6)).status)
    }

    @Test
    fun distinguishesAllDayHoursFromUnknownSchedules() {
        val now = LocalDateTime.of(2026, 12, 21, 12, 30)
        val firstDay = now.toLocalDate().toEpochDay().toInt()
        assertEquals("Круглосуточно", schedule(openingWeek("24/7", firstDay), now, "UTC")?.status)
        assertNull(schedule(openingWeek("sunrise-sunset", firstDay), now, "UTC"))
    }
}
