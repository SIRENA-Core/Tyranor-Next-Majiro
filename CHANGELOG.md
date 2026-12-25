# 变更记录

## 0.1.1（versionCode 4）

- **支持字符替换型汉化**：有些汉化把脚本里的中文换成别的汉字，再由 Windows DLL 在绘字时还原，此前正文、菜单、人名、历史和存档标题都是一串不相干的汉字。宿主现在从玩家自己的游戏目录静态读取 DLL 里的对照表（含异或加密的表），在绘字时还原成中文。按 DLL 的结构识别，不看游戏名或文件哈希；不运行、不加载 DLL。脚本、资源名和存档字节不变，存档仍与 PC 通用。识别不到或校验失败时按原来的方式显示。
- **低帧率下点击丢失**：帧间隔超过按键沿窗口（60 ms）时，左键、返回键等按下沿会在脚本第一次读取前过期，表现为按钮只高亮、点了没反应。现在有效期从脚本首次采样算起。
- **低帧率下首次点按被当成点空白**：触点换到新位置后的等待兜底改为同时满足时间与帧数，脚本完成热区轮询后才按下。
- **PC 存档标题乱码**：没有 UTF-8 侧车的 CP932 标题与历史若由连续汉字组成，不再误判为 GBK（此前标点会显示成 `丄`、`丅`）。
- **首次启动的存档代际**：没有存档时，先静态读取顶层 EXE 内的 `MajiroSavV1.10x` 标识来选择引擎档案，多个 EXE 结论冲突或没有标识时仍按 `.env` 与 ARC 版本判定。不运行 EXE。
- **作品记录**：新增《120日元之春》的 Android 实测记录。中文正文由上面的对照表还原。
- **TYN 启动实测**：在 MuMu（Android 15，`x86_64`）手机与平板布局下，用《120日元之春》从 Tyranor Next 1.87 扫描识别、启动、读取 PC 存档、写入新存档，结束宿主进程后再次从 TYN 启动读回。

## 0.1.0（versionCode 3）

首个发布版本：给 Tyranor Next 用的 Majiro 引擎外置宿主 APK。宿主没有桌面入口，只接受 TYN（或调试时 `adb`）按显式 Intent 拉起；游戏目录除 `savedata/` 存档目录外只读，存档统一写在游戏根目录 `savedata/`。引擎基于原 ReMajiro（luoyily/ReMajiro）分叉，由 SIRENA-Core 独立维护，保留 AGPL-3.0。

### 本版重点

- **统一存档至 `<游戏根目录>/savedata/`（与 PC 格式一致）**：编号档、快速档、`majiro_last.sav`、`majiro_external.sav`、`majiro_system.mss`、`majiro_readmark.mss` 与引擎配置统一写入游戏根目录 `savedata/`（大小写不敏感复用、规范路径越界校验、临时文件原子替换、不可写弹窗报错不回退），其余游戏文件保持只读；移动或改名游戏目录、卸载重装均不丢档。旧私有目录 `filesDir/games/<GAME_KEY>/userdata/` 自动一次性迁移缺失文件（不覆盖已有 PC 档、保留原件、部分失败弹窗阻断启动以便重试、成功后不重复导入）。写盘按简体中文来源与日文模式分别使用 GBK（缺失字符先语义等价替代如 `・`→`·`、`〜`→`～`，余用 `?`）与 CP932；本机另在宿主私有 `filesDir/save-text-sidecars/` 按存档内容 SHA-256 保留 UTF-8 无损还原侧车，无侧车时自动回退编码启发式，并在中文与 `ja` 模式下双向兼容读/重存。
- **文字缩放修复与内置 Noto Sans JP 按需懒加载**：将文字光栅缩放改为单次 4x 高分辨率精确二维面积平均重采样（保留亚像素偏移，`anti=false` 同步防断笔），修复字符断笔、冒号糊成一团与笔画粗细不均；`cell_metrics` 可用高度调整为 `cell_height` 改善纵横比且不改变换行、字格推进、注音与阴影偏移。Android 新增内置 `NotoSansJP-Regular.ttf`（静态 400 字重，SIL OFL 1.1），按每段文字来源（原文 CP932 优先 JP、译文 UTF-8 优先 SC）选主字体并互为缺字回退，启动仅立即解析当前主字体，另一内置字体与系统兜底字体按需懒加载且失败只试一次，覆盖升级自动补装。
- **Android 触屏首次单击脚本自轮询按钮修复**：通过 `pointer_poll_generation` 追踪脚本 `$mouse_x`/`$mouse_y` 与热区轮询，触点换到新坐标时先让脚本完成一次指针移动轮询（不轮询时由 35ms 上限兜底）再发左键按下，修复脚本自轮询底栏按钮首次单击只悬停不触发的问题，同时保持同坐标零延迟推进、快速轻点不丢不重与滑块拖动连续响应。
- **现成汉化兼容**：支持静态读取一种通过 Enigma Virtual Box 封装、由配套 MJO 和 TXT 提供翻译的现成汉化（原样放入目录即可，不运行 Windows 程序或加载 DLL；加密或加壳汉化不支持且不解密，按无汉化处理）。`auto`/`zh-CN` 优先可加载的 `patch.toml`，其次受支持的现成汉化，`ja` 忽略两类补丁；保留源指令偏移与存档兼容，支持译文重新分行、UTF-8 与 Shift-JIS 拼接防乱码、设备本地时区存档时间及 Android 确认框选择。
- **新应用图标**：新增自适应图标（foreground / background）与 mdpi～xxxhdpi 方形、圆形图标，只在 application 上设置 `icon` / `roundIcon`，不新增桌面入口。

