# Tyranor Next 集成说明

Majiro 外置宿主与 TYN 之间只通过 Intent 和共享存储路径通信。接口约定遵循 TYN 的标准启动协议（`PROTOCOL_VERSION = 1`），本页说明宿主侧的实现。Android 宿主为初次改造，当前仅有编译、单元测试与 JVM 契约测试层面的检查，设备运行待实测，见 [`CHANGELOG.md`](../CHANGELOG.md)。

实现入口见 [Manifest](../android/app/src/main/AndroidManifest.xml)、[请求解析](../android/app/src/main/java/com/tyranor/next/majiro/MajiroLaunchRequest.java)、[目录和身份校验](../android/app/src/main/java/com/tyranor/next/majiro/MajiroLaunchActivity.java)、[身份推导](../android/app/src/main/java/com/tyranor/next/majiro/MajiroProfile.java)、[Android 原生库](../crates/android/)，行为档案定义见 [`crates/engine/src/profile.rs`](../crates/engine/src/profile.rs) 与 [`crates/engine/profiles/`](../crates/engine/profiles/)。

## 组件与版本

| 项目 | 值 |
| --- | --- |
| 包名 | `com.tyranor.next.majiro` |
| 唯一 exported 入口 | `com.tyranor.next.majiro.MajiroLaunchActivity`（无 `MAIN` / `LAUNCHER`，`excludeFromRecents`，`taskAffinity=""`） |
| 运行 Activity（`exported=false`） | `com.tyranor.next.majiro.MajiroActivity`（独立进程 `:game`，`sensorLandscape`，`launchMode=singleTask`，`meta-data` `android.app.lib_name=majiro`） |
| Action | `com.tyranor.next.majiro.action.RUN` |
| minSdk / ABI | 30 / `arm64-v8a`、`x86_64` |
| 当前版本（versionCode / versionName） | `3` / `0.1.0`（见 [`android/app/build.gradle.kts`](../android/app/build.gradle.kts) 与 [`CHANGELOG.md`](../CHANGELOG.md)） |
| 启动协议 `PROTOCOL_VERSION` | 1 |
| Release | 标签 `v<版本>`，资产名固定 `Tyranor-Next-Majiro.apk` |

不声明 `MAIN` / `LAUNCHER`。TYN 用显式组件启动，失败后不回退到隐式 Intent。运行组件 `.MajiroActivity` 不导出，独立进程 `:game`，传感器横屏、`singleTask`，`lib_name=majiro`。宿主自己申请读取游戏目录的“所有文件访问权限”（`MANAGE_EXTERNAL_STORAGE`）。

## versionCode 3 与旧参数

| | 本宿主（versionCode 3） |
| --- | --- |
| 读取的参数 | 标准前缀 `com.tyranor.next.extra.*`；一个标准键都没有时走旧前缀 `com.tyranor.next.majiro.extra.*` |
| `SETTINGS_JSON` | 读取并按支持项应用（旧参数路径不读取标准 extras，按空对象处理） |
| 游戏语言 | `SETTINGS_JSON.gameLanguage`（标准）/ 旧键 `LANGUAGE`（旧参数路径） |

本宿主首次发布即按 TYN 标准协议实现，`versionCode` 定为 `3`，与 TYN 兼容过渡期对宿主版本号的要求（≥2）以及标准协议与设置合并从 versionCode 3 起生效的口径对齐。旧参数路径保留，便于在 TYN 主 App 接入 Majiro 前用手动 `adb` 调试或隔离请求问题。兼容过渡期 TYN 同时发送标准参数和旧键 `GAME_DIR`、`LANGUAGE` 时，任一标准键存在就按标准分支校验，不用旧键补缺；是否仍双发以所测 TYN 版本为准。

## 标准协议（`PROTOCOL_VERSION = 1`）

前缀 `com.tyranor.next.extra.`。除 `PROTOCOL_VERSION` 是 int，其余都是 String。

| 名称 | 宿主行为 |
| --- | --- |
| `PROTOCOL_VERSION` | 只接受 `1`；大于 `1` 提示更新宿主；缺失、不是整数或小于 `1` 拒绝启动 |
| `ENGINE` | 必须是 `majiro` |
| `GAME_DIR` | 游戏目录绝对路径；缺失或空串拒绝启动 |
| `GAME_ID` | 只写日志（哈希），不参与识别、档案和存档 |
| `GAME_NAME` | 只用于提示展示；超过 200 字符按空串处理 |
| `SETTINGS_JSON` | 见下节；缺失或非法按空对象处理 |
| `LOCALE` | BCP 47 标签，只影响宿主的提示弹窗（中文 / 日文，其它语言显示英文；缺省为简体中文），与游戏语言无关 |

