# Majiro 仓库规范

本文档面向协作者与 AI Agent，规定 `Tyranor-Next-Majiro` 的源码分叉维护边界、兼容改动规则、TYN 启动契约、验收原则、仓库导航与按改动范围检查流程。对话回复、代码注释和文档默认使用简体中文，代码标识符、命令行与 API 名保持英文原名。

相关文档：[玩家说明](README.md) · [本地构建与检查](docs/build.md) · [TYN 集成说明](docs/tyn-integration.md) · [第三方组件](docs/third-party.md) · [对齐方案](docs/majiro-emulator-alignment-plan.md)

## 1. 仓库定位与边界

本仓库是 [Tyranor Next](https://github.com/SIRENA-Core/Tyranor-Next)（TYN）的 **Majiro 引擎外置宿主**，由 SIRENA-Core 独立维护 [luoyily/ReMajiro](https://github.com/luoyily/ReMajiro) 的源码分叉：直接修改本仓库 Rust 源码与 Android 宿主，并说明偏离原行为的依据；不再同步上游、不维护上游补丁，不向上游推送、提 PR、报 issue 或代为发布。

| 内容 | 维护位置 |
| --- | --- |
| Java 启动入口、权限申请、身份校验、请求解析、`:game` 进程切换、Gradle 打包与 JVM 契约测试 | `android/` |
| Android 原生库 `libmajiro.so`（包 `majiro-android`）、设置合并与 Android 平台适配 | `crates/android/` |
| Majiro ARC（V1/V2/V3 与分卷）、MJO 脚本、RCT / RC8 图像、SAV / MSS / readmark 存档解析 | `crates/formats/` |
| 脚本虚拟机、指令处理与等待状态 | `crates/vm/` |
| VFS 与补丁挂载、行为档案、渲染、文本、音频、影片接口与存储 | `crates/engine/` |
| 游戏会话、输入与帧驱动 | `crates/shell/` |
| 桌面程序入口（`owarusekai` / `ruri` / `paradise`）与 WASM 浏览器后端 | `crates/owarusekai/`、`crates/ruri/`、`crates/paradise/`、`crates/platform-desktop/`、`crates/platform-web/` |
| 只读诊断与性能基线、统一检查 runner、Android 构建脚本、字体生成 | `tools/` |
| TYN 扫描界面、游戏库与 Majiro 识别器 | TYN 主仓库（识别与启动已接入，见 `docs/tyn-integration.md`；本仓只读对照，不拷入主 App 源码） |

- **许可与历史边界**：保留上游署名、作者版权、[NOTICE](NOTICE) 与 [AGPL-3.0 全文](LICENSE)（661 行，不得删改或换协议）。[第三方声明](docs/third-party.md)、[TYN 集成说明](docs/tyn-integration.md)与[对齐方案](docs/majiro-emulator-alignment-plan.md)各有适用范围，后续结论写入对应活跃专题；`docs/majiro-emulator-alignment-plan.md` 保留不动。
- **改动隔离与平台兼容**：开工先核对工作区状态、任务基线与远端，保留已有改动；只改相关文件，新增平台依赖和锁文件变动须说明原因。Android 专用逻辑放在 `android/`、`crates/android/` 及条件编译路径，保持桌面与 WASM 行为。
- **数据与敏感物红线**：游戏目录除 `<游戏根目录>/savedata/` 存档目录外严格只读（禁止改写封包、脚本、素材、补丁或 EXE）。不得提交游戏封包、脚本、素材、截图、录屏、存档、解包或逆向输出，测试夹具一律使用合成数据。不得提交私钥、keystore、凭据、token、`local.properties`、个人路径、用户名、设备序列号、日志、APK、AAB 或构建目录。文档使用仓库相对路径，设备路径使用虚构示例。

## 2. 源码分叉与兼容改动规则

1. **复现优先与依据明确**：记录确切发行版、语言、补丁和原版表现，先复现最早差异。优先复用已验证的数据规则；依据资源、脚本、原程序和同版运行记录确定格式、布局、时序与例外，写清来源。不得凭游戏名、目录名或单个样本写通用判断。
2. **分层解耦与静态分析**：归档、脚本、图像与存档解析在 `crates/formats`，挂载与补丁在 `crates/engine`。分开处理格式解析、引擎档案判定与 TYN 识别，不建作品准入名单。补丁目录为含 `patch.toml` 的子目录；`gameLanguage` 选择数据来源，`ja` 忽略补丁（字符替换型汉化没有日文脚本，仍按对照表还原显示）、`auto` 失败回退并记日志、`zh-CN` 缺少可加载补丁必须报错。只静态解析补丁与 `hook.ini`，不执行游戏程序或加载其 DLL。字符替换型汉化的对照表与异或常量须在运行时从玩家目录的 DLL 按结构读取，仓库不得保存密钥、对照表、DLL 片段或还原后的文本；加壳程序不脱壳。
3. **逐层核对与覆盖口径**：脚本解析、`crates/vm` 执行、引擎渲染和存档恢复逐层核对。缺资源或未知指令的警告、近似效果和被跳过的行要单列，不能算功能通过。
4. **行为档案与回退**：引擎档案在 `crates/engine/src/profile.rs` 与 `crates/engine/profiles/*.toml` 中维护（`owarusekai` / `ruri` / `paradise`）。Android 宿主对未知目录依次按已有存档魔数、顶层 EXE 内的存档标识（只静态读取）、`.env` 分辨率与 ARC 卷命名启发式判定，默认 `owarusekai` 并记录警告；旧参数 `PROFILE` 可显式指定档案名。推导失败先查数据与算法，特定兜底须说明适用条件并覆盖有、无该数据的路径。
5. **共用路径与无数据回归**：修改共用路径时补合成正反例，并选受影响的旧作、不同档案或另一语言做回归；缺样本时记录可检查的边界和未测风险。不能用编译、覆盖数字、直接启动或调试跳转代替正常操作。

## 3. 宿主契约与安全边界

以 TYN 的标准宿主启动协议为约定，本仓库维护[宿主实现说明](docs/tyn-integration.md)。主 App 仓库只读，扫描器问题记录后交主仓库处理。不得擅改以下行为：

- **Android 入口与协议版本**：包名 `com.tyranor.next.majiro`，唯一导出入口 `.MajiroLaunchActivity`（`excludeFromRecents`、`taskAffinity=""`），显式 action `com.tyranor.next.majiro.action.RUN`，严禁声明 `MAIN` / `LAUNCHER` 桌面入口；运行组件 `.MajiroActivity` 不导出、独立进程 `:game`、`sensorLandscape`、`singleTask`、`lib_name=majiro`。标准协议版本 `1`，`ENGINE` 为 `majiro`，前缀 `com.tyranor.next.extra.*`；出现任一标准键即走标准分支，禁止用旧键补缺；旧前缀 `com.tyranor.next.majiro.extra.*` 仅保留作手动调试兼容。
- **外部输入校验与设置合并**：外部输入均按不可信输入校验，协议版本、引擎、目录和身份错误拒绝启动。提示语言（`LOCALE`）与游戏语言独立，`LOCALE` 只影响宿主提示弹窗。可选项非法按缺省处理，`gameLanguage` 缺省 `auto`；`bgmVolume` / `voiceVolume` / `seVolume` 为 `0..100` 整数（越界夹到范围）并映射为宿主音频主音量（0..100 对应引擎 0..1000），在引擎启动时应用，不改写游戏内保存的设置；`textSpeed` / `readTextSpeed` / `autoSpeed` / `stopVoiceOnAdvance` / `screenEffects` / `spriteAnimation` / `quickBar` 只按协议校验并记录，当前无对应宿主级引擎字段，不应用；`quickBar` 无快捷栏实现。其他字段缺省保留游戏内现值。修改协议须同步专题文档与合成测试。
- **身份推导与存档位置**：`GAME_KEY = lowercase_hex(SHA-256(profile + "\0" + canonicalPath)[0..12])`；自动 `profile` 为 `mjo-` + 12 位 hex，来自游戏目录顶层 `.arc` 文件的指纹（小写文件名升序拼接 `name_lower + "\0" + 十进制大小 + "\n"`，无 `.arc` 时用 `start.mjo`），指纹与路径无关、随目录数据变化；旧参数显式 `PROFILE` 合法（`[a-z0-9][a-z0-9_-]{0,63}`）时原样保留。原生引擎侧已知档案名直接采用，否则依次按存档魔数、顶层 EXE 内的存档标识、`.env` 分辨率与 ARC 卷命名判定，默认 `owarusekai` 并记警告。目录须 canonical 化、以 `/storage/` 开头、不在 `Android/data` 或 `Android/obb` 内，且顶层有可读 `.arc` 或 `start.mjo`。游戏存档（编号档、快速档、`last`、`external`、`majiro_system.mss`、`majiro_readmark.mss` 与引擎配置）统一写入 `<游戏根目录>/savedata/`（大小写不敏感复用已有目录、校验规范路径不跳出游戏目录、临时文件原子替换、不可写时弹窗报错不回退）；宿主私有 `filesDir/games/<GAME_KEY>/` 仅存放旧 `userdata/` 原件与一次性迁移标记（不覆盖已有 PC 档、失败弹窗阻断启动待重试、成功后不重复导入），`filesDir/save-text-sidecars/` 按存档内容 SHA-256 存放 UTF-8 无损还原侧车（不进 `savedata/`、与路径无关），不得用 `GAME_ID`、显示名或语言替代存档身份。
- **内置字体按需加载与触控时序**：Android 内置 `NotoSansSC-Regular.ttf` 与 `NotoSansJP-Regular.ttf`（均为静态 400 字重），启动仅立即解析当前语言主字体，另一套内置字体与系统兜底字体按需懒加载且失败仅记录一次，桌面与 WASM 行为不变。触控换到新坐标时先让脚本完成一次热区或指针轮询（带超时兜底）再发左键按下，不写作品或坐标特判。

## 4. 兼容性与验收原则

- **证据口径**：Android 宿主为初次改造，当前仅有编译、Rust 单元测试与 JVM 契约测试层面的记录；**未在真机或模拟器实测前不得写“已验证在 Android 运行”或“已测”**。原 ReMajiro 的桌面（Windows 原生）与 WASM 浏览器端验证记录单独标注，不计入 Android 宿主实测。
- **TYN 集成门槛**：主 App 已接入 Majiro 识别器（接入约定见 `docs/tyn-integration.md#tyn-扫描规则`）；只有经 TYN 实际扫描启动过的作品和版本才能写成已通过。手动 `adb am start` 仅用于隔离请求问题，不计入 TYN 扫描拉起。
- **证据要求**：设备走查时写明设备或模拟器、系统、ABI、语言与补丁、推进范围、证据与未测项。中文补丁为重点，有原版数据的同时回归。
- **单项判定五词**：逐项对照统一使用 **`一致`** / **`平台例外`**（须说明原因与玩家影响）/ **`缺陷`**（须附复现步骤）/ **`未验证`**（须注明待测范围）/ **`不适用`**。
- **四级支持等级**：沿用 [`README.md` 的四级定义](README.md#已验证与未验证作品)（**未验证** / **实验** / **部分** / **完整**），原项目声称与本宿主实测分开，不倒改历史记录，也不在缺乏新证据时越级抬高当前支持等级。
- **作品表规范**：`README.md` 的作品表保持「原 ReMajiro 记录（桌面 / WASM）」与「Android 宿主实测等级」分列；新增作品须有 Android 宿主实测记录才可脱离「未验证」。本仓库不含样本排序脚本，文档改动以 `git diff --check` 与人工核对（日期、名称、版本列、链接）为准。

## 5. 仓库导航

- `android/`：Android 宿主工程（`app/build.gradle.kts`、`app/src/main/AndroidManifest.xml`、`MajiroLaunchActivity.java`、`MajiroLaunchRequest.java`、`MajiroProfile.java`、`MajiroSaveDir.java`、`MajiroActivity.java`）与 JVM 契约测试（`tests/MajiroProfileTest.java`、`MajiroLaunchRequestTest.java`、`MajiroSaveDirTest.java`）。
- `crates/android/`：Android 原生库 `libmajiro.so`（包 `majiro-android`，设置合并、目录/补丁选择与平台适配）。
- `crates/formats/`：Majiro ARC（V1/V2/V3 与分卷）、MJO 脚本、RCT / RC8 图像、SAV / MSS / readmark 存档解析。
- `crates/vm/`：脚本虚拟机、指令处理、IR 与等待逻辑。
- `crates/engine/`：VFS 与补丁挂载（`vfs.rs`、`patch.rs`、`fontpatch.rs`）、行为档案（`profile.rs`、`profiles/*.toml`）、渲染与文本（`renderer.rs`、`text.rs`）、音频与影片接口（`audio.rs`、`video.rs`）、存储与启动（`storage.rs`、`boot.rs`）。
- `crates/shell/`：游戏会话、输入与帧驱动（`lib.rs`）、游戏档案探测（`profile.rs`）与窗口包装（`window.rs`）。
- `CoreSession` 不持有窗口和图形设备。修改调度时同步检查默认 `GameSession` 及 `cargo test --locked -p shell --no-default-features -j 2`，避免将 wgpu、winit 引回无窗口构建。
- `crates/owarusekai/`、`crates/ruri/`、`crates/paradise/`：桌面程序入口，二进制名 `owarusekai`、`ruri`、`paradise`。
- `crates/platform-desktop/`、`crates/platform-web/`：桌面（winit + wgpu）与 WASM 浏览器后端。
- `tools/`：工程工具脚本（`build-android.ps1`、`build-android.sh`、`build-font.py`、`run_checks.py`、`perf_baseline.py`）。
- `docs/`：活跃文档（`tyn-integration.md`、`installed-localization.md`、`build.md`、`third-party.md`）与对齐方案（`majiro-emulator-alignment-plan.md`，保留不动）。
- `.github/workflows/build.yml`：CI 检查构建与 `main` 手动签名发布工作流。

## 6. 按改动范围检查与交付

按下表合并受影响项，完整命令见[本地构建与检查](docs/build.md)。Cargo、Gradle、设备部署必须串行执行，按 16 GB 总内存预算安排，必要时限制并行度（`-j 2`）。只读审查不编译、不启设备。

| 改动范围 | 必做检查 |
| --- | --- |
| 仅文档 | 核实出处、相对链接、标题锚点、源码路径与命令参数，运行 `git diff --check` 与 `git diff --cached --check`；本仓库无样本排序脚本，人工核对 `README.md` 作品表，无需构建或设备 |
| Rust、脚本、资源、存档 | `cargo test --workspace --locked -j 2` 与桌面构建（`cargo build --release --bin owarusekai --bin ruri --bin paradise --locked -j 2`），共享路径检查 WASM（`cargo build -p platform-web --target wasm32-unknown-unknown --locked -j 2`）；按需运行 `python3 tools/run_checks.py` |
| Android、启动或设置 | 双 ABI 原生库与 APK（`tools/build-android.ps1 -Release` / `tools/build-android.sh --release`），契约相关跑三组 JVM 测试（`MajiroLaunchRequestTest`、`MajiroProfileTest`、`MajiroSaveDirTest`；`MajiroProfileTest` 在大小写敏感文件系统执行），检查新旧参数、错误输入、设置校验和后台重启 |
| 运行效果、输入或识别 | 在真机或模拟器验证对应 APK，按集成说明走 TYN 扫描与目标操作并留证，记录未测项；未实测不得写成已测 |
| 构建与发布配置 | 对照工作流、依赖、ABI、许可资产和版本，跑受影响构建，不能靠实际发布试错 |

### 提交与交付规则

- 提交前核对 `git status`、工作区和暂存区差异，运行 `git diff --check` 与 `git diff --cached --check`。
- 中文提交说明写明做了什么、没做什么和验证范围；只报告实际执行结果，失败先修复或说明阻塞，未提交不称完成。
- 未经明确授权不得推送、提 PR、合并、打标签、创建 Release 或分发产物，不得修改仓库可见性或设置。正式签名只走 [`main` 手动发布流程](docs/build.md#发布边界)，本地仅用调试签名。