### 新增 Tyranor Next Android 外置宿主

- 支持 TYN 标准启动协议 v1（`PROTOCOL_VERSION = 1`，`ENGINE = majiro`），解析标准前缀 `com.tyranor.next.extra.*` 下的 `GAME_DIR`、`SETTINGS_JSON`、`LOCALE` 等 extras；旧参数前缀 `com.tyranor.next.majiro.extra.*`（`GAME_DIR`、`LANGUAGE`、`PROFILE`、`GAME_KEY`）保留，便于手动 `adb` 调试。
- 游戏身份与存档沙盒：`GAME_KEY = lowercase_hex(SHA-256(profile + "\0" + canonicalPath)[0..12])`；自动 `profile` 为 `mjo-` + 12 位 hex，由游戏目录顶层 `.arc` 文件（无 `.arc` 时用 `start.mjo`）的文件名与大小指纹生成；旧参数可显式指定合法 `PROFILE`。存档、系统进度、已读标记与设置统一写入 `<游戏根目录>/savedata/`（见上文）。
- 目录与权限校验：宿主自行 canonical 化 `GAME_DIR`，要求 `/storage/` 前缀、不在 `Android/data` 与 `Android/obb` 内，且顶层有可读 `.arc` 或 `start.mjo`；游戏目录只读，宿主自行申请「所有文件访问」权限。
- `SETTINGS_JSON`：`gameLanguage` 决定是否挂载补丁目录（游戏目录一级子目录中按名称排序第一个含 `patch.toml` 的目录）；`bgmVolume` / `voiceVolume` / `seVolume` 映射为宿主音频主音量（0..100 对应引擎 0..1000），在引擎启动时应用；`textSpeed` / `readTextSpeed` / `autoSpeed` / `stopVoiceOnAdvance` / `screenEffects` / `spriteAnimation` / `quickBar` 按协议校验后仅记录不应用（当前无对应宿主级引擎字段），无快捷栏实现。
- 后台重启动：记录上次启动参数（目录、档案、旧键语言与设置原文）；游戏进程存活且参数相同则回到原会话，参数变化则结束 `:game` 进程后按新参数重启，进程已被回收则重新启动；进后台时落盘一次系统进度。
- 宿主提示弹窗按 `LOCALE` 显示中文、日文或英文。
- 音频与生命周期：Android 原生入口安装 `platform-desktop`（rodio/cpal AAudio）音频后端，支持 BGM、语音与音效输出以及 `bgmVolume` / `voiceVolume` / `seVolume` 主音量；切后台暂停音频并释放输出流，回前台重建输出流并恢复播放，退出时彻底释放。
- 通用 `.env` 分辨率与居中显示：档案判定解耦 `.env` 有效画布分辨率与行为代际，按优先卷顺序读取 `.env`（如 `update.arc` 优先于 `fastdata.arc`），支持 `800×600` 等非 16:9 作品在手机/平板 Surface 内按原比例居中显示（黑边填充）并同步映射触摸坐标；原有 `1280×720` / `1024×576` 判定与已有存档布局保持兼容。
- 触摸、返回键与报错弹窗：在 `winit` 键盘输入层映射 Android 返回键/菜单键为鼠标右键单次触发（保留 Java JNI 兜底与 150ms 去重）；触摸点击自动衔接热区悬停就绪后再发左键按下，修复按钮需点两次且保留快速轻点与滑块拖动；启动失败（如 `zh-CN` 缺少 `patch.toml`）弹出 Java 错误对话框后等待 `MainEvent::Destroy`，避免弹窗闪退。
- 文本与存档修复：修复 `transform_inline_bytes` 按原始字节替换 `0x7C` 导致 Shift-JIS 双字节尾字节（如 `0x81 0x7C` `－`）被破坏为缺字方块的问题；补充非 Windows/Web 平台存档时间戳默认 UTC `YY/MM/DD HH:MM:SS` 回退，修复 Android 读档界面误判存档槽为空的问题。
- 新增 Android 宿主工程（`android/`）与原生库（`crates/android/`，包 `majiro-android`，`libmajiro.so`，ABI `arm64-v8a` / `x86_64`）、双 ABI 构建脚本、内置 Noto Sans SC Regular 字体（SIL OFL 1.1）、JVM 契约测试（身份推导与启动请求解析）及 CI 构建与手动发布工作流。