`GAME_ID`、`GAME_NAME`、`LOCALE`、`SETTINGS_JSON` 缺失或类型不对不会阻止启动。主 App 不发送 `GAME_KEY`、`PROFILE`、入口脚本，这些都由宿主从游戏数据推导。

## `SETTINGS_JSON`

一个 JSON 对象。除 `gameLanguage` 外，**字段缺省表示保留游戏内现值**。

| 字段 | 取值 | 宿主处理 |
| --- | --- | --- |
| `gameLanguage` | `auto` / `ja` / `zh-CN`，缺省或无效按 `auto` | 决定是否挂载补丁目录（游戏目录一级子目录中按名称排序第一个含 `patch.toml` 的目录）：`ja` 忽略补丁用原版数据；`auto` 找到并成功加载则挂载，失败或无补丁回退原版并记日志；`zh-CN` 必须存在可加载补丁目录，否则启动报错并提示缺少可用的中文补丁目录（`patch.toml`） |
| `bgmVolume` | int 0..100，越界夹到范围 | 映射为宿主音频主音量（0..100 对应引擎 0..1000），在引擎启动时应用；不改写游戏内保存的设置 |
| `voiceVolume` | 同上 | 同上（语音主音量） |
| `seVolume` | 同上 | 同上（音效主音量） |
| `textSpeed` | int 0..100 | 按协议校验并记录，不应用 |
| `readTextSpeed` | int 0..100 | 同上 |
| `autoSpeed` | int 0..100 | 同上 |
| `stopVoiceOnAdvance` | boolean | 同上 |
| `screenEffects` | boolean | 同上 |
| `spriteAnimation` | boolean | 同上 |
| `quickBar` | boolean | 同上；当前无快捷栏实现 |

示例：

```json
{"gameLanguage":"zh-CN","bgmVolume":80,"quickBar":false}
```

规则：

- 整数字段越界时夹到 0..100；类型不对（包括小数、字符串形式的数字、非布尔值）或字符串取值不认识的字段忽略并记日志；未知字段忽略。缺失、空串、坏 JSON 按空对象处理。
- 只在游戏进程启动时应用。游戏还在后台时的处理见下一节。
- `bgmVolume` / `voiceVolume` / `seVolume` 只设置宿主音频主音量，不改变游戏内保存的设置；游戏脚本后续可按自身设置覆盖。
- `textSpeed` / `readTextSpeed` / `autoSpeed` / `stopVoiceOnAdvance` / `screenEffects` / `spriteAnimation` / `quickBar` 当前在 Majiro 宿主没有对应的宿主级引擎字段（由游戏内脚本与设置管理），解析校验后仅记录，不产生行为变化。
- 游戏内的修改不回传主 App；下次启动时，主 App 下发的有效字段会再次覆盖（仅宿主实际支持的字段）。

## 游戏还在后台时再次启动

宿主记下上次启动用的 `gameDir`、`profile`（旧键 `PROFILE` 若存在）、旧键 `LANGUAGE` 和 `SETTINGS_JSON` 原文，再次启动时比较：

| 情况 | 处理 |
| --- | --- |
| 游戏进程还在，上述内容相同 | 把原会话带回前台，停在离开时的画面；游戏内改过的设置保留 |
| 游戏进程还在，内容有变化 | 结束 `:game` 进程，退干净后按新参数启动，回到标题画面 |
| 游戏进程已被系统回收 | 清掉残留的任务记录，按本次参数启动（START） |

重启会丢掉没存档的剧情进度。进后台（宿主收到 `suspended`）时宿主落盘一次系统进度（`majiro_system.mss`）；存档与已读记录按既有节奏写盘。只改 `LOCALE` 不触发重启，提示弹窗到下次启动游戏进程时才换语言。

## 旧参数路径

全部是 String，前缀 `com.tyranor.next.majiro.extra.`：

| 名称 | 必填 | 含义 |
| --- | --- | --- |
| `GAME_DIR` | 是 | 游戏目录 |
| `LANGUAGE` | 否 | `auto`（默认）、`ja`、`zh-CN` |
| `PROFILE` | 否 | 缺省或 `auto`（不区分大小写）走自动推导；也可显式指定标识 `[a-z0-9][a-z0-9_-]{0,63}`，合法的显式值原样保留，不合规则拒绝启动 |
| `GAME_KEY` | 否 | 传了就必须和宿主推导结果一致（非字符串按空串处理，同样不匹配） |
| `TITLE` | 否 | 当前未使用 |

