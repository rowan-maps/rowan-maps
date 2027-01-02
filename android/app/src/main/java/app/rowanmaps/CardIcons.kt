package app.rowanmaps

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asComposePath
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.graphics.PathParser

internal enum class Glyph(val path: String) {
    Straight("M12 21V3M5 10l7-7 7 7"),
    Turn("M5 21V11q0-4 4-4h12M16 2l5 5-5 5"),
    Slight("M6 21v-4q0-3 2-5L18 3M10 3h8v8"),
    Sharp("M5 21V7q0-6 5-3l10 10M12 14h8V6"),
    Reverse("M5 21V9a7 7 0 0 1 14 0v8M14 12l5 5 4-5"),
    Fork("M6 21v-5q0-4 3-6l10-7M12 2l7 1-1 7M6 8V3"),
    CircleJunction("M12 22v-5a6 6 0 1 1 6-6h4m-4-4 4 4-4 4"),
    Ferry("M3 19q2 3 6 0 3 3 6 0 4 3 6 0M6 16l-3-5 9-3 9 3-3 5M6 10V5h12v5M12 5V2"),
    Stairs("M2 20h5v-5h5v-5h5V5h5"),
    Finish("M5 22V3m0 1c5-5 9 5 15 0v10c-6 5-10-5-15 0"),
    Route("M5 15a3 3 0 1 0 0 6 3 3 0 1 0 0-6ZM19 3a3 3 0 1 0 0 6 3 3 0 1 0 0-6ZM8 18h10a3 3 0 1 0 0-6H6a3 3 0 1 1 0-6h10"),
    Swap("M7 20V4m-4 4 4-4 4 4m6-4v16m-4-4 4 4 4-4"),
    Grip("M4 8h16M4 12h16M4 16h16"),
    Car("M3 16v-5l2-6q.4-1 2-1h10q1.6 0 2 1l2 6v5q0 1-1 1H4q-1 0-1-1ZM4 10h16M5 18v2M19 18v2M6 13.5h2M16 13.5h2"),
    Walk("M14 1.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3ZM6 12l1-4 5-2 2 4 4 2m-6-6-2 8 4 3 1 5m-5-8-2 4-4 3"),
    Bike("M5 12.5a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM19 12.5a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM5 16.5l4-8h7l-4 8H5m7 0L8 6H5m14 10.5L15 4h3"),
    Road("M4 21 7 3M20 21 17 3M12 3v3m0 4v4m0 4v3"),
    Complete("M5 19 19 5M6 5h13v13"),
    Building("M5 21V3h14v18H5ZM9 7h1m4 0h1m-6 4h1m4 0h1m-5 10v-6h4v6"),
    Map("M3 5l6-2 6 2 6-2v16l-6 2-6-2-6 2zM9 3v16m6-14v16"),
    Display("M12 2a10 10 0 1 0 10 10A10 10 0 0 1 12 2Z"),
    Download("M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4"),
    Search("M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM15 15l6 6"),
    Plus("M4 12h16M12 4v16"),
    Minus("M4 12h16"),
    Settings("M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0"),
    Close("M6 6l12 12M6 18L18 6"),
    Back("M15 5l-7 7 7 7"),
    Next("M9 6l6 6-6 6"),
    Down("M6 9l6 6 6-6"),
    Up("M6 15l6-6 6 6"),
    Bookmark("M6 21V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v16l-6-4z"),
    Pin("M19.5 10c0 5-7.5 12-7.5 12S4.5 15 4.5 10a7.5 7.5 0 0 1 15 0Zm-5.1 0a2.4 2.4 0 1 1-4.8 0 2.4 2.4 0 1 1 4.8 0"),
    Clock("M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM12 6.5V12l3.5 2"),
    Copy("M9 8h10a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1ZM4 16V4a1 1 0 0 1 1-1h10"),
    Share("M18 8a3 3 0 1 1 0-6 3 3 0 1 1 0 6ZM6 15a3 3 0 1 1 0-6 3 3 0 1 1 0 6Zm12 7a3 3 0 1 1 0-6 3 3 0 1 1 0 6ZM8.6 10.5l6.8-4M8.6 13.5l6.8 4"),
    Phone("M6 3H4a2 2 0 0 0-2 2c1 9 8 16 17 17a2 2 0 0 0 2-2v-3a2 2 0 0 0-1.6-2l-3.1-.7a2 2 0 0 0-1.9.5L13 16a17 17 0 0 1-5-5l1.2-1.4a2 2 0 0 0 .5-2L8.6 4.5A2 2 0 0 0 6 3Z"),
    Web("M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM2.5 12h19M12 2.5c-5.5 5-5.5 14 0 19 5.5-5 5.5-14 0-19Z"),
    Mail("M2 5h20v14H2zM2 6l10 7 10-7"),
    Layers("M2 8l10-5 10 5-10 5zM2 12l10 5 10-5M2 16l10 5 10-5"),
    Food("M4 3v6a3 3 0 0 0 6 0V3M7 3v18m12 0V3c-3 1-5 6-5 11h5"),
    Wifi("M2 8q10-8 20 0M5 12q7-6 14 0M8.5 15.5q3.5-3 7 0M12 19h.1"),
    Info("M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM12 11v5m0-9h.01"),
    Code("M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16"),
    Link("M8 16L20 4M10 4h10v10M5 6H4v14h14v-2"),
    Coordinates("M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0ZM12 1v5m0 12v5M1 12h5m12 0h5M12 12h.01"),
}

@Composable
internal fun CardIcon(glyph: Glyph, color: Color, modifier: Modifier = Modifier, filled: Boolean = false) {
    val path = remember(glyph) { PathParser.createPathFromPathData(glyph.path).asComposePath() }
    Canvas(modifier.size(21.dp)) {
        scale(size.minDimension / 24f, pivot = Offset.Zero) {
            if (filled) drawPath(path, color)
            drawPath(path, color, style = Stroke(1.85f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

@Composable
internal fun CardButton(label: String, icon: Glyph, ink: Color, onClick: () -> Unit, filled: Boolean = false) {
    Box(
        Modifier.size(48.dp).clip(CircleShape).clickable(onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(36.dp).background(ink.copy(alpha = 0.075f), CircleShape), contentAlignment = Alignment.Center) {
            CardIcon(icon, ink, Modifier.size(19.dp), filled)
        }
    }
}
