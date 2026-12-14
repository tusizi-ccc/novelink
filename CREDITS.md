# 致谢

Novelink 不是从零开始的项目。它的渲染、排版、EPUB 解析、网络与业务逻辑都来自
**Kindlia**，Android 原生外壳则是在 Kindlia 的 Android 移植版基础上改名的。
没有这些前人的工作，就没有这个仓库。

## Novelink 贡献者

- [**tusizi-ccc**](https://github.com/tusizi-ccc) 负责项目维护、产品方向和版本发布，提出保留 Android 系统状态栏、移除 Kindle 专属设置等需求，并在实际阅读中发现了文字对齐与控件高度问题。

### AI 辅助开发

- **DeepSeek** 参与 Android 移植与 Novelink 初版开发。这一阶段的工作包括将 Kindlia 的 Rust 阅读核心接入 Android、应用更名和接入 GitHub 更新检查。
- **OpenAI Codex** 参与 Android 系统交互和设置精简，修复按钮、输入框和书名标签的对齐问题，以及收起键盘后列表页数异常的问题。还协助修复网关兼容性和更新检查，在文石 Poke3 与 Motorola Edge 70 上运行测试，整理文档并发布 beta0.0.2。

这里按开发阶段记录 AI 工具参与的工作。Kindlia 和 KinNovel 的原始实现归上游作者，具体来源见下文。

## 上游项目

### Kindlia

- 项目：[mmnnwjw/Kindlia](https://github.com/mmnnwjw/Kindlia)
- 作者：**mmnnwjw**
- 许可：GPL-3.0-or-later
- [Kindlia](https://github.com/mmnnwjw/Kindlia) 是为 Kindle 开发的 Novelia 阅读客户端，底层复用了同一作者的 [KinNovel](https://github.com/mmnnwjw/KinNovel)。Novelink 从本地 Android 移植版继续开发，保留了上游的 Rust 排版、渲染、EPUB、网络和阅读功能。Android 移植版提供 Kotlin 外壳及 JNI 接口。

**特别感谢 mmnnwjw 选择以 GPL-3.0-or-later 发布 Kindlia。** 正是这个许可让本项目
可以合法地 fork、改名并继续分发。按 GPL 的要求，本项目同样以 GPL-3.0-or-later
发布，完整许可文本见仓库根目录的 [`LICENSE`](LICENSE)。

### Novelia

- 站点：<https://novelia.cc>
- 关系：Kindlia / Novelink 都是 **Novelia（轻小说机翻机器人）的第三方客户端**，
  不是官方应用。翻译、文库与账号服务均由 Novelia 提供；本项目只负责阅读界面与本地缓存。

## 第三方组件与素材

Rust 依赖的版本、项目地址及其声明的许可见 [Android 构建依赖清单](docs/RUST-CREDITS.md)。感谢各项目的贡献者。应用通过 [GitHub Releases API](https://docs.github.com/en/rest/releases) 获取公开版本信息。

| 素材 | 用途 | 来源和许可 |
| --- | --- | --- |
| [LXGW Neo XiHei Screen](https://github.com/lxgw/LxgwNeoXiZhi-Screen) 的子集 `KinNovelSymbols.ttf` | 界面符号 | [IPA Font License Agreement v1.0](rust/crates/kn-app/data/LICENSE-LXGW) |
| [Noto Emoji](https://github.com/googlefonts/noto-emoji)（`NotoEmoji-subset.ttf`） | Emoji 字形子集 | [SIL OFL 1.1](rust/crates/kn-app/data/LICENSE-NotoEmoji) |
| `no_cover.webp` | 缺省封面回退图 | 权利归原权利人，见 [素材说明](assets/README.md) |

## Android 平台

Android 外壳刻意**不引入任何第三方 Android 依赖**：没有 AndroidX、AppCompat、
Compose 或 Material，只用 `android.app.Activity` 与框架视图。
因此不需要在这里为 Android 生态的库署名——一个都没有用。

## 参与贡献

欢迎提交 issue 与 pull request：
<https://github.com/tusizi-ccc/novelink>。

按照 GPL-3.0-or-later 的要求，分发本项目的修改版本时请同样提供完整源代码。
