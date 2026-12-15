param([switch]$Release)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $buildArgs = @('ndk', '-t', 'arm64-v8a', '-t', 'x86_64', '--platform', '30', '--link-libcxx-shared', '-o', 'android/app/src/main/jniLibs', 'build', '-p', 'majiro-android', '--lib', '-j', '2')
    if ($Release) { $buildArgs += '--release' }
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'Native Android build failed' }
    & ./gradlew.bat -p android assembleDebug assembleRelease --no-daemon --max-workers=2
    if ($LASTEXITCODE -ne 0) { throw 'Android APK build failed' }
} finally { Pop-Location }
