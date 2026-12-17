# 第三方组件

本项目基于 ReMajiro 并以 AGPL-3.0 发布，上游作者署名、版权声明与许可说明见 [`NOTICE`](../NOTICE) 与 [`LICENSE`](../LICENSE)。

其余 Rust 依赖（winit、wgpu、serde、encoding_rs、fontdue、cpal、symphonia、wasm-bindgen 等）的许可见各 crate 随附声明与 `Cargo.lock`；本仓库没有游戏资源、游戏补丁或存档，也不包含签名私钥。

本项目不依赖 LibVLC 或其他视频解码库：Android 宿主当前不提供影片解码后端，影片缺失时按引擎既有行为记录日志或跳过。

## 内置字体

Android 内置 Noto Sans SC Regular 与 Noto Sans JP Regular（均为 SIL OFL 1.1），授权全文随字体位于 `android/app/src/main/assets/fonts/OFL.txt` 并打入 APK。启动时只立即解析当前语言主字体，另一套内置字体与系统兜底字体按需懒加载。它们不是游戏资源。

- **Noto Sans SC Regular**（译文 / 运行时 UTF-8 优先，与 JP 互为缺字回退）：
  - 源字体来自 Google Fonts 的固定提交 `1179807583d55291a13604e30b6affd988d08bb4`，路径 `ofl/notosanssc/NotoSansSC[wght].ttf`，源 SHA-256：`a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da`。
  - 静态字重 400（`android/app/src/main/assets/fonts/NotoSansSC-Regular.ttf`）由 fonttools 4.61.1 生成，没有按游戏文本裁剪字形；输出 SHA-256 为 `416a2984419619790a969c9572f6b12f081f40797f7eceb66a143f5a4fc3ae9a`。
  - 重建命令：`uv run --with fonttools==4.61.1 python tools/build-font.py --variant sc --source <下载的源字体>`。
- **Noto Sans JP Regular**（原文 / CP932 优先，与 SC 互为缺字回退）：
  - 源字体来自 Google Fonts 的同一固定提交 `1179807583d55291a13604e30b6affd988d08bb4`，路径 `ofl/notosansjp/NotoSansJP[wght].ttf`，源 SHA-256：`c2f3b4d463500a2ddcd3849cded1fceeb9fd6d1c32e6cbecd568453ba50fc68f`。
  - 静态字重 400（`android/app/src/main/assets/fonts/NotoSansJP-Regular.ttf`，5,766,912 字节）由 fonttools 4.61.1 生成，没有按游戏文本裁剪字形；输出 SHA-256 为 `f52887a68eb76526c065080d3a78953464dd8249a82ccafabd05afb8ec60b860`。
  - 重建命令：`uv run --with fonttools==4.61.1 python tools/build-font.py --variant jp --source <下载的源字体>`。
- 字体版权归 Adobe 及 Noto 项目原作者；没有安装或替换系统字体。
