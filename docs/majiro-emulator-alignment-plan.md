# Majiro Emulator 对齐实施方案

- 基线：ReMajiro `main`（55aa2b5）；参考仓库 majiro-emulator（源码快照 2026-12-12，17 款游戏在测）
- 范围：6 课题跨仓库对比得出的补充项 + 待确认清单裁决（均以 majiro-emulator 为参考）
- 状态：待拍板，本文件仅列方案，未改动任何代码

## 0. 待确认清单裁决（参考 majiro-emulator）

### 0.1 图形格式与算子

| 项 | 参考结论（majiro-emulator） | ReMajiro 调整 |
| --- | --- | --- |
| RC8 调色板通道序 | 调色板按 **RGB** 顺序读取：`rgba[c]=palette[i*3+c]`（`player/core/majiro_image.cpp:118-126`），索引页调色板 `palette[i*3]<<16 | palette[i*3+1]<<8 | palette[i*3+2]`（`player/core/portable_pixels_wrapper.inc:52-53`）；sepia 亮度 `2R+4G+B+1` 自洽 | `crates/formats/src/image.rs:131-140` 去掉 B↔R 交换，直取 RGB；索引页渲染/sepia 公式已按 RGBA，无需连带改 |
| `0xE91B0504 $make_thumbnail` | **10 参** `thumbrect(source,sx,sy,w,h,dest,dx,dy,dw,dh)`；两端须 depth 32（否则 OK no-op）；采样偏移 `{cw/5,ch/5},{2cw/5,3ch/5},{3cw/5,4ch/5},{4cw/5,2ch/5}`，`cw=w/dw`；源矩形越界报错；写入 dest 并清零 dest antidata mask（`player/runtime/majiro_syscalls.lua:774-779`、`player/native/majiro_pixels.cpp:1610-1636`） | `crates/vm/src/exec/handlers/inner_save.rs:115-124` 改为 10 参；`EngineHost` 实现 `thumbrect`（当前 `save_make_thumbnail_full` 仅 trace 默认实现，`crates/vm/src/host.rs:1184`）。`0x9143DC9E`（emulator `majiro_save.lua` 2–3 参版）已对应，实现时核对 4 点采样公式一致 |
| sepia 作用域 | 仅 depth 32，否则报错（`majiro_pixels.cpp:1787-1790`） | 删除索引页改写调色板分支（`crates/engine/src/host/pages.rs:760-782`），索引页调用改为拒绝/报错 |
| modify 缩放采样 | 统一逆映射最近邻 `floor((dx+0.5-x)/xs + origin)`，另有 2× 整数复制快路径；**无双线性 HQ**（`majiro_pixels.cpp:452-625,1972-1998`） | 移除/替换 `hq_scale_copy_page_region` 双线性分支（`crates/engine/src/host/pixel_ops.rs:558-737`，调用点 `pages.rs:1182-1292`），统一到与 emulator 相同的逆映射公式，保留 2× 快路径 |
| 禁则/悬挂缩进/行首超宽 | **无禁则、无悬挂缩进**；排字规则：`x>area[2] && x+advance>area[2]+area[4]` 才断开，行首字符必落（`player/runtime/majiro_text.lua:124-140`） | 删除 `crates/engine/src/text.rs` 禁则表（`:1387-1393`）、悬挂缩进与行首换行（`:486-509`），按 emulator 规则重写 console 排字；分页溢出判定 `console.y > area[3]+area[5]-font[2]` 时回原点 + 溢出通知 |

### 0.2 文字默认状态与阴影