旧参数路径不读取标准前缀 extras：`SETTINGS_JSON` 按空对象处理，`LANGUAGE` 为游戏语言来源（缺省或无效按 `auto`）。

## 作品身份与存档

### 档案（`PROFILE`）解析

标准协议下作品身份始终由宿主自动推导；旧参数路径可显式指定合法的 `PROFILE`，原样保留。自动模式下：

1. 宿主生成 `profile = "mjo-" + 12 位小写 hex`。取游戏目录**顶层常规文件**中文件名忽略大小写以 `.arc` 结尾者，按小写文件名升序，拼接 UTF-8 指纹 `name_lower + "\0" + 十进制文件大小 + "\n"`；若顶层没有 `.arc` 但存在 `start.mjo`，使用 `start.mjo\0{size}\n`；两者都没有时报错（不是 Majiro 游戏目录）。
2. 取指纹 SHA-256 前 6 字节的小写 hex（12 字符）。指纹只随目录数据变化，与路径无关。
3. 原生引擎侧由 `profile` 与游戏数据判定实际引擎档案（`owarusekai` / `ruri` / `paradise` 三款已知档案），判定顺序：
   1. 显式档案名：`profile` 为 `owarusekai`（别名 `owaru`、`ostb`）、`ruri` 或 `paradise`（别名 `fd`）时直接采用；
   2. 已有存档魔数：`userdata/` 顶层 `majiro_*.sav` 的魔数按存档布局对应 `ruri` / `paradise`（FD）/ `owarusekai`（含 `MajiroSavV1.102` 旧布局）；
   3. `.env` 分辨率：读游戏目录 `.env`（松散 `.env` / `*.env`，或顶层 `.arc` 内 `*.env` 成员）的 `CLIENT_WIDTH` / `CLIENT_HEIGHT`：`1280x720` → `ruri`；`1024x576` 且存在优先级 ARC 卷（`update`、`fastdata`、`scenario`、`data`、`slowdata`、`stream`、`voice` 及其 1..12 编号卷）→ `paradise`；`1024x576` 且无优先级卷 → `owarusekai`；
   4. 无法判定时默认 `owarusekai` 并记录警告。旧参数 `PROFILE` 可显式指定上述档案名，绕过自动判定。

### GAME_KEY

```text
GAME_KEY = lowercase_hex(SHA-256(profile + NUL + canonicalPath)[0..12])
```

UTF-8 编码，NUL 是一个零字节，取摘要前 12 字节得到 24 个字符。`profile` 是最终解析后的标识（自动生成的 `mjo-…` 或显式 `PROFILE`），不能直接用 `auto`。游戏目录与路径不变时，重复启动得到相同 `GAME_KEY`；移动或重命名游戏目录会按公式得到新的 `GAME_KEY` 并切到新存档目录，宿主不做迁移，移回原路径可找回旧存档。指纹与路径无关，但 `GAME_KEY` 包含规范路径，两者不要混用。

### 目录与语言校验

- 用 `File.getCanonicalFile` 规范化 `GAME_DIR`，要求以 `/storage/` 开头；`/sdcard/` 会解析到真实共享路径。
- 拒绝 `Android/data/` 和 `Android/obb/` 内目录；要求目录存在且为 Majiro 游戏目录：顶层有可读的 `.arc` 文件（`MajiroArcV1` / `MajiroArcV2` / `MajiroArcV3`，含分卷）或可读的 `start.mjo`。
- 游戏目录严格只读。存档、系统进度、设置与补丁输出全部写 `filesDir/games/<GAME_KEY>/userdata/`。
- `gameLanguage` 选择数据来源：自动 `auto` 在存在可加载补丁目录（游戏目录一级子目录中按名称排序第一个含 `patch.toml` 的目录）时挂载，失败或无补丁回退原版并记日志；`ja` 忽略补丁使用原版数据；`zh-CN` 必须存在可加载补丁目录，否则启动报错并提示缺少可用的中文补丁目录（`patch.toml`）。
- 补丁能力沿用原 ReMajiro：IRv1 / IRv2 翻译、高分图（整数倍缩放）、字体补丁与 FONTCHANGER `hook.ini` 等。补丁以只读方式加载。

