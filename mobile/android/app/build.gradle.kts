plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "top.mcschematic.dsc_mobile"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "top.mcschematic.dsc_mobile"
        manifestPlaceholders["launcherLabel"] = "DSC"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = 36
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    val preview = providers.environmentVariable("DSC_ANDROID_TEST_BUILD").orNull == "1"
    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            manifestPlaceholders["launcherLabel"] = "DSC Debug"
        }
        release {
            // Production is unsigned here. Only the isolated signing step receives the key.
            if (preview) {
                applicationIdSuffix = ".preview"
                manifestPlaceholders["launcherLabel"] = "DSC 测试版"
                signingConfig = signingConfigs.getByName("debug")
            } else {
                signingConfig = null
            }
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
