# Glass

一个原生的 Windows 终端模拟器。

key words: gpui-kit

## 命令行

- `glass`：启动应用
- `glass update`：更新到最新正式版 release（附件 zip 内含 `glass.exe`）
- `glass --version`：显示版本号

## 发布

- nightly：GitHub Action 每天构建 `nightly-<commit hash>` pre-release（commit 与上一次相同则跳过）
- 正式版：手动创建非 pre-release 的 GitHub Release，tag 用 semver（如 `0.0.3`），上传内含 `glass.exe` 的 zip 附件；`glass update` 只更新到这类正式版
