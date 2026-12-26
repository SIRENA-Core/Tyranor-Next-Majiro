# 无窗口会话

`shell::CoreSession` 管理 VM、EngineHost、启动阶段和帧调度。默认功能 `renderer` 提供 `shell::GameSession`，保留 Android、桌面和 Web 的窗口、呈现、诊断与音频调用入口。两种入口共用同一套脚本调度逻辑。游戏档案探测移到 `shell::profile`，Android 继续从原模块路径访问。

## Rust 接入

嵌入方对 `shell` 与 `engine` 两个依赖都设置 `default-features = false`。检查最终依赖树，避免其他成员重新启用 renderer。游戏目录与字体路径由宿主选择，先按 `shell::profile::resolve_game_profile` 结果配置 VFS 卷优先级，再通过 `EngineHost::with_profile` 载入字体与档案。初始化会读取系统数据，应在 bootstrap 前调用 `set_save_store` 指定存储。只读验证使用 `MemoryStore`。

1. `CoreSession::bootstrap(host, &profile, budget)` 按档案加载预载脚本与入口。预算必须大于零，缺失脚本返回错误。
2. 在所属线程通过 `on_input` 顺序提交逻辑坐标输入。用 `advance(elapsed)` 提供排除暂停区间的单调累计时长。调度器使用宿主提供的活动时间和指令预算，诊断与系统持久化限频仍使用实时时钟。旧窗口入口保留原有时钟和时间片。
3. 每次处理 `FrameOutcome` 及可选 `RenderFrame`。Poll 请求下次刷新，Wait 等待事件，WaitUntilMicros 的参数为相对等待时长。宿主处理退出、指针和全屏请求。没有新画面时保留上一帧。推进失败后释放会话。
4. `RenderFrame` 包含逻辑页面、重建所需页面、页面操作、显示页、精灵和释放记录。逻辑像素已包含 VM 的页面写入，使用这些像素时避免再次执行同一批页面操作。高清显示与影片需要另行处理。可用 `presented_pixels()` 对照逻辑画面，该方法不推进脚本，不含视口偏移、影片或高清呈现层。
5. 暂停时停止推进并调用 `suspend_audio`，恢复时调用 `resume_audio`。结束时停止音频并按需调用 `persist_and_quit`。平台对话框、音频和影片后端仍有进程级服务，不保证多个宿主完全隔离。

## 检查

```sh
cargo test --locked -p shell --no-default-features -j 2
cargo tree --locked -p shell --no-default-features --edges normal
# MAJIRO_ROOT 指向本地合法游戏副本，测试只使用内存存档
MAJIRO_FONT="$PWD/android/app/src/main/assets/fonts/NotoSansJP-Regular.ttf" \
  cargo test --locked -p shell --no-default-features -j 2 --test core real_core -- --ignored
```

真实游戏检查覆盖由正常入口启动、输入和无窗口帧交付。跨后端像素比对由嵌入方执行。分发时保留 [LICENSE](../LICENSE) 与 [NOTICE](../NOTICE)。

## 可选对白捕获

在 bootstrap 前调用 `EngineHost::with_dialogue_capture()`。默认关闭，现有窗口宿主无需改动。每次推进后读取 `CoreSession::dialogue()`，以会话内的 sequence 区分重复台词。返回当前可见的控制台正文、脚本名和可选姓名弹窗信息。打字动画不会为每条复制带生成新序号。菜单、图片文字和任意 FontOut 绘制不在此范围内。

回注时先由宿主校验会话和序号，在会话线程调用 `dialogue_frame(Some(text), rgba)`。该方法对最近一次呈现的逻辑页面副本排版纯文本，可选返回合成像素。它不调度 VM，不改变历史、游标、原始画面或脚本控制码。后续帧由宿主按当前序号决定是否继续显示译文，传 None 恢复原画面。支持直接绘制及等尺寸单次中转的对白页，译文受原框和字体限制。模拟器窗口、高清显示层及脚本自绘选择项沿用游戏原始内容。

本地样本可用上面的环境变量运行 `cargo test --locked -p shell --no-default-features -j 2 --test core dialogue_redraw -- --ignored`，该测试使用 800×600 样本的开始按钮坐标。

## 嵌入式检查点

`CoreSession::checkpoint()` 在脚本已提供原生保存点且存在可用逻辑画面时返回 MJC1 字节。不可保存时返回 None，宿主应保留已有槽位。检查点包含脚本生成的 SAV、系统变量、已读记录、已看图片标记和最近一次原始逻辑呈现，保留可见页、精灵与可选对白背景。宿主另行管理游戏及版本标识、活动时间、输入坐标、槽位、缩略图与完整性校验。负载包含游戏数据，只保存在私有存储，限可信来源。

使用新的 EngineHost 和独立音频输出调用 `CoreSession::from_checkpoint`。它在内存存储中载入系统数据，执行初始化入口以注册回调与常驻资源，校验原生脚本帧并调度 HOT_RESET。提交前保留原会话，成功后用 `dialogue_frame(None, rgba)` 立即交付存档原画面，再由正常 advance 执行脚本重建。实际续玩位置遵循脚本最近的原生保存点，打字进度、过场或声音可能从该点重播。影片期间不支持捕获。该容器仅用于嵌入式宿主，Android 继续使用既有文件与侧车协议。

通过上文的游戏路径和字体变量运行 `cargo test --locked -p shell --no-default-features -j 2 --test core checkpoint_story -- --ignored`，在同一剧情位置检查重建画面、翻译副本与后续正文。