| 项 | 参考结论 | ReMajiro 调整 |
| --- | --- | --- |
| 阴影模式 | `player/core/text_shadow.hpp:10-32`：`-1`=无；`mode=(v>>24)&127`、`color=v&0xffffff`、`x=max(1,h/9)`、`r=max(1,h/18)`；mode0=单影 `(x,r,color)`；mode1=八向描边；mode2=描边+`{(2r,2r),(2r,r),color}`；mode3=**先** `dropped(color|0x808080)` 再 `outline(color)`；mode4..7=**无效果** | `crates/engine/src/text.rs:1215-1249`：mode3 改为参考偏移/颜色/顺序；mode4..7 去掉环境开关附加的阴影/描边；颜色统一 `&0xffffff` |
| 默认字体规格 | console 初始 `{'',24,12,38}`（`majiro_console.lua:73`、`majiro_text.lua:114`）；fontout 初始 face `ＭＳ ゴシック`、20/10/25、shadow -1（`majiro_fontout.lua:48-50`）；console 默认 shadow **0**（黑色单影 mode0，`majiro_text.lua:157`），`$console_color(c)`→shadow=-1、双参显式（`majiro_console.lua:66-68`） | console 与 fontout 使用两套默认值（当前共用 `FontStyle::default` 20/10/25 + `background=-1`，`text.rs:35-49`）；console 默认改为 24/12/38 + shadow 0 |
| `legacy_font_defaults` | `save < 104` 为 legacy（`majiro_engine.lua:88`）：`$console_font`/`$fontout_font` 缺省 h=20、w=floor(h/2)、step=floor(h·5/4)、style=0；现代版保留 prior/默认（`majiro_console.lua:70-86`、`majiro_fontout.lua:64-78`） | 按引擎行为档案增加该开关并实现两组缺省逻辑 |
| fontout 状态模型 | 按线程链式节点：`$fontout_push` 新建并复制全局默认、`$fontout_pop` 回到 previous（`majiro_fontout.lua:48-64`） | `text.rs:257,907-941` 的 `HashMap<context_id, FontoutState>` 改为线程级链式状态，并补齐 `$fontout_push`/`$fontout_pop` 路由 |

### 0.3 音频

| 项 | 参考结论 | ReMajiro 调整 |
| --- | --- | --- |
| 主音量类别 | `effective()`：`music`→musicvolume；id 以 `voice` 开头→voicevolume；其余（sound/sound2-4/sound_ch）→**soundvolume**（`majiro_media.lua:50-65`） | 修正 `crates/engine/src/audio.rs:657` `sound_set_volume` 误用 `voice_master`→`sound_master` |
| 存档音频恢复 offset | emulator 的 `offset_ms` 来自其自有检查点字段 `started/paused_at`（`majiro_media.lua:130-165`）；原版 SavV1.10x 音频 blob 无位置字段 | **关闭该项**：ReMajiro 保持从头重放即符合原版；不改 |

### 0.4 调度与控制流

| 项 | 参考结论 | ReMajiro 调整 |
| --- | --- | --- |
| bsel 语义 | 注册记录 `stack_size`（`majiro_vm.lua:55-61,1365-1379`）；`bsel.x`=三键同注册；`bsel.clr` 清非析构槽；`signal` **内层→外层**扫描，`forward_only` 时要求 `hook.offset>next`（首次左键 signal 传 true，`majiro_syscalls.lua:1263-1271`），命中清三槽并记 `pending_input(depth,stack_size)`；`unwind_input` 在帧数>注册深度时先 unwind 再截栈到 `stack_size` 后跳转（`majiro_vm.lua:881-908`）；析构 `bsel.5` 在每次 ret 触发（`:786-796`） | `crates/vm/src/scheduler.rs:178-263` + `exec.rs` 0x83B..0x83D/0x843/0x845..0x847：帧上记录注册深度与栈深、内→外扫描、跳转前 unwind 帧与栈、三键/任意键统一；析构改到 ret 触发 |
| `$wait` 快进中断 | `-2/0`→yield；其他负值→context 等待；正值→time 等待；都带 `fast_interrupt`，仅主线程在 `$is_fast_mode()!=0` 时下一 tick 立即取消等待（`majiro_syscalls.lua:1139-1151,1278-1282`） | `crates/vm/src/exec/handlers/inner_scene2.rs:413-479` 打标；`scheduler.rs` 主上下文快进时清 wait（wants_result 压 0） |
| `$exit` 负参 | 参数非空且≠0 时先停所有 `voice*` 通道；仅缺省或 `>=0` 才退出 context（`majiro_syscalls.lua:1123-1137`） | `inner_scene2.rs:405-411` 对齐 |
| `$thread_end` | 目标 0/1 拒绝终止返回 0（`majiro_syscalls.lua:1204-1210`） | `crates/vm/src/exec/handlers/inner_ctx.rs:33` 加保护 |