## TYN 扫描规则

扫描、识别与引擎入口模块在 TYN 主仓库侧，本仓库只读对照；**当前主仓库尚无 Majiro 识别器，主 App 接入待实施**。接入约定：

- 建议主 App 按数据结构识别，不看目录名和程序名：根目录存在 Majiro ARC（头部魔数 `MajiroArcV1.000` / `MajiroArcV2.000` / `MajiroArcV3.000`）或 `start.mjo` 的目录识别为 Majiro，同一目录不重复入表。
- 以 `ENGINE = "majiro"`、包名 `com.tyranor.next.majiro`、入口组件 `.MajiroLaunchActivity`、action `com.tyranor.next.majiro.action.RUN`、APK 资产名 `Tyranor-Next-Majiro.apk` 拉起本宿主；`GAME_NAME` 长度上限与其它标准字段语义和 Minori 宿主相同（超过 200 字符按空串处理）。
- 识别出来只表示交给宿主尝试，能否运行由宿主在启动时判断。漏扫、重复条目或误识别要记录主 App 版本、遍历层级与包头匹配结果，不能靠改宿主身份推导修复。

## 出错时

- 协议不符（`ENGINE`、版本、`GAME_DIR`）：弹窗说明原因并返回；`PROTOCOL_VERSION` 大于 `1` 提示更新宿主。
- 目录校验失败（不存在、不在 `/storage/`、位于 `Android/data` 或 `Android/obb`、缺少可读 `.arc` 与 `start.mjo`）：拒绝启动并提示。
- `zh-CN` 缺少可加载补丁目录：启动报错并提示缺少可用的中文补丁目录（`patch.toml`）。
- 旧参数 `PROFILE` 不合命名规则，或传入的 `GAME_KEY` 与推导结果不一致：拒绝启动并提示。
- `auto` 无补丁或补丁加载失败：回退原版并记日志。
- 引擎侧缺资源、未知指令或解码失败：默认记 `WARN` 后跳过或回退，继续运行；影片缺失同样按既有行为记录日志或跳过。

## 已知限制

- 无屏上快捷栏：`quickBar` 字段只校验并记录。
- Android 宿主不依赖 LibVLC，当前不提供影片解码后端；影片缺失时按引擎既有行为记录日志或跳过。
- 输入与对话框为最小实现：触摸映射为指针（鼠标）、返回键映射为鼠标右键、硬件键盘透传；无对话框输入增强。
- `SETTINGS_JSON` 仅 `gameLanguage` 与三项音量生效；其余字段只校验不应用。
- `arm64-v8a` 仅编译，未真机验证；Android 宿主尚未在真机或模拟器上逐作实测，三款已列作品在 Android 上的实测等级均为「未验证」。
- 原 ReMajiro 的验证记录仅限 Windows 原生桌面与 WASM 浏览器端；TYN 主 App 尚未接入 Majiro 识别，扫描与卡片拉起未验证。
- 尚未逐作验证导入 PC 原版存档。

## 手动调试启动

仅用于隔离请求问题，不计入 TYN 扫描拉起。以下用 Bash 和平台工具，先将 `SERIAL` 设为已核实的测试设备序列号；示例路径 `/storage/emulated/0/Games/sample` 为虚构示例，请替换为实际目录。

标准协议（显式指定中文补丁）：

```bash
adb -s "${SERIAL:?}" shell am start -W -n com.tyranor.next.majiro/.MajiroLaunchActivity \
  -a com.tyranor.next.majiro.action.RUN \
  --ei com.tyranor.next.extra.PROTOCOL_VERSION 1 \
  --es com.tyranor.next.extra.ENGINE majiro \
  --es com.tyranor.next.extra.GAME_DIR /storage/emulated/0/Games/sample \
  --es com.tyranor.next.extra.SETTINGS_JSON "'{\"gameLanguage\":\"zh-CN\",\"bgmVolume\":80}'"
```

旧参数路径（显式 `PROFILE`；不发送任何标准键）：

```bash
adb -s "${SERIAL:?}" shell am start -W -n com.tyranor.next.majiro/.MajiroLaunchActivity \
  -a com.tyranor.next.majiro.action.RUN \
  --es com.tyranor.next.majiro.extra.GAME_DIR /storage/emulated/0/Games/sample \
  --es com.tyranor.next.majiro.extra.LANGUAGE zh-CN \
  --es com.tyranor.next.majiro.extra.PROFILE ruri
```