### 引擎能力基线（源自原 ReMajiro）

- 格式：Majiro ARC V1 / V2 / V3（含分卷）、MJO 脚本、RCT / RC8 图像、原版 SAV / MSS / readmark 存档读写。
- 虚拟机：Majiro RPG 引擎脚本 VM（外层与内层指令、IR 加载、调度与存档状态）。
- 补丁：IRv1（在原始脚本上以注解叠加翻译，保持存档兼容）与 IRv2（结构化改写脚本并自动重定位地址，实验性）、高分图补丁（任意整数倍缩放）、字体补丁与 FONTCHANGER `hook.ini`。
- 行为档案：`owarusekai` / `ruri` / `paradise` 三款已知行为基线；Android 宿主对未知目录按已有存档魔数、`.env` 有效分辨率与 ARC 版本解耦判定，默认回退 `ruri`（ARC v3）或 `owarusekai` 并记录日志。
- 桌面（Windows 原生，winit + wgpu）与 WASM 浏览器端保留原 ReMajiro 能力与既有验证记录；原 ReMajiro 验证作品三款：《終わる世界とバースデイ》《ルリのかさね ～いもうと物語り～》《終わる世界と双子座のパラダイス》。

### 已知限制与未验证

- 当前设备实测覆盖 Android 15 `x86_64`（MuMu 模拟器，手机与平板布局）经手动 `adb` 拉起运行的《水仙十周年纪念版》五部 Steam 日文原版作品；`arm64-v8a` 仅编译未在真机实测，原 ReMajiro 三款旧作在 Android 宿主上尚未实测。
- 未接入影片解码后端（不依赖 LibVLC），影片缺失时按引擎既有行为记录日志或跳过。
- 输入为最小实现（触摸映射指针含单击热区衔接与拖动、返回键映射鼠标右键、硬件键盘透传），无屏上快捷栏与对话框输入增强。
- TYN 主 App 尚无 Majiro 扫描识别器（主 App 接入待实施）；TYN 扫描识别与卡片拉起尚未验证。
- `SETTINGS_JSON` 中仅 `gameLanguage` 与三项音量有实际效果；速度与开关字段只校验不应用；游戏内修改不回传 TYN。
- 中文补丁（`patch.toml`）挂载与导入 PC 原版存档尚未在设备上逐作实测。
