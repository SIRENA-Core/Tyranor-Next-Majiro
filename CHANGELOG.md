# 变更记录

## 0.1.0（versionCode 3）

首个发布版本：给 Tyranor Next 用的 Majiro 引擎外置宿主 APK。宿主没有桌面入口，只接受 TYN（或调试时 `adb`）按显式 Intent 拉起；游戏目录只读，存档写在宿主私有目录。引擎基于原 ReMajiro（luoyily/ReMajiro）分叉，由 SIRENA-Core 独立维护，保留 AGPL-3.0。

### 新增 Tyranor Next Android 外置宿主

- 支持 TYN 标准启动协议 v1（`PROTOCOL_VERSION = 1`，`ENGINE = majiro`），解析标准前缀 `com.tyranor.next.extra.*` 下的 `GAME_DIR`、`SETTINGS_JSON`、`LOCALE` 等 extras；旧参数前缀 `com.tyranor.next.majiro.extra.*`（`GAME_DIR`、`LANGUAGE`、`PROFILE`、`GAME_KEY`）保留，便于手动 `adb` 调试。
- 游戏身份与存档沙盒：`GAME_KEY = lowercase_hex(SHA-256(profile + "\0" + canonicalPath)[0..12])`；自动 `profile` 为 `mjo-` + 12 位 hex，由游戏目录顶层 `.arc` 文件（无 `.arc` 时用 `start.mjo`）的文件名与大小指纹生成；旧参数可显式指定合法 `PROFILE`。存档、系统进度、已读标记与设置全部写入宿主私有 `filesDir/games/<GAME_KEY>/userdata/`。
- 目录与权限校验：宿主自行 canonical 化 `GAME_DIR`，要求 `/storage/` 前缀、不在 `Android/data` 与 `Android/obb` 内，且顶层有可读 `.arc` 或 `start.mjo`；游戏目录只读，宿主自行申请「所有文件访问」权限。
- `SETTINGS_JSON`：`gameLanguage` 决定是否挂载补丁目录（游戏目录一级子目录中按名称排序第一个含 `patch.toml` 的目录）；`bgmVolume` / `voiceVolume` / `seVolume` 映射为宿主音频主音量（0..100 对应引擎 0..1000），在引擎启动时应用；`textSpeed` / `readTextSpeed` / `autoSpeed` / `stopVoiceOnAdvance` / `screenEffects` / `spriteAnimation` / `quickBar` 按协议校验后仅记录不应用（当前无对应宿主级引擎字段），无快捷栏实现。
- 后台重启动：记录上次启动参数（目录、档案、旧键语言与设置原文）；游戏进程存活且参数相同则回到原会话，参数变化则结束 `:game` 进程后按新参数重启，进程已被回收则重新启动；进后台时落盘一次系统进度。
- 宿主提示弹窗按 `LOCALE` 显示中文、日文或英文。
- 新增 Android 宿主工程（`android/`）与原生库（`crates/android/`，包 `majiro-android`，`libmajiro.so`，ABI `arm64-v8a` / `x86_64`）、双 ABI 构建脚本、内置 Noto Sans SC Regular 字体（SIL OFL 1.1）、JVM 契约测试（身份推导与启动请求解析）及 CI 构建与手动发布工作流。

### 引擎能力基线（源自原 ReMajiro）

- 格式：Majiro ARC V1 / V2 / V3（含分卷）、MJO 脚本、RCT / RC8 图像、原版 SAV / MSS / readmark 存档读写。
- 虚拟机：Majiro RPG 引擎脚本 VM（外层与内层指令、IR 加载、调度与存档状态）。
- 补丁：IRv1（在原始脚本上以注解叠加翻译，保持存档兼容）与 IRv2（结构化改写脚本并自动重定位地址，实验性）、高分图补丁（任意整数倍缩放）、字体补丁与 FONTCHANGER `hook.ini`。
- 行为档案：`owarusekai` / `ruri` / `paradise` 三款已知档案；Android 宿主对未知目录依次按已有存档魔数、`.env` 分辨率与 ARC 卷命名启发式判定，默认 `owarusekai` 并记录警告。
- 桌面（Windows 原生，winit + wgpu）与 WASM 浏览器端保留原 ReMajiro 能力与既有验证记录；原 ReMajiro 验证作品三款：《終わる世界とバースデイ》《ルリのかさね ～いもうと物語り～》《終わる世界と双子座のパラダイス》。

### 已知限制与未验证

- Android 宿主为初次改造，尚未在真机或模拟器上逐作实测；当前仅完成编译、单元测试与 JVM 契约测试层面的验证，`arm64-v8a` 仅编译。
- 未接入影片解码后端（不依赖 LibVLC），影片缺失时按引擎既有行为记录日志或跳过。
- 输入为最小实现（触摸映射指针、返回键映射鼠标右键、硬件键盘透传），无屏上快捷栏与对话框输入增强。
- TYN 主 App 尚无 Majiro 扫描识别器（主 App 接入待实施）；TYN 扫描识别与卡片拉起尚未验证。
- `SETTINGS_JSON` 中仅 `gameLanguage` 与三项音量有实际效果；速度与开关字段只校验不应用；游戏内修改不回传 TYN。
- 尚未逐作验证导入 PC 原版存档。
