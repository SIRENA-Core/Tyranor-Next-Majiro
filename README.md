# Tyranor Next · Majiro

[Tyranor Next](https://github.com/SIRENA-Core/Tyranor-Next)（TYN）的 **Majiro 引擎外置宿主**：独立的 Android APK，由 TYN 通过 Intent 显式启动，直接读取自备的 Majiro 游戏目录并运行。宿主不含游戏本体、汉化补丁或存档。

| 项 | 说明 |
| --- | --- |
| 下载 | [`Tyranor-Next-Majiro.apk`](https://github.com/SIRENA-Core/Tyranor-Next-Majiro/releases/latest/download/Tyranor-Next-Majiro.apk)（固定地址，TYN 直接使用）；历史版本与校验文件见 [Releases](https://github.com/SIRENA-Core/Tyranor-Next-Majiro/releases)（标签 `v<版本>`） |
| 系统要求 | Android 11（API 30）及以上，`arm64-v8a` 或 `x86_64` |
| 引擎来源 | 基于 [luoyily/ReMajiro](https://github.com/luoyily/ReMajiro) 的独立维护 Rust 源码分叉（不再同步上游） |
| 变更记录 | [`CHANGELOG.md`](CHANGELOG.md) |

玩家可只看[安装与启动](#安装与启动)到[常见问题](#常见问题)。协作者与开发者请先读[仓库规范](AGENTS.md)、[TYN 集成说明](docs/tyn-integration.md)和[本地构建与检查](docs/build.md)。

> **验证状态**：Android 宿主已在 Android 15（`x86_64` MuMu 模拟器，手机与平板双布局）经手动 `adb` 拉起实测《水仙十周年纪念版》（Steam 版，日文原版及风铃汉化组 ver1.0 现成汉化，共五作）、《双子座のパラドクス》（日文原版，实测开头剧情与系统界面）与《120日元之春》（中文版，字符替换型汉化）。另用《120日元之春》经 Tyranor Next 1.87 扫描识别并启动实测。`arm64-v8a` 真机、PC 原版程序读取手机存档、人工试听、其余作品的 TYN 扫描拉起、`patch.toml` 补丁目录、影片播放、原 ReMajiro 列出的三款桌面旧作与完整通关均未在 Android 宿主上实测。原 ReMajiro 的验证记录仅属桌面（Windows 原生）与 WASM 浏览器端，不计入 Android 宿主实测。详见[已验证与未验证作品](#已验证与未验证作品)。

## 安装与启动

1. 安装支持 Majiro 的 Tyranor Next（已用 1.87 实测，约定见 [`docs/tyn-integration.md`](docs/tyn-integration.md#tyn-扫描规则)）与 `Tyranor-Next-Majiro.apk`（TYN 引擎页或上方链接）。宿主**没有桌面图标**，必须由 TYN 以显式 Intent 启动；调试时也可用 `adb am start` 手动调试（示例见[集成说明](docs/tyn-integration.md#手动调试启动)）。
2. 将合法取得的完整游戏目录放入手机共享存储，避开 `Android/data` 和 `Android/obb`。保留游戏原有目录结构，不必解包 `.arc`；不同发行版分目录放置。
3. 在 TYN 中添加游戏目录并扫描，确认识别为 Majiro 后点击游戏卡片启动。
4. 首次启动按提示授予宿主「所有文件访问」权限，返回后继续启动。

### 游戏目录要求

宿主按数据结构校验 Majiro 目录，不依赖目录名或程序名：游戏根目录顶层必须有可读的 Majiro ARC 归档（`MajiroArcV1` / `MajiroArcV2` / `MajiroArcV3`，含分卷）或可读的 `start.mjo`。

- 入口脚本为 `start.mjo`（散文件或归档内）的 `$init@GLOBAL`，随后进入 `$main@GLOBAL`；启动时预加载 `pic` 与 `yazlib`。
- 保留游戏原有目录结构与归档分卷，不必解包 `.arc`。
- 已经装好汉化的游戏请保留原目录结构，包括汉化程序和原有归档。支持范围见[中文支持与补丁](#中文支持与补丁)。
- 游戏可自带字体；未自带时宿主按文本来源自动选用内置的 Noto Sans SC Regular（译文）与 Noto Sans JP Regular（原文，均为 SIL OFL 1.1），缺字互为回退且按需懒加载。
- 宿主仅静态读取归档与补丁数据，不会执行 Windows 可执行程序或加载 DLL。

### 触控与外接键盘

- **触摸**：作为指针（鼠标）输入，等比居中视口内自动映射逻辑坐标；点击新位置时先发送移动并等待脚本热区或坐标轮询就绪后再触发左键按下，实现底栏与菜单按钮单击生效，同时保留同位置零延迟推进、快速轻点与设置页滑块拖动。
- **返回键**：Android 返回键 / 菜单键映射为鼠标右键（在剧情中按游戏脚本约定隐藏文字或呼出右键菜单）。
- **外接键盘**：硬件键盘按键透传给引擎。

当前没有屏上快捷栏（`quickBar` 无对应实现），输入与对话框为最小实现，见[已知限制](docs/tyn-integration.md#已知限制)。

## 中文支持与补丁

将已经装好汉化的 Majiro 游戏文件夹原样复制到手机。保留同目录的原版和汉化 EXE，不需要自行解包、转换或创建 `patch.toml`。宿主只读其中的数据，不会执行 Windows 程序或加载 DLL。

目前支持两种现成汉化。

第一种由 Enigma Virtual Box 封装。宿主验证虚拟目录、脚本钩子特征和配套的 MJO 与 TXT，按需读取内嵌更新卷。单独出现 EXE 或中文文件名不足以识别。

第二种是字符替换型：脚本里的中文被换成别的汉字，由游戏 EXE 导入的 DLL 在绘字时还原。请保留 EXE 和 DLL，宿主会静态读取 DLL 里的对照表（包括异或加密的表）并还原显示，不改动脚本和存档。只识别已验证的表结构，见[兼容说明](docs/installed-localization.md#字符替换型汉化)。

加壳的汉化程序，以及用其他方式加密的汉化不支持，宿主也不会解密或脱壳，按没有可用汉化处理：`auto` 回退原版，`zh-CN` 提示没有可用中文。详见[现成汉化兼容说明](docs/installed-localization.md)。

游戏语言默认自动选择。TYN 的提示语言 `LOCALE` 与游戏语言独立。

| 取值 | 行为 |
| --- | --- |
| `auto`（缺省或无效） | 先尝试一级子目录中按名称排序的第一个 `patch.toml` 补丁，再按文件名顺序尝试可识别的现成汉化，都不可用则记录原因并回退原版 |
| `ja` | 忽略补丁，使用原版数据。字符替换型汉化没有日文脚本可用，仍会还原成中文 |
| `zh-CN` | 同样优先使用可加载的 `patch.toml`，两类中文来源都不可用时弹窗提示并停止启动 |

- **补丁能力**：沿用原 ReMajiro 的补丁格式——IRv1（在原始脚本上以注解叠加翻译，保持存档兼容）、IRv2（结构化改写脚本并自动重定位地址，实验性）、高分图（任意整数倍 2x、3x…）、字体补丁与 FONTCHANGER `hook.ini`。补丁只读加载，不改写游戏目录。
- **字体**：游戏与补丁自带字体优先；其余情况按每段文字来源自动选用内置 Noto Sans SC Regular（译文）与 Noto Sans JP Regular（原文，均为 SIL OFL 1.1，见 [`docs/third-party.md`](docs/third-party.md#内置字体)），启动时只加载当前语言主字体，另一套按需加载并互为缺字回退。

### 存档与数据位置

**换游戏、改设置或移动目录前请先存档。** TYN 在启动时下发设置；游戏进程还在后台而参数或目录变化时，宿主会结束 `:game` 进程并按新参数重启，未保存的剧情进度会丢失。

- 宿主仅写入游戏根目录下的 `savedata/`（存在大小写不同名的已有目录时直接沿用），其余游戏文件与补丁目录保持只读；编号存档（`majiro_*.sav`）、快速档、`majiro_last.sav`、`majiro_external.sav`、系统进度（`majiro_system.mss`）、已读标记（`majiro_readmark.mss`）及引擎配置均保存在 `<游戏根目录>/savedata/` 下，文件名与二进制格式与 PC 原版一致。
- **备份、移动与迁到 PC**：直接复制整个游戏目录或其中的 `savedata/` 即可带走存档；移动或重命名游戏目录、清除宿主数据或卸载宿主均不会丢失 `savedata/` 内的存档（仍建议覆盖升级）。将 PC 存档放入 `<游戏根目录>/savedata/` 可直接读取，把手机上的 `savedata/` 拷回 PC 游戏根目录即可迁移（写盘时中文汉化模式转为 GBK、日文模式保留 CP932；PC 档中 GBK 缺失的字符先用语义等价符号替代如 `・`→`·`、`〜`→`～`，无等价符号则写为 `?`；本机另在宿主私有 `filesDir/save-text-sidecars/` 按存档内容 SHA-256 保留无损 UTF-8 还原信息，目录改名仍可匹配，清除宿主数据或卸载后仅丢失该还原侧车并自动回退编码启发式识别，不影响 `savedata/` 本体。注意：**尚未在 Windows PC 原版程序上实机验证**，仅完成了二进制格式分析、合成测试与样本对照）。
- **旧版私有存档自动迁移**：早期版本存于宿主私有目录 `filesDir/games/<GAME_KEY>/userdata/` 的旧档会在启动时自动执行一次迁移——仅复制 `savedata/` 中缺失的文件，不覆盖已有 PC 档，保留旧目录原件，并在宿主私有目录写入一次性完成标记（用户后续删除的存档不会复活）；若迁移出现部分失败会弹窗报错并停止启动，保留原件以便清理空间或修复权限后重试。`savedata/` 不可写或符号链接跳出游戏目录时会弹窗报错，不会悄悄退回私有目录。
- 仅增减汉化 EXE 不改变存档目录。切换语言后，存档标题和已保存的历史可能保留原语言。不同版本的脚本若有改动，请保留原档，不保证跨版本兼容。
- 进后台时宿主会落盘一次系统进度；存档写入采用临时文件原子替换，避免强退或空间不足损坏旧档。

## 已验证与未验证作品

可识别、可启动与已适配是不同结论。下表前三款作品在原 ReMajiro 中列为 Tested Games，其记录来自 **Windows 原生桌面与 WASM 浏览器端**，不计入 Android 宿主实测；其余为在 Android 15（`x86_64` MuMu 模拟器）上经手动 `adb` 拉起实测的记录。

支持等级（严格区分**宿主实测**与原项目记录）：

- **未验证**：缺少该版本在 Android 宿主上的运行与实测记录（仅有原项目桌面 / 浏览器记录即属此类）。
- **实验**：仅在 Android 宿主上验证了识别、资源加载、启动或进入标题画面。
- **部分**：已在 Android 宿主上验证游戏内实际游玩流程，但仍有适用组件、路线、语言形态、机型或存读档未覆盖，或存在已知缺陷。
- **完整**：在声明的发行版、语言与设备范围内，原版全部适用组件（UI、文字与输入、音频、存读档及冷重启恢复）均已逐项对照原版验证通过。

| 作品 | 引擎档案 | 原 ReMajiro 记录（桌面 / WASM） | Android 宿主实测等级 | 已知限制 / 未测项 |
| :--- | :---: | :--- | :---: | :--- |
| 『終わる世界とバースデイ』 / Owaru Sekai to Birthday | `owarusekai` | 列为 Tested Games；Windows 原生与 WASM 浏览器端有运行记录（原项目口径） | **未验证（待实测）** | Android 未上机；无逐作验收记录、未通关 |
| 『ルリのかさね ～いもうと物語り～』 / Ruri no Kasane: Imouto Monogatari | `ruri` | 同上 | **未验证（待实测）** | 同上 |
| 『終わる世界と双子座のパラダイス』 / Owaru Sekai to Futagoza no Paradise | `paradise`（FD） | 同上 | **未验证（待实测）** | 同上 |
| 水仙：姬子的终章 / Narcissu: Himeko's Epilogue / ナルキッソス ヒメコのエピローグ（Steam 版，日文原版数据 / 风铃汉化组 ver1.0） | 自动（`ruri` 基线，`800×600`） | 无 | **部分** | MuMu `x86_64`（Android 15）手动 `adb` 拉起，实测原版与现成汉化（`auto`/`ja`/`zh-CN`）：手机与平板中文居中显示、正文/历史/菜单/设定汉化图/存档提示与确认框中文、音频活动音轨与前后台暂停恢复、日→中与中→日双向存档互通与本地时区时间、设置滑块拖动；存读档背景图（顶部说明、返回按钮等）原汉化未提供替换图；未测 `arm64-v8a` 真机、TYN 扫描、`patch.toml` 补丁、导入 PC 存档与通关 |
| 水仙：小小鸢尾花 / Narcissu: A Little Iris / ナルキッソス 小さなイリス（Steam 版，日文原版数据 / 风铃汉化组 ver1.0） | 自动（`ruri` 基线，`800×600`） | 无 | **部分** | MuMu `x86_64`（Android 15）手动 `adb` 拉起，实测原版与现成汉化：标题居中、音频活动音轨、单击经章节菜单进中文正文、右键菜单、历史记录、设定汉化图与存档界面；未测实际写读档、`arm64-v8a` 真机、TYN 扫描、`patch.toml` 补丁与通关 |
| 水仙 1st & 2nd / Narcissu 1st & 2nd / ナルキッソス 1st & 2nd（Steam 版，日文原版数据 / 风铃汉化组 ver1.0） | 自动（`ruri` 基线，`800×600`） | 无 | **部分** | MuMu `x86_64`（Android 15）手动 `adb` 拉起，实测原版与现成汉化：标题居中、音频活动音轨、单击进 `Narcissu 1st` 中文正文、右键菜单汉化图与设置子菜单；开头未触发 `movie.arc` 影片（宿主无影片解码）；未测存读档、`arm64-v8a` 真机、TYN 扫描、`patch.toml` 补丁与通关 |
| 水仙：堇 / Narcissu: Sumire / ナルキッソス -スミレ-（Steam 版，日文原版数据 / 风铃汉化组 ver1.0） | 自动（`ruri` 基线，`800×600`） | 无 | **部分** | MuMu `x86_64`（Android 15）手动 `adb` 拉起，实测原版与现成汉化：`update.arc` 优先读 `.env`、标题居中、音频活动音轨、中文正文/历史/菜单/设定汉化图与存档界面；未测实际写读档、`arm64-v8a` 真机、TYN 扫描、`patch.toml` 补丁与通关 |
| 水仙 Zero / Narcissu: Zero / ナルキッソス 0 -ZERO-（Steam 版，日文原版数据 / 风铃汉化组 ver1.0） | 自动（`ruri` 基线，`800×600`） | 无 | **部分** | MuMu `x86_64`（Android 15）手动 `adb` 拉起，实测原版与现成汉化：标题居中、音频活动音轨、中文正文/历史/菜单/设定汉化图与存档界面；内嵌卷中 5 个无译文脚本已查明为无引用的他作残留脚本（回退原版）；未测实际写读档、`arm64-v8a` 真机、TYN 扫描、`patch.toml` 补丁与通关 |
| 双子座的悖论 / — / 双子座のパラドクス（2013 日文原版） | 自动（`paradise` 基线，`1024×576`） | 无 | **部分** | MuMu `x86_64`（Android 15，手机与平板双布局）手动 `adb` 拉起，实测日文原版开头：标题与等比居中、开头约 15 句正文推进、注音、历史、存档与冷重启读档、导入 PC 全 CG 存档解锁鉴赏、设定页滑块、确认框、底栏各按钮首次单击、音频活动音轨与前后台恢复；开场影片因无解码后端跳过；未测 `arm64-v8a` 真机、PC 原版程序读取手机存档、人工试听、TYN 扫描、影片播放与完整通关 |
| 120日元之春 / ¥120 Spring / 120円の春（NEKONEKO SOFT / IMOE GAMES 中文版，2004-2014） | 自动（`paradise` 基线，`800×600`） | 无 | **部分** | MuMu `x86_64`（Android 15，手机与平板双布局）手动 `adb` 拉起；另经 Tyranor Next 1.87 扫描识别并启动，实测读取 PC 存档、写新存档和结束进程后再次启动读档。脚本里的中文被替换成别的汉字，启动时从游戏目录的 DLL 读取对照表还原显示；`gameLanguage` 为 `ja` 时同样显示中文（脚本中没有日文原文）。实测正文、文字菜单、姓名框、历史、章节与剧情选项、确认框、新存档标题、冷重启读档和读取 PC 存档，文字均可读；另测设置、立绘与 CG、鉴赏与回想、`Ctrl` 快进、返回键和音频活动音轨。未汉化的日文脚本 `kosihata.mjo` 未见其他脚本引用，不还原；未找到自动模式入口；未测 `arm64-v8a` 真机、PC 原版程序读取手机存档、人工试听、影片与通关 |

引擎档案判定与通用 `.env` 分辨率规则见 [`docs/tyn-integration.md`](docs/tyn-integration.md#作品身份与存档)。未知作品优先将 `.env` 中的有效分辨率作为逻辑画布尺寸并按原比例居中显示，行为代际与分辨率解耦（`1280×720` / `1024×576` 沿用既有规则，其余有效分辨率按 ARC 版本选择代际）；能否运行以实际启动结果为准。其余未列出的 Majiro 作品一律为 **未验证**。

## 常见问题

| 现象 | 处理方法 |
| --- | --- |
| 安装后桌面找不到图标 | 预期行为。宿主没有桌面启动入口（无 `MAIN` / `LAUNCHER`），须由 Tyranor Next（或调试时 `adb` 显式 Intent）启动。 |
| 在 TYN 里扫不到游戏或无法拉起 | 请更新 Tyranor Next 到支持 Majiro 的版本（已用 1.87 实测，扫描约定见 [`docs/tyn-integration.md`](docs/tyn-integration.md#tyn-扫描规则)）；确认目录在共享存储（非 `Android/data` / `Android/obb`）、已授予宿主「所有文件访问」权限、顶层有可读 `.arc` 或 `start.mjo`。 |
| 切中文没生效，或强制中文报错 | 请保留汉化 EXE 和原有归档。自动模式优先使用可加载的 `patch.toml`，其次使用受支持的现成汉化；加壳的汉化不支持，按无汉化处理（`auto` 回退原版，`zh-CN` 提示没有可用中文）。 |
| 图片是中文，正文却是一串不相干的汉字 | 这是字符替换型汉化，需要游戏 EXE 导入的 DLL 里的对照表才能还原。请确认 EXE 和 DLL 都在游戏根目录；仍然不行说明这个 DLL 的结构不在支持范围内。 |
| 文字速度、快捷栏等设置不生效 | Majiro 宿主当前只让 `gameLanguage` 与 `bgmVolume` / `voiceVolume` / `seVolume` 生效（音量为宿主音频主音量）；其余字段按协议校验后只记录不应用，且没有屏上快捷栏。 |
| 影片没有画面或被跳过 | Android 宿主不依赖 LibVLC，当前没有影片解码后端；影片按引擎既有行为记录日志后跳过。 |
| 首次启动要求授予文件访问权限 | 宿主需要「所有文件访问」权限才能读取共享存储中的游戏目录并在 `<游戏根目录>/savedata/` 中写入存档，按提示授权后返回即可。 |
| 移动目录、改设置或迁到 PC | 存档统一在 `<游戏根目录>/savedata/`，移动或重命名游戏目录、卸载重装均不丢档；直接拷贝游戏目录或 `savedata/` 即可备份或迁到 PC（旧私有目录档案会在同路径启动时自动一次性迁入）。改设置或换游戏前请先存档，后台改参会重启 `:game` 进程。 |

反馈问题时，请提供游戏发行版、补丁与语言、TYN 与宿主版本、设备型号与 Android 版本、出错前最后一步及提示信息。请勿上传游戏文件、截图、存档或含个人路径的日志。

## 与 Tyranor Next 的约定

宿主与 TYN 之间只通过显式 Intent 和共享存储路径通信，所有外部参数均按不可信输入校验；完整字段校验、`GAME_KEY` 计算、旧键兼容与扫描约定见 [`docs/tyn-integration.md`](docs/tyn-integration.md)。

| 项 | 约定值 / 摘要 |
| --- | --- |
| 包名 / `applicationId` | `com.tyranor.next.majiro` |
| 唯一导出入口（`exported=true`） | `com.tyranor.next.majiro.MajiroLaunchActivity`（无 `MAIN` / `LAUNCHER`，`excludeFromRecents`，`taskAffinity=""`） |
| 运行 Activity（`exported=false`） | `com.tyranor.next.majiro.MajiroActivity`（独立进程 `:game`，`sensorLandscape`，`launchMode=singleTask`，`meta-data` `lib_name=majiro`） |
| Intent Action | `com.tyranor.next.majiro.action.RUN` |
| 标准协议版本 | `PROTOCOL_VERSION = 1`，`ENGINE = majiro`（标准前缀 `com.tyranor.next.extra.*`；旧前缀 `com.tyranor.next.majiro.extra.*` 仅用于手动调试） |
| 游戏身份 | 自动 `mjo-<12 位 hex>` 或旧参数显式 `PROFILE`；`GAME_KEY = lowercase_hex(SHA-256(profile + "\0" + canonicalPath)[0..12])` |
| `SETTINGS_JSON` 概览 | JSON 对象：`gameLanguage`（`auto` / `ja` / `zh-CN`）选择游戏数据来源；`bgmVolume` / `voiceVolume` / `seVolume`（`0..100`）映射宿主音频主音量；其余协议字段校验后忽略，无快捷栏；除 `gameLanguage` 外缺省保留游戏内现值 |
| 存档位置 | `<游戏根目录>/savedata/`（与 PC 格式一致，仅写该目录，其余游戏文件只读；宿主私有目录仅存运行状态、一次性旧档迁移标记与按内容 SHA-256 绑定的 UTF-8 还原侧车 `filesDir/save-text-sidecars/`） |

## 仓库边界与开发入口

本仓库源自 [luoyily/ReMajiro](https://github.com/luoyily/ReMajiro)，由 SIRENA-Core 独立维护 Rust 引擎源码与 Android 宿主，保留上游署名与版权声明（见 [`NOTICE`](NOTICE)），不再同步上游或向上游推送。

引擎沿用原 ReMajiro 的产物特征：

- 直接运行原版 Majiro 归档：Majiro ARC V1 / V2 / V3（含分卷）、MJO 脚本、RCT / RC8 图像。
- 一个代码库、双后端：桌面原生（winit + wgpu，Windows 验证）与 WASM 浏览器端（wasm32）；Android 宿主复用同一 Rust 引擎。
- 高分资源补丁：任意整数倍（2x、3x…）放大素材，叠加在原版数据之上。
- 脚本 IR 补丁：IRv1（在原始脚本上以注解叠加翻译，保持存档兼容）与 IRv2（结构化改写脚本并自动重定位地址，实验性）；另有字体补丁与 FONTCHANGER `hook.ini`。
- 与原版引擎的存档互通（双向，原 ReMajiro 能力）与按作品的行为档案（`owarusekai` / `ruri` / `paradise`）。

目录导航：

- **核心规范与流程**：[仓库规范（`AGENTS.md`）](AGENTS.md) · [本地构建与检查（`docs/build.md`）](docs/build.md) · [TYN 集成说明（`docs/tyn-integration.md`）](docs/tyn-integration.md) · [第三方组件（`docs/third-party.md`）](docs/third-party.md) · [Majiro Emulator 对齐方案（`docs/majiro-emulator-alignment-plan.md`）](docs/majiro-emulator-alignment-plan.md)
- `crates/formats/`：Majiro ARC / MJO / RCT / RC8 / SAV / MSS 解析
- `crates/vm/`：脚本虚拟机与执行器
- `crates/engine/`：VFS 与补丁挂载、行为档案、渲染、音频、文本与存储
- `crates/shell/`：游戏档案探测、无窗口 `CoreSession` 与保留原平台接口的 `GameSession`，详见[嵌入式使用](docs/core-session.md)
- `crates/owarusekai/`、`crates/ruri/`、`crates/paradise/`：桌面程序入口（二进制 `owarusekai`、`ruri`、`paradise`）
- `crates/platform-desktop/`、`crates/platform-web/`：桌面（winit + wgpu）与 WASM 浏览器后端
- `android/`、`crates/android/`：Android 宿主工程与原生库（包 `majiro-android`，`libmajiro.so`）
- `tools/`：`build-android.ps1`、`build-android.sh`、`build-font.py`、`run_checks.py`、`perf_baseline.py`
- `docs/`：集成、构建、第三方文档与对齐方案（`majiro-emulator-alignment-plan.md` 保留不动）

### 桌面与 WASM 入口（原 ReMajiro 能力保留）

```bash
cargo build --release --bin owarusekai --bin ruri --bin paradise
cargo build --release --target wasm32-unknown-unknown -p platform-web
wasm-bindgen target/wasm32-unknown-unknown/release/platform_web.wasm --out-dir web/pkg --target web
```

WASM 前端位于 `web/`（`index.html`、`main.js`、`worker.js`），需要与 `wasm-bindgen` 0.2.128 匹配的 glue 和跨源隔离（COOP/COEP）环境才能使用 `SharedArrayBuffer`；`python_scripts/dev_server.py` 是附带响应头的参考开发服务器（`pip install fastapi uvicorn && python python_scripts/dev_server.py --port 8000`）。完整检查与 Android 构建见 [`docs/build.md`](docs/build.md)。

## 构建与发布

- **本地构建与检查**：前置工具链（JDK 17、Rust stable 与双 Android target、cargo-ndk 4.1.2、SDK platform 36、build-tools 36.0.0、NDK 27.3.13750724）、串行执行约束与命令见 [`docs/build.md`](docs/build.md)。本地仅用调试签名，并存测试不得卸载正式宿主。
- **CI**：推送 `main` 触发 [`.github/workflows/build.yml`](.github/workflows/build.yml) 常规检查与构建（Windows 契约测试与桌面构建、WASM、Android 双架构 APK）；本仓库不含样本排序脚本，文档改动以 `git diff --check` 与人工核对为准。
- **正式发布**：须另获明确授权，从 `main` 手动触发 **Build and test** 工作流并传入未使用的 `v<主版本>.<次版本>.<修订号>` 标签（详见 [`docs/build.md#发布边界`](docs/build.md#发布边界)），核对 `versionCode`、`versionName` 与 [`CHANGELOG.md`](CHANGELOG.md) 对应版本段，发布 `Tyranor-Next-Majiro.apk`、`SHA256SUMS.txt`、`LICENSE`、`NOTICE`。

## 许可

本仓库继续采用 [AGPL-3.0](LICENSE)（661 行全文，不得删改或换协议），保留上游署名、作者版权与[来源与版权声明（`NOTICE`）](NOTICE)；第三方组件与内置字体许可见 [`docs/third-party.md`](docs/third-party.md)。本软件是与游戏引擎兼容的独立实现，与游戏发行商、权利人无关联；不包含游戏本体、补丁或存档，使用者需自备合法取得的游戏数据；相关作品与商标归各自权利人所有。
