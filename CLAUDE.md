# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 工作约定

- 规划阶段有任何不懂的一定要先向用户提问；一次只问一个问题，不要抛一长串，并根据前面的回答优化后续问题。
- 按功能小步提交 git commit，经常 commit；提交信息用中文 `feat:` / `chore:` 前缀。
- 写 GPUI / 组件代码前先读 `.claude/skills/gpui-kit/SKILL.md` 和 `references/coding-guides.md`（本地技能目录，被 `.gitignore` 忽略）；涉及界面设计读 `gpui-kit-design-guides`。
- `gpui-kit = "=1.1.0"` 精确锁定，API 是 gpui 0.3 / gpui-component 1.1 的写法。不要照搬旧版 gpui 示例猜 API，签名以 `~/.cargo/registry/src/rsproxy.cn-*/gpui-0.3.0`、`gpui-component-1.1.0` 源码为准（cargo 配置了 rsproxy 镜像）。

## 常用命令

在 Windows Git Bash 下运行：

```sh
cargo check                              # 快速类型检查
cargo build                              # 构建 target/debug/Glass.exe
cargo run                                # 启动应用（需要桌面会话）
cargo test                               # 全部测试（含真的 spawn shell/PTY 的用例）
cargo test terminal::input               # 按模块过滤
cargo test <test_name> -- --nocapture    # 跑单个测试并看输出
cargo clippy --all-targets               # lint
cargo run --features driver              # 带 gpui-kit driver 启动（GPUI_KIT_DRIVER=stdin 可脚本点击/截图）
```

测试都写在各模块的 `#[cfg(test)] mod tests` 里。`terminal::tests` 的用例会真的启动默认 shell 并等待提示符，依赖 Windows 的 ConPTY（约 0.1–1 秒/个）。

发布构建在 `Cargo.toml` 的 `[profile.release]` 里做了瘦身（`opt-level = "s"` + fat LTO + `codegen-units = 1` + `panic = "abort"` + `strip`），`target/release/Glass.exe` 约 11 MiB（默认 profile 约 25 MiB）。改 profile 会触发全量重编（约 5 分钟）。

## 架构

单 crate 二进制（Rust edition 2024）的原生 Windows 终端模拟器：GPUI 视图 + portable-pty（ConPTY）+ vt100 解析器。

数据流：

```text
ConPTY ── 读线程 ──▶ async_channel<Vec<u8>> ──▶ Workspace 的 pump task ──▶ Terminal::process_output
       ──▶ vt100::Parser ──▶ render 时 TerminalFrame::capture ──▶ canvas 绘制
键盘/鼠标 ──▶ encode_key / encode_paste ──▶ Terminal::write / paste ──▶ PTY writer
```

- `src/main.rs`：初始化 gpui-kit，`Theme::sync_system_appearance` 让应用跟随系统明暗；从 `%APPDATA%\Glass\settings.json` 加载 `AppSettings`（清除未安装字体）设为 GPUI Global 并应用语言；打开 1040×680 的 `Workspace` 窗口；`rust_i18n::i18n!("locales", fallback = "en")` 在 crate 根加载 `locales/*.json`；release 下启用 `windows_subsystem = "windows"`。
- `src/shell.rs`：`detect()` 先在 PATH 找 `pwsh.exe`，找不到回退 `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`；`Shell` 带可执行路径和显示名。
- `src/terminal/mod.rs`：`Terminal` 模型，持有 `vt100::Parser<TerminalCallbacks>` 和 `PtySession`。`TerminalCallbacks` 回复 `CSI 6n`（光标位置查询）——ConPTY 收到回复后才继续输出。`resize` 同时改 parser 与 PTY；`scroll_up/scroll_down/scroll_to_bottom` 改 scrollback 偏移；`paste` 走 `encode_paste`。
- `src/terminal/pty.rs`：`PtySession`。读线程把输出送入 channel；另有 waiter 线程阻塞在 `child.wait()` 并通过 `exit` channel 通知退出；`Drop` 时 kill 子进程。
- `src/terminal/render.rs`：每帧 `TerminalFrame::capture` 把可见网格快照成 `RowFrame { backgrounds, segments }` + cursor（`canvas` 的 paint 回调是 `FnOnce`，只能捕获快照）。同样式连续窄字符合并为一个 `TextSegment`；宽字符（CJK）单独成段、按 `col * cell_width` 绝对定位；背景只在非默认背景或选区时绘制。`GridMetrics` 负责字体（默认 Cascadia Mono → Consolas）、字号（默认 14px，来自设置）、行高（默认 1.35×，来自设置）、`cell_width`、padding（`rems(0.5)`）和 `grid_size`；光标形状由设置决定（`CursorShape`，默认方块，可选下划线/竖线）。`Selection` 是按阅读顺序的半开区间（含 start、不含 end），与 vt100 `contents_between` 一致。
- `src/terminal/input.rs`：纯函数 `encode_key`（普通字符、控制字符、Alt 前缀、xterm 修饰参数、应用光标模式 SS3 方向键等）和 `encode_paste`（换行统一成 `\r`，bracketed paste 包裹）。加按键映射改这里并补单测。
- `src/terminal/palette.rs`：终端配色（数据色，不走应用主题）：Campbell、One Half Light、Dracula、Solarized Dark、Solarized Light；`for_settings(scheme, ThemeMode)` 按设置选主题（默认跟随应用明暗），`resolve` 处理 16 色、256 色、RGB。
- `src/i18n/mod.rs` + `locales/en.json`、`locales/zh-CN.json`：rust-i18n 多语言，界面用 `t!("key")`；系统语言用 `GetUserDefaultUILanguage` 判断（中文 → `zh-CN`，否则 `en`）；`apply_locale` 同时设置 rust-i18n 与 gpui-component 内置文案的 locale。
- `src/settings/model.rs`：`AppSettings`（字体、字号 8–36px、行高 1.0–2.0×、光标样式、光标闪烁、配色主题、语言）作为 Global；默认值保持 0.0.1 外观（14px、1.35×、方块光标、闪烁开、跟随系统）。配置存 `%APPDATA%\Glass\settings.json`，缺失/损坏回退默认；`update_settings` 统一做规范化 → 应用语言 → 保存 → `set_global` → `refresh_windows`。
- `src/settings/fonts.rs`：字体列表排序——当前首选字体、常见等宽字体、名字含 `mono`（不区分大小写）的字体置顶，其余按字母序。
- `src/settings/view.rs`：独立设置窗口（`gpui_kit::open_window`），基于 gpui-component 的 `Settings`/`SettingPage`/`SettingGroup`/`SettingField`，字体选择用可搜索 `Combobox`。
- `src/workspace.rs`：根视图与交互控制中心：标题栏 + 单标签 + 右侧齿轮按钮（打开/激活单实例设置窗口）；终端区域 div（`track_focus`、`key_context("Terminal")`、`on_key_down / on_scroll / on_mouse_*`）里放 `canvas`；维护几何、选区、拖选锚点、滚动余量、光标闪烁相位。`sync_terminal_size` 在 render 时按 `window.viewport_size() - TITLE_BAR_HEIGHT` 计算行列并调用 `Terminal::resize`。主窗口关闭时 `app.quit()`，连带关闭设置窗口。