### 0.5 脚本格式

| 项 | 参考结论 | ReMajiro 调整 |
| --- | --- | --- |
| `main=0xFFFFFFFF` | 合法「无入口」脚本；非 sentinel 的 main 与所有 entry 必须落在指令边界，否则报错（`scripts/convert/majiro_mjo.py:106-109`、`scripts/tests/test_formats.py:65-76`、`player/core/majiro_core.cpp:140-160`） | `crates/formats/src/script.rs:112` 接受 0xFFFFFFFF 并标记无 main；main/entry 增加指令边界校验（formats 内加最小指令扫描或 vm 加载时校验） |
| `MjPlainBytecode` | 明文签名合法（`player/core/majiro_core.cpp:130-132`） | `crates/formats/src/script.rs:74-77` 增加 `"MjPlainBytecode"` → 未加密 |

---

## 1. 实施分期与任务清单

### Phase 1 — 地基（低风险高回报，先做）

| # | 任务 | 主要落点 | 验收 |
| --- | --- | --- | --- |
| 1.1 | MJO 解析对齐：plain 签名、main sentinel + 指令边界校验、精确 bytecode size | `crates/formats/src/script.rs` | 独立字节夹具单测：`MjPlainBytecode`、`main=0xFFFFFFFF` 合法、`0xFFFFFFFE`/非边界 entry 拒绝 |
| 1.2 | ARC/图像/存档结构校验：V1 终止项 `(0,total)`、name NUL 计数、成员重叠；图像 32768 / 总像素 16M；readmark/MSS 结构校验；缺图 1×1 空页；RC8 RGB 调色板 | `crates/formats/src/{archive,image,save,script}.rs`、`crates/engine/src/host/{page_source,text_files,pages}.rs` | 夹具单测 + 现有 3 游戏启动无回归 |
| 1.3 | opcode / syscall 诊断名表：用 `player/tables/syscall_names.lua`（450 名，可覆盖无名 hash 217 个）、`references/majiro-py/known_hashes.json`（functions/variables/callbacks/groups）、`opcodes.py`/`opcodes.lua`（含栈效应）生成/纠正 `INNER_VM_DIAGNOSTIC_NAMES`、`outer_opcode_name`，CALL 目标/变量/回调日志带上名称 | `crates/vm/src/opcode.rs`、`crates/vm/src/exec.rs`（日志） | 表生成脚本可复跑；purely diagnostic，VM 行为不变 |
| 1.4 | 可逆 CP932 字符串层：平面 15 私用区原生字节转义，替换 `Value::string_text` 的 UTF-8 直塞；解锁 IRv2 `utf8` 载荷在拼接/strlen 的路径 | `crates/vm/src/value.rs:100-112`、`crates/vm/src/exec/handlers/{helpers,inner_strmath,inner_text}.rs`、`crates/vm/src/text.rs` | 256+65536 字节单位往返穷举测试；IRv2 UTF-8 脚本字符串拼接回归 |
| 1.5 | 存档：布局泛化（1.102 变体 0x9FD0/0x90/媒体头 0x2E0，按 magic 自动选布局）；恢复校验 `code_crc32`/`line_count`/身份；`FsStore` 原子写（tmp+rename）；系统档/readmark 周期增量落盘 | `crates/formats/src/save.rs`、`crates/vm/src/save.rs`、`crates/engine/src/storage.rs:31-36`、`crates/engine/src/host/save_host.rs`、`crates/shell/src/lib.rs` | 三布局 sav round-trip 字节稳定；故障注入（写失败不破坏旧档）；readmark 行数变化拒收旧档 |
| 1.6 | 页面资源 PNG/BMP：`png>bmp>rct>rc8` 候选顺序、ARC 内 PNG/BMP 解码、PNG alpha→`name_.rc8` 遮罩 | `crates/engine/src/host/{page_source,text_files}.rs`、`crates/formats/src/image.rs`（或新 png 解码复用 `png` crate） | 构造 PNG/BMP 夹具页加载与遮罩测试 |
| 1.7 | 测试夹具起步：formats 字节夹具、VM 语义表（整数/浮点/数组/strsplit）、IR 往返（identity/文本/重定位）、sav round-trip | 各 crate `#[cfg(test)]`；参照 `scripts/tests/{test_formats,test_vm,test_native_string_bytes,test_array_indices}.py` | `cargo test --workspace` 通过并在 CI/脚本可复跑 |

