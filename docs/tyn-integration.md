# Tyranor Next 集成说明

Majiro 外置宿主与 TYN 之间只通过 Intent 和共享存储路径通信。接口约定遵循 TYN 的标准启动协议（`PROTOCOL_VERSION = 1`），本页说明宿主侧的实现。宿主已在 Android 15（`x86_64` MuMu 模拟器）经手动 `adb` 拉起实测《水仙十周年纪念版》五部 `800×600` 作品（日文原版与风铃汉化组 ver1.0 现成汉化）及《双子座のパラドクス》（日文原版，`1024×576`，开头剧情与系统界面），其余未测项见[已知限制](#已知限制)与 [`CHANGELOG.md`](../CHANGELOG.md)。

实现入口见 [Manifest](../android/app/src/main/AndroidManifest.xml)、[请求解析](../android/app/src/main/java/com/tyranor/next/majiro/MajiroLaunchRequest.java)、[目录和身份校验](../android/app/src/main/java/com/tyranor/next/majiro/MajiroLaunchActivity.java)、[身份推导](../android/app/src/main/java/com/tyranor/next/majiro/MajiroProfile.java)、[Android 原生库](../crates/android/)，行为档案定义见 [`crates/engine/src/profile.rs`](../crates/engine/src/profile.rs) 与 [`crates/engine/profiles/`](../crates/engine/profiles/)。

## 组件与版本

| 项目 | 值 |
| --- | --- |
| 包名 | `com.tyranor.next.majiro` |
| 唯一 exported 入口 | `com.tyranor.next.majiro.MajiroLaunchActivity`（无 `MAIN` / `LAUNCHER`，`excludeFromRecents`，`taskAffinity=""`） |
| 运行 Activity（`exported=false`） | `com.tyranor.next.majiro.MajiroActivity`（独立进程 `:game`，`sensorLandscape`，`launchMode=singleTask`，`meta-data` `android.app.lib_name=majiro`） |
| Action | `com.tyranor.next.majiro.action.RUN` |
| minSdk / ABI | 30 / `arm64-v8a`、`x86_64` |
| 当前版本（versionCode / versionName） | `4` / `0.1.1`（见 [`android/app/build.gradle.kts`](../android/app/build.gradle.kts) 与 [`CHANGELOG.md`](../CHANGELOG.md)） |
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
| `gameLanguage` | `auto` / `ja` / `zh-CN`，缺省为 `auto` | 选择原版、补丁目录或受支持的现成汉化；字符替换型汉化在各取值下都还原 |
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

重启会丢掉没存档的剧情进度。进后台（宿主收到 `suspended`）时宿主会落盘一次系统进度（`majiro_system.mss`），同时暂停音频并释放输出流；回到前台（`resume`）时重建输出流并恢复播放；进程关闭或退出时停止全部音频并释放输出流。存档与已读记录按既有节奏写盘。只改 `LOCALE` 不触发重启，提示弹窗到下次启动游戏进程时才换语言。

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
3. 原生引擎侧由 `profile` 与游戏数据判定实际引擎档案与逻辑画布尺寸（以 `owarusekai` / `ruri` / `paradise` 三款已知行为基线为基础，画布分辨率与行为代际解耦），判定顺序：
   1. 显式档案名：`profile` 为 `owarusekai`（别名 `owaru`、`ostb`）、`ruri` 或 `paradise`（别名 `fd`）时直接采用；
   2. 已有存档魔数：`<游戏根目录>/savedata/` 顶层 `majiro_*.sav` 的魔数决定行为代际与存档布局（对应 `ruri` / `paradise` / `owarusekai`，含 `MajiroSavV1.102` 旧布局）；若游戏目录 `.env` 存在有效分辨率（宽高均在 `64..=4096`），一并覆盖逻辑画布尺寸，并按目录中优先级卷情况设置 `arc_priority`；
   3. EXE 内的存档标识：没有可用存档时，静态扫描顶层 `.exe`（须有 `MZ` 头，单个最多读 4 MiB）中的明文 `MajiroSavV1.102`～`MajiroSavV1.105`，按标识选择与存档魔数相同的档案，画布与 `arc_priority` 的处理同上一条。多个 EXE 结论冲突或都没有标识时跳过本条。只读取字节，不运行程序；
   4. `.env` 分辨率与 ARC 版本：按优先级顺序读取游戏目录 `.env`（松散 `.env` / `*.env`，或按 `update` → `fastdata` → 其余 `.arc` 顺序扫描顶层 `.arc` 内的 `*.env`）的 `CLIENT_WIDTH` / `CLIENT_HEIGHT`：
      - `1280×720` → 沿用 `ruri`（1280×720，代际 105）；
      - `1024×576` 且存在优先级 ARC 卷（`update`、`fastdata`、`scenario`、`data`、`slowdata`、`stream`、`voice` 及其 1..12 编号卷）→ 沿用 `paradise`（1024×576，代际 105）；
      - `1024×576` 且无优先级卷 → 沿用 `owarusekai`（1024×576，代际 103）；
      - 其他有效分辨率（如 `800×600`）：使用 `.env` 分辨率作为逻辑画布尺寸，渲染按原比例在 Surface 内居中显示（黑边填充）并同步映射触摸坐标；行为代际沿用 `EngineControls::from_archive_version` 规则——顶层存在 `MajiroArcV3` 时选 `ruri` 基线（代际 105 / `MajiroSavV1.105`），否则选 `owarusekai` 基线（代际 103 / `MajiroSavV1.103`），清除作品专属玩法标记，并按是否存在优先级卷决定 `arc_priority`；
   5. 缺少或无法解析有效 `.env` 分辨率时，若目录存在 `MajiroArcV3` 则回退 `ruri` 基线，否则默认 `owarusekai` 并记录警告。旧参数 `PROFILE` 仍可显式指定上述档案名，绕过自动判定。

### GAME_KEY

```text
GAME_KEY = lowercase_hex(SHA-256(profile + NUL + canonicalPath)[0..12])
```

UTF-8 编码，NUL 是一个零字节，取摘要前 12 字节得到 24 个字符。`profile` 是最终解析后的标识（自动生成的 `mjo-…` 或显式 `PROFILE`），不能直接用 `auto`。当前游戏存档统一存放在 `<游戏根目录>/savedata/`，移动或重命名游戏目录后存档随之保留；`GAME_KEY` 用于定位历史旧私有目录 `filesDir/games/<GAME_KEY>/userdata/` 的一次性迁移来源以及宿主私有迁移标记。指纹与路径无关，但 `GAME_KEY` 包含规范路径，两者不要混用。

### 目录与语言校验

- 用 `File.getCanonicalFile` 规范化 `GAME_DIR`，要求以 `/storage/` 开头；`/sdcard/` 会解析到真实共享路径。
- 拒绝 `Android/data/` 和 `Android/obb/` 内目录；要求目录存在且为 Majiro 游戏目录：顶层有可读的 `.arc` 文件（`MajiroArcV1` / `MajiroArcV2` / `MajiroArcV3`，含分卷）或可读的 `start.mjo`。
- 游戏目录除 `<游戏根目录>/savedata/` 外严格只读。编号档、快速档、`majiro_last.sav`、`majiro_external.sav`、`majiro_system.mss`、`majiro_readmark.mss` 与引擎配置全部写入 `<游戏根目录>/savedata/`（大小写不敏感复用已有目录、校验规范路径位于游戏目录内、临时文件原子替换、目录不可写时明确弹窗报错不回退私有目录）。宿主私有 `filesDir/games/<GAME_KEY>/` 仅保留旧版 `userdata/` 原件与一次性迁移标记 `migrated-to-game-dir`（迁移只复制缺失文件、不覆盖已有 PC 档、部分失败时弹窗阻断启动以便重试、成功后不重复导入）；`filesDir/save-text-sidecars/` 按存档内容 SHA-256 存放 UTF-8 无损还原侧车（不进入 `savedata/`、与路径和 `GAME_KEY` 无关、上限 256 条按时间清理，卸载或清除宿主数据后自动回退编码启发式）。
- 存档二进制格式与 PC 对齐：时间使用文件修改时间与设备本地时区；写盘时仅对已确认的简体中文来源（现成汉化或 `patch.toml` `locale` 为 `zh`/`zh-CN`/`zh-Hans`）将 UTF-8 说明、40,000 字节定长 `history_buf` 与字符串变量转为 GBK（GBK 缺失字符先用语义等价符号替代如 `・`→`·`、`〜`→`～`，无等价符号则写为 `?`，不改变结构长度），字符替换型汉化读写都固定为 CP932、不做编码猜测，非中文补丁与日文模式保持 CP932（`ja` 模式重存中文档时保持整档 GBK 一致，不写坏为 `???`）；读盘在任意语言模式下均优先按内容哈希侧车逐字节无损还原，无侧车时按改进启发式（先严格 GBK/CP932 区分，再综合半角片假名/假名/GB2312 特征与同存档上下文倾向）兼容 GBK、CP932 与此前写出的 UTF-8 旧档。
- `ja` 忽略两类补丁。例外是[字符替换型汉化](installed-localization.md#字符替换型汉化)：脚本里没有日文原文，`ja` 也会用对照表还原显示。若原始归档本身已被玩家替换，宿主无法恢复缺失的原版数据。
- `auto` 和 `zh-CN` 先加载按名称排序的第一个含 `patch.toml` 的一级子目录，缺失或加载失败时再按文件名顺序检查顶层常规 EXE，选择首个通过容器、机制、脚本与归档验证的候选。两者都不可用时，再查找顶层 EXE 所导入 DLL 里的字符对照表，只在绘字时还原。各来源不叠加。加壳的汉化程序，以及其他方式加密的汉化不支持，按没有可用汉化处理：`auto` 记录原因并回退原版，`zh-CN` 报错。
- 现成汉化的内嵌卷参与画布判定和资源查找，配套脚本沿用源指令地址。仅增加 EXE 不影响 GAME_KEY。详见[兼容范围与存档](installed-localization.md)。
- 补丁能力沿用原 ReMajiro：IRv1 / IRv2 翻译、高分图（整数倍缩放）、字体补丁与 FONTCHANGER `hook.ini` 等。补丁以只读方式加载。

## TYN 扫描规则

扫描、识别与引擎入口模块在 TYN 主仓库侧，本仓库只读对照；主 App 已接入 Majiro 识别与启动（主仓库文档《Majiro 宿主启动协议》）。已用 Tyranor Next 1.87 在 MuMu（Android 15，`x86_64`，手机与平板布局）以《120日元之春》实测扫描、启动与存读档；其他作品未经 TYN 实测。接入约定：

- 建议主 App 按数据结构识别，不看目录名和程序名：根目录存在 Majiro ARC（头部魔数 `MajiroArcV1.000` / `MajiroArcV2.000` / `MajiroArcV3.000`）或 `start.mjo` 的目录识别为 Majiro，同一目录不重复入表。
- 以 `ENGINE = "majiro"`、包名 `com.tyranor.next.majiro`、入口组件 `.MajiroLaunchActivity`、action `com.tyranor.next.majiro.action.RUN`、APK 资产名 `Tyranor-Next-Majiro.apk` 拉起本宿主；`GAME_NAME` 长度上限与其它标准字段语义和 Minori 宿主相同（超过 200 字符按空串处理）。
- 识别出来只表示交给宿主尝试，能否运行由宿主在启动时判断。漏扫、重复条目或误识别要记录主 App 版本、遍历层级与包头匹配结果，不能靠改宿主身份推导修复。

## 出错时

- 协议不符（`ENGINE`、版本、`GAME_DIR`）：弹窗说明原因并返回；`PROTOCOL_VERSION` 大于 `1` 提示更新宿主。
- 目录校验失败（不存在、不在 `/storage/`、位于 `Android/data` 或 `Android/obb`、缺少可读 `.arc` 与 `start.mjo`）或 `savedata/` 不可写 / 符号链接跳出游戏目录：拒绝启动并弹窗提示，不回退到私有目录。
- 旧私有存档一次性迁移出现部分文件复制失败时，弹窗报错并阻断启动（保留旧原件待重试），避免游戏新建同名系统档导致旧进度静默丢失。
- `zh-CN` 找不到可加载的现成汉化或 `patch.toml` 时，弹窗说明两类来源并拒绝启动。
- 旧参数 `PROFILE` 不合命名规则，或传入的 `GAME_KEY` 与推导结果不一致：拒绝启动并提示。
- `auto` 在两种中文来源均不可用时回退原版并记日志。
- 引擎侧缺资源、未知指令或解码失败：默认记 `WARN` 后跳过或回退，继续运行；影片缺失同样按既有行为记录日志或跳过。

## 已知限制

- 无屏上快捷栏：`quickBar` 字段只校验并记录。
- Android 宿主不依赖 LibVLC，当前不提供影片解码后端；影片缺失时按引擎既有行为记录日志或跳过。
- 输入与对话框为最小实现：触摸按等比居中视口映射为指针（触点换到新位置时先等待脚本热区或指针轮询就绪后再发左键按下，保留快速轻点与滑块拖动；等待兜底同时要求时间与帧数，按下沿的 60 ms 有效期从脚本首次采样算起，低帧率下不丢点击）、返回键/菜单键映射为鼠标右键、硬件键盘透传。游戏确认框使用 Android 对话框，尚不支持文字输入。
- `SETTINGS_JSON` 仅 `gameLanguage` 与三项音量生效；其余字段只校验不应用。
- `arm64-v8a` 仅编译，未在真机实测；当前设备实测仅覆盖 Android 15 `x86_64`（MuMu 模拟器）上的《水仙十周年纪念版》五部作品（日文原版与风铃汉化组 ver1.0 现成汉化）、《双子座のパラドクス》（日文原版开头）与《120日元之春》（中文版，字符替换型汉化），原 ReMajiro 列出的三款旧作在 Android 宿主上仍为「未验证」。
- 以下项尚未验证：PC 原版程序读取手机写出的存档、人工试听音频效果、`arm64-v8a` 真机运行、《120日元之春》以外作品的 TYN 扫描与卡片拉起、`patch.toml` 补丁目录挂载、影片播放与完整通关。
- 原 ReMajiro 的验证记录仅限 Windows 原生桌面与 WASM 浏览器端。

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
