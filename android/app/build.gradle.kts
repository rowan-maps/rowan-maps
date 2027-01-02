plugins {
    id("com.android.application") version "9.0.1"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10"
}

val rowanNdkVersion = "28.2.13676358"
val minAndroid = 26
val workspace = rootDir.parentFile
val sdk = androidComponents.sdkComponents.sdkDirectory

abstract class CargoTask : Exec() {
    @get:OutputDirectory abstract val destination: DirectoryProperty
}

androidComponents.onVariants { variant ->
    val suffix = variant.name.replaceFirstChar { it.uppercase() }
    val targets = android.defaultConfig.ndk.abiFilters.flatMap { listOf("-t", it) }
    val native = tasks.register<CargoTask>("buildRowan$suffix") {
        workingDir(workspace)
        environment("ANDROID_NDK_HOME", sdk.get().dir("ndk/$rowanNdkVersion").asFile)
        // Cargo tracks native sources and toolchain changes itself.
        outputs.upToDateWhen { false }
        commandLine("cargo", "ndk", "--platform", minAndroid, *targets.toTypedArray())
        doFirst {
            args(
                "-o", destination.get().asFile,
                "build", "--locked", "--profile", "mobile", "--lib", "-p", "rowan-ffi",
            )
        }
    }
    val bindings = tasks.register<CargoTask>("generateRowanBindings$suffix") {
        workingDir(workspace)
        val library = native.flatMap { it.destination.file("arm64-v8a/librowan_ffi.so") }
        val config = workspace.resolve("core/ffi/uniffi.toml")
        inputs.files(library, config, workspace.resolve("Cargo.lock"), workspace.resolve("core/ffi/src/bindgen.rs"))
        doFirst {
            commandLine(
                "cargo", "run", "--locked", "-p", "rowan-ffi", "--features", "bindgen",
                "--bin", "rowan-bindgen", "--", "generate", "--language", "kotlin",
                "--no-format", "--config", config, "--out-dir", destination.get().asFile,
                library.get().asFile,
            )
        }
    }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(native, CargoTask::destination)
    variant.sources.kotlin?.addGeneratedSourceDirectory(bindings, CargoTask::destination)
}

android {
    namespace = "app.rowanmaps"
    compileSdk = 36
    ndkVersion = rowanNdkVersion
    defaultConfig {
        applicationId = "app.rowanmaps"
        minSdk = minAndroid
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk.abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86", "x86_64")
    }
    buildFeatures { compose = true }
    sourceSets["main"].assets.directories += "../../assets"
}

dependencies {
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.foundation:foundation:1.9.4")
    implementation("androidx.compose.animation:animation:1.9.4")
    implementation("androidx.compose.material3:material3:1.4.0")
    implementation("org.maplibre.gl:android-sdk-opengl:13.9.0")
    implementation("io.github.rallista:valhalla-mobile:0.6.6")
    implementation("net.java.dev.jna:jna:5.18.1@aar")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}
