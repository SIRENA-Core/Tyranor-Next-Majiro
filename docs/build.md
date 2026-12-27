# 本地构建与检查

[按改动选择检查](../AGENTS.md#6-按改动范围检查与交付) · [TYN 集成说明](tyn-integration.md) · [CI 配置](../.github/workflows/build.yml)

以下命令从仓库根目录执行：Windows 用 PowerShell 7，macOS / Linux 用 bash。按需选择命令，逐条确认退出码为 0。Cargo、Gradle 与设备测试串行执行，按 16 GB 内存预算用 `-j 2` 限制并行度。文档检查只需 Git 与 Python 3。

## 文档检查

```bash
git diff --check
git diff --cached --check
git status --short
```

本仓库不含样本排序校验脚本，README 作品表与新增文档需人工核对：相对链接、标题锚点、源码路径、命令参数和版本号。别漏掉未跟踪的新文档。

## Rust 与跨平台检查

前置：Rust stable（Windows 桌面构建需原生编译工具链）；WASM 构建需 `rustup target add wasm32-unknown-unknown`。

```bash
cargo test --workspace --locked -j 2
cargo build --release --bin owarusekai --bin ruri --bin paradise --locked -j 2
cargo build -p platform-web --target wasm32-unknown-unknown --locked -j 2
```

可选：仓库已有统一检查 runner `python3 tools/run_checks.py`（Windows 可用 `python tools/run_checks.py`），按套件串行运行 `cargo check --workspace --all-targets`、`cargo test --workspace --lib` / `--tests` 及交叉目标检查（缺 target 时跳过），输出 `target/checks-report.json`；`--skip-slow` 跳过交叉目标。它不能替代上面的 `--locked` 检查。

核对各测试组的失败数和跳过项。桌面与 WASM 编译分别检查桌面程序和浏览器后端，不能证明运行时画面或设备兼容。

## 启动契约测试

JDK 17 的 `javac` 与 `java` 需在 PATH。测试以合成目录为输入，无需 Android SDK。保留两组测试输出，分别检查身份推导和请求解析。

```bash
javac -encoding UTF-8 -d target/profile-tests -sourcepath android/app/src/main/java android/tests/MajiroProfileTest.java android/tests/MajiroLaunchRequestTest.java
java -cp target/profile-tests com.tyranor.next.majiro.MajiroLaunchRequestTest
java -cp target/profile-tests MajiroProfileTest target/profile-fixtures
```

`MajiroProfileTest` 的第二个参数是运行时创建合成游戏目录的工作目录。JVM 测试覆盖 `mjo-` 自动档案、`GAME_KEY` 推导与新旧请求解析；`SETTINGS_JSON` 校验、目录校验与后台重启等行为由 Rust 单元测试和设备走查覆盖。JVM 测试不覆盖系统权限、后台进程或 TYN 扫描。

## Android 双架构构建

使用 JDK 17、Rust stable（`aarch64-linux-android`、`x86_64-linux-android`）、cargo-ndk 4.1.2、Android SDK platform 36、build-tools 36.0.0、NDK 27.3.13750724。用仓库 wrapper（Gradle 9.5.1、AGP 9.2.1）。工程关闭 SDK 自动下载，先配置 `ANDROID_HOME`。仅缺组件时用已配置的 SDK 命令行工具和 Rust 工具链安装对应项：

```bash
sdkmanager 'ndk;27.3.13750724' 'platforms;android-36' 'build-tools;36.0.0'
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked -j 2
```

[应用配置](../android/app/build.gradle.kts)默认 `ndkVersion = "27.3.13750724"`；本地使用其他已安装版本时，可在直接调用 Gradle 时加 `-PmajiroNdkVersion=<已安装版本>` 覆盖（同时把 `ANDROID_NDK_HOME` 指向对应 NDK）。

构建时在当前会话指定 NDK，再运行对应平台的脚本：

Windows PowerShell：

```powershell
$env:ANDROID_NDK_HOME = Join-Path $env:ANDROID_HOME 'ndk/27.3.13750724'
./tools/build-android.ps1 -Release
```

macOS / Linux bash：

```bash
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.3.13750724"
./tools/build-android.sh --release
```

[构建脚本（PowerShell）](../tools/build-android.ps1) / [构建脚本（bash）](../tools/build-android.sh) 的 `-Release` / `--release` 只控制 Rust 优化。脚本先执行 `cargo ndk -t arm64-v8a -t x86_64 --platform 30 --link-libcxx-shared -o android/app/src/main/jniLibs build -p majiro-android --lib -j 2 [--release]` 生成 `android/app/src/main/jniLibs/<ABI>/libmajiro.so`（保留 cargo-ndk 提供的 `libc++_shared.so`），再由 Gradle 执行 `gradlew -p android assembleDebug assembleRelease --no-daemon --max-workers=2`。[应用配置](../android/app/build.gradle.kts)在打包前校验两套原生库齐全（`verifyNative`），并把 `LICENSE`、`NOTICE`、`docs/third-party.md` 收集进 APK（`stageNotices`）。

只有两套原生库与当前源码、依赖、工具链一致，且只改 Java 或 Android 资源时，才可复用库并单跑 `./gradlew -p android assembleDebug --no-daemon --max-workers=2`（Windows 用 `./gradlew.bat`）。缺库或版本存疑时重新跑完整脚本，不绕过检查。

输出在 `android/app/build/outputs/apk/`：检查 `debug/app-debug.apk`（本地调试签名）、`release/app-release-unsigned.apk`（未签名）和包内两种 ABI（`libmajiro.so` 与 `libc++_shared.so`）。默认包名与正式版相同，测试前确认签名和数据隔离，禁止卸载正式版解决冲突。并存测试须让配套 TYN 指向测试宿主，临时包名改动不提交。

## 发布边界

推送 `main` 会触发常规 CI。正式发布须另获明确授权，从 `main` 手动运行 **Build and test** 工作流并传入未使用的 `release_tag`（`v<主版本>.<次版本>.<修订号>`）。工作流核对分支为 `main`、标签格式与标签不存在，核对 [`android/app/build.gradle.kts`](../android/app/build.gradle.kts) 的 `versionName` 行与 [`CHANGELOG.md`](../CHANGELOG.md) 的 `## <版本>（` 同版本段，截取该段作为发布说明；用仓库 secrets（`ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD`）经 `zipalign` / `apksigner` 签名并验签，用 `aapt2 dump badging` 核对包名、`versionCode` / `versionName` 与 `arm64-v8a`、`x86_64` 双 ABI，最后发布 `Tyranor-Next-Majiro.apk`、`SHA256SUMS.txt`、`LICENSE`、`NOTICE`。复核标签、资产与校验值，不分发本机构建。

发版前先递增 `android/app/build.gradle.kts` 的 `versionCode` / `versionName`，并在 `CHANGELOG.md` 顶部新增 `## <版本>（versionCode <n>）` 条目（全角括号），保持二者一致。

## 无窗口会话的影片接口

启用 `engine/session-video` 后，宿主可在创建 CoreSession 前调用 `EngineHost::with_movie_driver` 注入独立的 `MovieDriver`。引擎负责查找影片、校验区间、解释等待和跳过条件、创建和刷新纹理页。驱动在会话线程上管理解码、音量和时钟，轮询时不得阻塞等待下一帧。输出新画面时递增 revision，纹理模式下应在启动时提供视频尺寸。宿主在播放期间需持续推进会话。全屏和纹理影片沿用同一个原生槽位。

此功能默认关闭，Android、桌面和 Web 原有播放器无需注入。会话驱动允许使用线程内对象，启用时应将宿主保留在创建线程。

```sh
cargo test --locked -p engine --no-default-features --features session-video --test session_movie -j 2
cargo test --locked -p shell --no-default-features --features engine/session-video -j 2
```
