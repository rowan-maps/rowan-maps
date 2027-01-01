package app.rowanmaps

import android.location.Location
import org.junit.Assert.*
import org.junit.Test

class MapLocationTest {
    @Test
    fun compassVisibilityUsesMapRotationAcrossNorth() {
        for (bearing in listOf(0f, 0.3f, -0.3f, 359.9f, 360f)) assertFalse(showCompass(bearing))
        for (bearing in listOf(45f, -90f, 180f, 355f)) assertTrue(showCompass(bearing))
    }

    @Test
    fun compassSuppressesJitterAcrossNorthAndCorrectsMagneticHeading() {
        val filter = HeadingFilter()
        assertEquals(359f, filter.update(-11f, 10f))
        assertNull(filter.update(-9.8f, 10f))
        assertEquals(2f, filter.update(352f, 10f))
        assertNull(filter.update(Float.NaN, 10f))
        assertEquals(270f, filter.update(-100f, 10f))
    }

    @Test
    fun headingModeRequiresFollowingAndExpiresAfterOneDay() {
        val paused = 100_000_000L
        assertTrue(resumeHeading(true, true, paused, paused + 1000))
        assertFalse(resumeHeading(false, true, paused, paused + 1000))
        assertFalse(resumeHeading(true, false, paused, paused + 1000))
        assertFalse(resumeHeading(true, true, paused, paused + 86_400_001))
    }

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