### Phase 2 — 语义补齐

| # | 任务 | 主要落点 | 验收 |
| --- | --- | --- | --- |
| 2.1 | 引擎行为档案数据化：`EngineControls`（numeric x87/sse32、minmax_arguments、string_case、text_controls、voice_controls、screen_controls、graphics_controls、dialog_controls、audio extensions、platform/external controls、legacy_font_defaults、save 版本→布局表）；资源/启动层 TOML；无 EXE 时按 ARC 版本 + `MajiroSavV1.10x` 兜底推导 | 新数据文件 + `crates/engine/src/profile.rs`、`crates/engine/src/audio.rs:1308`（扩展顺序）、`crates/shell/src/lib.rs`、`crates/vm/src/`（数值/字符串语义开关） | 三游戏 profile 等价迁移；构造覆盖 17 款游戏档案的配置解析单测；逐项行为开关有测试 |
| 2.2 | VM syscall 补齐（按 97 个未路由中 59 个有 provider 的优先级）：对话框族 14 种 + `$dialog_input$` + 3 个 setup 对话框（异步语义，`confirm_yes_no` 真实回调）；`$get_variable$`/`nowarn$`、`$dim_copy#/$#/%#`、`$dim_create%#`、`$dim_release#/%#`；`$console_next/next_wipe/prev_wipe/dispose/histbuff_clear`；`$exec_func`、`$kb_read`、`$keybd_enable/disable`、`$do_mouse_capture`、`$set_mouse_capture_right`；`$chr$`、`$strcmp`、`$strdate$/$strtime$/$get_current_time$`；`$file_write_open/$file_puts`；`$reg_read$/$reg_write_string`；fast/ultra 族、`$voice_setup` 等；外层缺码 `0x231/0x308/0x310/0x318/0x320`；`$rand` 种子入档 + `$rand!`；`conv.i` INT_MIN、`i32::MIN/-1` panic、truthy 单字节串、大小写折叠/CP932 比较；`$wait/$exit/$thread_end/bsel` 裁决项 | `crates/vm/src/exec/handlers/inner_*.rs`、`crates/vm/src/{host,value,opcode}.rs`、`crates/vm/src/exec.rs`、`crates/vm/src/scheduler.rs`、`crates/vm/src/save.rs`、`crates/engine/src/host/{adapter,text_host}.rs` | 每个 syscall 带单测/夹具；对话框/数组族有最小脚本回归；现有 3 游戏无回归 |
| 2.3 | 文字渲染裁决项落地：字格模型 `half×(1|2)`、禁则/悬挂缩进移除与行首规则、阴影 mode0..7、console/fontout 双套默认值、`$console_color` 默认 shadow、fontout 线程栈与 `$fontout_push/pop`、fontout boxed `\n`/按宽折行/proportional/高度 0→20/返回最大行宽 | `crates/engine/src/text.rs`、`crates/engine/src/host/text_host.rs`、`crates/vm/src/exec/handlers/{inner_text,inner_init,inner_render}.rs` | 文本黄金表测试（折行/禁则/阴影/默认规格）；3 游戏对话框截图对比 |
| 2.4 | 图形算子系统：`$fuchidori_copy`(4AFC5C07) 与 `$grp_alfa_tabled_copy`(E5E4E2FF)→表拷贝/fade 表；`0xE91B0504` 10 参 thumbrect；`sprite_paste` visibility stack 与 opacity 早退、混合截断对齐；32→8 拷贝；extcopy 调色板式 ±1 LSB；每游戏 `color_bytes=3|4`/`indexed_extcopy`；sepia 仅 32 位；modify 最近邻采样替换 HQ；`$sprite_alfa_define_abs` | `crates/engine/src/host/{pixel_ops,pages,sprites,adapter}.rs`、`crates/vm/src/exec/handlers/inner_{render,save}.rs` | 像素快路径逐字节差分夹具（随机页、固定种子）；算子单测 |
| 2.5 | 输入/媒体/设置：桌面壳触屏/虚拟鼠标/手柄与 `repeat` 语义、点击去抖 350ms、清除 fast/auto、`mk_wait/unwait` 释放；影片 `repeat/fromto` 保留参数、纹理影片族、鼠标取消门控；音频主音量类别修正（`sound_set_volume`→`sound_master`）、扩展按档案；`$reg_read$`、`$voice_setup`、`$voice_musicdown_vol` 等设置项 | `crates/engine/src/host/input.rs`、`crates/owarusekai/src/lib.rs:304-392`、`crates/engine/src/{audio,video}.rs`、`crates/vm/src/exec/handlers/inner_{input,audio,scene2}.rs` | 输入语义单测 + 手动走查清单 |
| 2.6 | 补丁严格校验 + FONTCHANGER：catalog `source_sha256`/code_size/逐条 offset/opcode/原文校验（重复 offset 不再是静默覆盖）；`hook.ini` 解析（≤64KiB、UTF-16/UTF-8/SJIS/GBK 严格解码、BOM、双引号、重复键报错、Charset=128 等校验、相对 TTF 路径校验）；字体权重映射；编码归一（GBK→cp936、UTF8→utf-8、windows-31j→cp932、BOM 容忍） | `crates/engine/src/patch.rs:575-614`、新 `fontpatch.rs`、`crates/engine/src/text.rs` 字体加载 | 构造 hook.ini/目录夹具单测；现有补丁目录兼容 |

