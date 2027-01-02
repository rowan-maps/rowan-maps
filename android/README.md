# Android debug build

The APK contains the Neva styles, fonts and sprites. Map data lives in the app's private, non-backed-up storage. This prototype opens one installed region at a time.

Use JDK 17 or later, Android SDK 36, Rust 1.90 or later, Python 3.9+ and the [Rowan map compiler](../tools/map-compiler/README.md). Put `adb`, `sdkmanager`, `cargo` and `rustup` on `PATH`. Install the native build tools once:

```sh
sdkmanager "ndk;28.2.13676358"
cargo install cargo-ndk --version 4.1.2 --locked
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
```

From the repository root, install the debug app on a connected device or emulator:

```sh
android/gradlew -p android :app:installDebug
```

Gradle builds [`rowan-ffi`](../core/ffi) with Cargo's `mobile` profile for all four ABIs. It generates Kotlin bindings from the ARM64 library using the same locked UniFFI version. Generated sources and native libraries live under `android/app/build`. Android Studio must inherit a `PATH` that includes `cargo` and `cargo-ndk`.

Build a [region directory](../tools/map-compiler/README.md#build-a-region) or obtain an existing one. Install it separately:

```sh
python3 scripts/install_region.py data/ru-saint-petersburg
```

Pass `--serial emulator-5554` or set `ANDROID_SERIAL` to select a device. The script uses `adb run-as`, so it requires a debuggable app. The host runs `map-compiler validate --region` through Cargo. Installing a prebuilt region does not require Tilemaker.

To update the map, run the same script with the new directory. New regions include the road graph in the same install as the map and search catalog. The script verifies all transferred files against the manifest before switching the active region and restarting the app. Keep the device connected until the app confirms that MapLibre loaded the map. The previous region is retained until then, so allow space for both copies during an update. The camera is saved by region ID. Clearing app data or uninstalling the app removes the region.

The app opens `rowan-region` on an IO worker and closes its read-only catalog when the activity is destroyed. MapLibre reads the PMTiles files directly. For regions with a routing graph, [Valhalla Mobile](https://github.com/Rallista/valhalla-mobile/tree/0.6.6) opens the local `routing.tar` on the first route request. The region owns the engine and closes it with the catalog.

To run the binding tests against the installed region on one device:

```sh
android/gradlew -p android :app:assembleDebugAndroidTest
adb install -r android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell am instrument -w -e featureId 911878 -e category castle app.rowanmaps.test/androidx.test.runner.AndroidJUnitRunner
```

The sample ID is the Peter and Paul Fortress in the Saint Petersburg catalog. For another region, supply a packed `featureId` and optionally its expected primary `category` or `name`. Without a feature ID the lookup test is skipped.

## Map controls

Open the route planner from the bottom bar or a place card. Tap the endpoints to edit them, choose “Добавить точку” to add a stop, drag the handles to reorder stops or remove a stop with ×. Choose a search result or tap a point on the map. The planner supports up to 20 stops. Choose a travel mode, then tap a time, route line or card to select a path.

Tap “Начать” to follow the selected route using foreground location updates. Only the remaining path and upcoming stops stay on the map. The top-left card shows the next maneuver and a second arrow for closely spaced turns. Tap the card or the trip summary to see the remaining steps. The panel shows remaining distance, travel time and estimated local arrival time. If the signal is lost, Rowan keeps the last confirmed progress and hides turn cues. “Вне маршрута” indicates a sustained deviation; the app does not automatically replace the route. Back returns to the planner. After arrival, “Завершить” closes the planner.

Use the + and − buttons or double-tap and drag to zoom with one hand. Tap the compass after rotating the map to face north. The bookmark list and map layers are previews in this build.

Tap “Моё положение” to request foreground location access and center the map. A blue dot and accuracy circle show the device position. Approximate access is supported. On devices with a compass, a blue sector shows the direction the device faces. Tap again to rotate the map with the device, then tap once more to return to north up. The compass appears to the left of the location button only when the map is rotated. Its red tip points north.

The location arrow is gray while browsing, blue while following, and upright with two guide marks in heading mode. Dragging the map stops following; the zoom buttons preserve it. Opening search or a card takes priority over an outstanding location request.

With permission, Rowan resumes location updates when the app returns to the foreground. It restores the previous camera mode for up to 24 hours, then recenters when a fresh position is available inside the installed region. Positions outside the map leave the camera where it is. Updates stop when the activity pauses. The app does not record a location history or request background location or Internet access.

Tap the settings button at the right end of the bottom bar to open the settings sheet. View the installed region and data date, toggle zoom buttons, manage personalization or open the source and licence links. Back returns to the list of sections. Swipe down to dismiss the sheet. Options marked “Скоро” are previews.

The [OpenStreetMap credit](https://www.openstreetmap.org/copyright) appears at startup and fades after five seconds or when selecting an object. Map data and licence information remain available in Settings, following the [OSMF guidelines for interactive maps](https://osmfoundation.org/wiki/Licence/Attribution_Guidelines#Interactive_maps).

## Search

Tap the bottom search bar to open full-screen search. Choose a category, swipe to History or type at least two letters or digits. Choose a category, tap “На карте” or submit with the keyboard to see results on the map.

Search ranks nearby matches from the device position when it is visible on the map, otherwise from the area being explored. Personalization still applies. Distances in results and cards are straight-line distances from the device, even when browsing another neighborhood. Without a fresh fix, results use the map center and cards omit the distance. Opening search never requests location permission.

The editor lists up to 30 matches. Map searches reserve space for those ranked results and supplement them with relevant places across the visible area. The budget depends on screen size and is capped at 200. Large icons yield to small dots when they would overlap.

On maps with an [address index](../tools/map-compiler/README.md#address-index), mixed results are grouped into streets, addresses and places. Tap a street to highlight it, or use the arrow to complete its name and keep typing a house number. A named building appears once, with its address first for an address query. Older maps continue to support place search.

Maps with place-to-street links also support queries like “кафе на Невском”, “аптека на Литейном” and “cafe on Nevsky 28”. A street qualifier matches the address, including secondary place categories. Explicit addresses rank above matches inferred from a containing building. The list and card use the building address when the place has no address of its own. Original OSM tags remain available in the card.

Drag the results sheet to collapse it, see a preview or scroll through the expanded list. Tap a marker or its label to open a card without moving the map. Selecting a list row centers the place. The card's back arrow and system Back restore the previous search and list position. Close the card with × or swipe it away to leave search at the current map position. Tap the query to edit it or × on the results sheet to leave results.

Panning and zooming automatically refresh the results above the sheet. A buffer of nearby points covers the next zoom-out step while the camera moves. Only the current search area contributes to the list.

History keeps the latest 100 confirmed queries and selected places on this device. Each region shows its own entries; selecting a previous query runs it again at the current map center. Remove an entry with its × button. Settings → Search and personalization lets you pause recording or clear history across all regions without changing bookmarks or familiarity scores.

## Selecting objects

Tap a marker, label or visible geometry to open a card. It initially uses up to 55% of the screen. Swipe up to expand it and scroll through the details. Long-press the map or the selected pin to list overlapping objects, such as a café and its building. Tap a row to open the corresponding card; Back returns to the list. Tap the close button to clear the selection.

Cards show the available OSM information, including a collapsible section with original tags. Bookmarks are stored locally by packed feature ID in `user.sqlite`, separately from region files. Calling, email, web links and sharing use Android's system handlers.

Opening hours use the object's `timezone` when present, otherwise an offline estimate from its coordinates. Near time zone boundaries the estimate can be imprecise. When the time zone or schedule cannot be resolved, including holiday and solar-time rules, the card displays the source expression without a live status. Time zone data: [μTZ](https://github.com/docwilco/utz), derived from [timezone-boundary-builder](https://github.com/evansiroky/timezone-boundary-builder) (© OpenStreetMap contributors, ODbL) and simplified using [GHS-POP R2023A](https://human-settlement.emergency.copernicus.eu/ghs_pop2023.php) (European Commission JRC, CC BY 4.0).

Place markers use the packed ID directly. For basemap objects the app resolves the original ID and `osm_type` through Rust. Highlighting follows the selected OSM element across tiles; separate ways with the same street name remain independently selectable.

## Style preview

For the browser preview, put the Saint Petersburg region in `data/ru-saint-petersburg`, run `npm ci --prefix preview`, then `node preview/server.mjs` and open [localhost](http://127.0.0.1:8080/). After changing the POI rules in `preview/places.mjs`, regenerate the shared assets with `node preview/generate.mjs` and run `node preview/check.mjs`.
