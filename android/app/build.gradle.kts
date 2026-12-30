plugins {
    id("com.android.application") version "9.0.1"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10"
}

android {
    namespace = "app.rowanmaps"
    compileSdk = 36
    defaultConfig {
        applicationId = "app.rowanmaps"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }
    buildFeatures { compose = true }
    sourceSets["main"].assets.srcDirs("../../assets", "../../data/maps")
    androidResources { noCompress += "pmtiles" }
}

tasks.named("preBuild") {
    doFirst {
        check(file("../../data/maps/spb.pmtiles").isFile) {
            "Run python3 scripts/download_map.py from the repository root first."
        }
    }
}

dependencies {
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.foundation:foundation:1.9.4")
    implementation("org.maplibre.gl:android-sdk-opengl:13.9.0")
}