## 容易踩的坑 / 不变量

- **配色默认跟随系统明暗**（用户已确认），也可在设置里固定为某套主题。所有浅色方案（One Half Light、Solarized Light）都把 ANSI white / bright white 压暗：PowerShell 5.1 的 PSReadLine 用 ANSI 7 显示键入的命令参数，白色在浅色背景上不可见。不要改回白色。
- **设置实时生效**：改设置必须走 `update_settings`（写磁盘、更新 Global、刷新窗口）；字号/行高变化会在下次 render 触发 `sync_terminal_size` 重新 resize PTY。保存失败不打断界面。
- **文案必须双语**：新增界面文案同时加进 `locales/en.json` 与 `locales/zh-CN.json`，代码用 `t!("key")`；`rust_i18n::i18n!` 只在 crate 根（`main.rs`）调用一次。
- **ConPTY 握手**：无论如何不能丢掉对 `CSI 6n` 的回复，否则 shell 输出会卡住。
- **shell 退出检测**：不要靠输出 channel 关闭判断——ConPTY 在 shell 退出后不会关闭输出管道；必须保留 `child.wait()` waiter 线程 + `exit` channel（`Workspace::watch_shell_exit` 收到后延迟 150ms 再关窗，让最后输出渲染完）。
- **IME/中文输入未实现**：没有实现 GPUI 的 `EntityInputHandler`，所以 `WM_CHAR` 文本会被丢弃，输入只靠 `on_key_down` 的 `Keystroke`（ASCII 与键盘布局直接产生的字符）。需要中文输入时要接入输入法处理。
- **键盘拦截顺序**：`on_key_down` 先处理复制/粘贴快捷键，再 `encode_key`；`Ctrl+C` 仅在存在选区时复制，否则继续发送 `0x03` 中断。
- **选区**在滚动、resize、输入、复制后清空；回看历史时隐藏光标；鼠标位置到行列的换算在 `Workspace::cell_at`，依赖 `geometry` 和终端区从 `TITLE_BAR_HEIGHT` 开始（改布局时同步改 `sync_terminal_size`）。
- **标题栏里的可点击控件要 `occlude()`**：gpui-component `TitleBar` 的 `bar` 区域带 `WindowControlArea::Drag`，Windows 上 `WM_NCHITTEST` 会把它判成 `HTCAPTION`，按下变成标题栏拖动、释放被系统吞掉，`on_click` 不会触发（driver 模拟点击不经过系统命中测试，所以测不出来）。放在标题栏里的交互控件必须包一层 `div().occlude()` 让系统命中测试回落到客户区。
- `sync_terminal_size` 在 `render` 里调用是幂等的：`Terminal::resize` 尺寸没变返回 `false`，不会反复惊动 PTY。
- 依赖：`gpui-kit = "=1.1.0"`、`portable-pty 0.9`、`vt100 0.18`、`async-channel 2`、`anyhow 1`、`rust-i18n 4.2`、`serde`/`serde_json`、`windows-sys`（Win32_Globalization）；`driver` feature 仅供界面调试。

## Commit
请按照功能，经常提交commit，便于回退