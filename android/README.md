# Android debug build

The APK contains the Neva styles, fonts and sprites. Map data lives in the app's private, non-backed-up storage. This prototype opens one installed region at a time.

Use JDK 17 or later, Android SDK 36, `adb` on `PATH`, Python 3.9+ and the [Rowan map compiler](../tools/map-compiler/README.md). From the repository root, install the debug app on a connected device or emulator:

```sh
android/gradlew -p android :app:installDebug
```

Build a [region directory](../tools/map-compiler/README.md#build-a-region) or obtain an existing one. Install it separately:

```sh
python3 scripts/install_region.py data/ru-saint-petersburg
```

Pass `--serial emulator-5554` or set `ANDROID_SERIAL` to select a device. The script uses `adb run-as`, so it requires a debuggable app. The host runs `map-compiler validate --region` through Cargo. Installing a prebuilt region does not require Tilemaker.

To update the map, run the same script with the new directory. It verifies the transferred files against the manifest before switching the active region and restarting the app. Keep the device connected until the app confirms that MapLibre loaded the map. The previous region is retained until then, so allow space for both copies during an update. The camera is saved by region ID. Clearing app data or uninstalling the app removes the region.

For the browser preview, put the Saint Petersburg region in `data/ru-saint-petersburg`, run `npm ci --prefix preview`, then `node preview/server.mjs` and open [localhost](http://127.0.0.1:8080/). After changing the POI rules in `preview/places.mjs`, regenerate the shared assets with `node preview/generate.mjs` and run `node preview/check.mjs`.
