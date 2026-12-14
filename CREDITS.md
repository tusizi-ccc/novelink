# 致谢

Novelink 不是从零开始的项目。它的渲染、排版、EPUB 解析、网络与业务逻辑都来自
**Kindlia**，Android 原生外壳则是在 Kindlia 的 Android 移植版基础上改名的。
没有这些前人的工作，就没有这个仓库。

## 上游项目

### Kindlia

- 项目：[mmnnwjw/Kindlia](https://github.com/mmnnwjw/Kindlia)
- 作者：**mmnnwjw**
- 许可：GPL-3.0-or-later
- 本项目使用的内容：`kn-app` / `kn-ui` / `kn-render` / `kn-text` / `kn-net` /
  `kn-platform` / `kn-android` 的 Rust 源代码与架构，以及 Android（Kotlin）外壳、
  构建脚本与接口契约文档。本项目在其基础上改名为 Novelink、调整版本号、
  把更新检查接到本仓库的 GitHub Releases，并在此基础上继续开发。

Kindlia 本身最初是把越狱 Kindle 上的原生阅读客户端改造成 Android 原生应用；
更早的源头是 [KinNovel](https://github.com/mmnnwjw/KinNovel)。这些脉络都值得说明，
因为它们决定了本项目的整体架构（立即模式渲染、差分重画、Rust 核心 + 平台外壳分层）。

**特别感谢 mmnnwjw 选择以 GPL-3.0-or-later 发布 Kindlia。** 正是这个许可让本项目
可以合法地 fork、改名并继续分发。按 GPL 的要求，本项目同样以 GPL-3.0-or-later
发布，完整许可文本见仓库根目录的 [`LICENSE`](../LICENSE)。

### Novelia

- 站点：<https://novelia.cc>
- 关系：Kindlia / Novelink 都是 **Novelia（轻小说机翻机器人）的第三方客户端**，
  不是官方应用。翻译、文库与账号服务均由 Novelia 提供；本项目只负责阅读界面与本地缓存。

## 第三方组件与素材

按依赖与素材分别列出。各组件的许可全文随其源码或数据文件一同保留。

| 组件 | 用途 | 许可 |
| --- | --- | --- |
| [rustls](https://github.com/rustls/rustls) + [aws-lc-rs](https://github.com/aws/aws-lc-rs) | 纯 Rust TLS，含 ECH 支持 | Apache-2.0 / ISC |
| [webpki-roots](https://github.com/rustls/webpki-roots) | 根证书集合 | MPL-2.0 |
| [html5ever](https://github.com/servo/html5ever) / [markup5ever_rcdom](https://github.com/servo/html5ever) | 章节 HTML 解析 | MIT / Apache-2.0 |
| [skrifa](https://github.com/googlefonts/fontations) | 字体解析与度量 | MIT / Apache-2.0 |
| [woff2-patched](https://crates.io/crates/woff2-patched) | WOFF2 字体解码 | MIT / Apache-2.0 |
| [zip](https://github.com/zip-rs/zip) / [roxmltree](https://github.com/RazrFalcon/roxmltree) / [simplecss](https://github.com/RazrFalcon/simplecss) | EPUB 容器、OPF 与 CSS 解析 | MIT / Apache-2.0 |
| [flate2](https://github.com/rust-lang/flate2) + miniz_oxide | gzip / deflate | MIT / Apache-2.0 |
| [serde](https://serde.rs) / [serde_json](https://github.com/serde-rs/json) / [toml](https://github.com/toml-rs/toml) | 序列化与配置 | MIT / Apache-2.0 |
| [jni](https://github.com/jni-rs/jni-rs) | Kotlin ↔ Rust 桥接 | MIT / Apache-2.0 |
| [GitHub Releases API](https://docs.github.com/en/rest/releases) | 更新检查数据源 | 公开数据，按其服务条款使用 |
| [LXGW 字体](https://github.com/lxgw/LxgwWenKai)（`KinNovelSymbols.ttf`） | 界面符号字形 | SIL OFL 1.1，见 `rust/crates/kn-app/data/LICENSE-LXGW` |
| [Noto Emoji](https://github.com/googlefonts/noto-emoji)（`NotoEmoji-subset.ttf`） | Emoji 字形子集 | SIL OFL 1.1，见 `rust/crates/kn-app/data/LICENSE-NotoEmoji` |
| `no_cover.webp` | 缺省封面回退图 | 权利归原权利人，见 `assets/README.md` |

## Android 平台

Android 外壳刻意**不引入任何第三方 Android 依赖**：没有 AndroidX、AppCompat、
Compose 或 Material，只用 `android.app.Activity` 与框架视图。
因此不需要在这里为 Android 生态的库署名——一个都没有用。

## 参与贡献

欢迎提交 issue 与 pull request：
<https://github.com/tusizi-ccc/novelink>。

按照 GPL-3.0-or-later 的要求，分发本项目的修改版本时请同样提供完整源代码。
