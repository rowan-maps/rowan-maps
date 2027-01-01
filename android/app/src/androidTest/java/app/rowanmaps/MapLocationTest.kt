package app.rowanmaps

import android.location.Location
import org.junit.Assert.*
import org.junit.Test

class MapLocationTest {
    @Test
    fun resumeRespectsManualBrowsingForOneDay() {
        val day = 86_400_000L
        val paused = 100_000_000L
        assertTrue(resumeFollowing(false, 0, paused))
        assertFalse(resumeFollowing(false, paused, paused + day))
        assertTrue(resumeFollowing(false, paused, paused + day + 1))
        assertTrue(resumeFollowing(true, paused, paused + 1000))
        assertFalse(resumeFollowing(false, paused, paused - 1000))
    }

    @Test
    fun staleAndOutOfOrderFixesCannotRecenterTheMap() {
        val now = 120_000_000_000L
        fun fix(age: Long, meters: Float) = Location("test").apply {
            elapsedRealtimeNanos = now - age * 1_000_000_000L
            accuracy = meters
        }
        val gps = fix(2, 5f)
        assertFalse(fix(90, 5f).usableFix(now, null))
        assertTrue(fix(90, 1500f).usableFix(now, null, approximate = true))
        assertFalse(fix(3, 3f).usableFix(now, gps))
        assertFalse(fix(1, 1500f).usableFix(now, gps))
        assertTrue(fix(1, 1500f).usableFix(now, null))
        assertTrue(gps.usableFix(now, fix(8, 1500f)))
    }
}
