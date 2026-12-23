plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "me.rustbeam.cast.receiver"
    compileSdk = 34

    defaultConfig {
        applicationId = "me.rustbeam.cast.receiver"
        minSdk = 25
        targetSdk = 34
        versionCode = 3
        versionName = "0.2.1"

        ndk {
            // Fire TV Stick 4K / Max / Cube and modern Android TV devices are arm64-v8a or armeabi-v7a.
            // x86_64 is included for Android TV emulators.
            abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    sourceSets {
        getByName("main") {
            java.srcDirs("src/main/kotlin")
            // Prebuilt libvb_ffi.so per ABI placed in app/src/main/jniLibs/<abi>/libvb_ffi.so
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.leanback:leanback:1.0.0")
    implementation("com.google.zxing:core:3.5.3")
}