### Phase 3 — 性能与工程化（按需）

| # | 任务 | 主要落点 | 验收 |
| --- | --- | --- | --- |
| 3.1 | 延迟像素/局部上传：`scale==1` 时 PageOp 不丢弃（当前 `renderer.rs:1273-1275` 整段丢弃、脏页整页重传），DisplayList 重放 + 脏区局部纹理更新；整数采样表 texelFetch 替代浮点 UV；高分重放双 target 乒乓 | `crates/engine/src/{renderer,gpu,render_model}.rs`、`crates/engine/src/host.rs` | 帧级耗时对比（`render_profile`）、画面逐像素回归 |
| 3.2 | 测试体系完善：VM 语义审计表、像素差分 oracle、文本黄金表、缓存/事务故障注入、性能基线脚本、统一 runner + JSON 报告 | 新 `tests/`、脚本 | 可一键运行并输出报告 |
| 3.3 | 可选：在线翻译显示层、PC 原版存档双向写回、旧索引迁移（视需求再评估） | `patch.rs` / `save.rs` | 需求确认后再立项 |

## 2. 明确不做 / 暂不做

- `majiro_tile_program.lua` / `majiro_tile_machine.lua`：单款游戏 EXE 布局离线还原 hack（麻将小游戏），与 Majiro 图形无关，不引入。
- Android/JNI 的 FramePublication/OrderedPresenter 及 CPU 合成直出优化：wgpu 直呈已覆盖。
- 存档音频恢复 offset：原版 blob 无位置字段，保持从头重放（见 0.3）。

## 3. 残余风险与验证要求

- 本次裁决均以 majiro-emulator 实现为参考；RC8 RGB 调色板、禁则移除、modify 最近邻替换等会改变现有画面输出的项，需要真机/样张截图回归后再合入。
- `legacy_font_defaults`、`text_controls`、`numeric` 等档案字段对当前 3 款游戏的具体取值需在实现 2.1 时按 ARC 版本/存档签名对照填入，并回归现有行为。
- 1.5 的增量系统档写盘涉及调度边界与原子性，需故障注入测试覆盖。
- 建议按 Phase 1 → 2 → 3 推进；每个 Phase 结束跑全量 `cargo test` 与 3 款游戏冒烟。
