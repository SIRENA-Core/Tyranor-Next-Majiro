plugins { id("com.android.application") }
val ndkVersionOverride = providers.gradleProperty("majiroNdkVersion").orNull
val stageNotices = tasks.register<Sync>("stageNotices") {
    from(rootDir.resolve("../LICENSE"), rootDir.resolve("../NOTICE"), rootDir.resolve("../docs/third-party.md"))
    into(layout.buildDirectory.dir("generated/notices/licenses"))
}
android {
    namespace = "com.tyranor.next.majiro"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    ndkVersion = ndkVersionOverride ?: "27.3.13750724"
    sourceSets.getByName("main").assets.srcDir(layout.buildDirectory.dir("generated/notices").get().asFile)
    defaultConfig {
        applicationId = "com.tyranor.next.majiro"
        minSdk = 30
        targetSdk = 36
        versionCode = 3
        versionName = "0.1.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    buildTypes { release { isMinifyEnabled = false } }
}
val verifyNative = tasks.register("verifyNative") {
    doLast {
        for (abi in listOf("arm64-v8a", "x86_64")) {
            check(file("src/main/jniLibs/$abi/libmajiro.so").isFile) {
                "Missing $abi/libmajiro.so; run tools/build-android.ps1 or tools/build-android.sh first"
            }
        }
    }
}
tasks.named("preBuild") { dependsOn(verifyNative, stageNotices) }
