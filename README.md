<p align="center">
  <img src="docs/branding/logo.png" alt="Vitrunda logo" width="230">
</p>

# Vitrunda

Vitrunda hides a desktop workspace behind a Windows hot corner. Click the upper-right corner to open it; click again or press Esc to hide it.

Windows 隐藏式桌面工具。点击屏幕右上角展开工作区，再次点击或按 Esc 收起。

## Download · 下载

The current public build is **v0.2.0-preview.1** and is published as a GitHub Pre-release.

当前公开构建版本为 **v0.2.0-preview.1**，以 GitHub Pre-release 形式发布。

- [Vitrunda.exe](https://github.com/ZJY-HSBL/Vitrunda/releases/download/v0.2.0-preview.1/Vitrunda.exe)
- [Vitrunda-windows-x64.zip](https://github.com/ZJY-HSBL/Vitrunda/releases/download/v0.2.0-preview.1/Vitrunda-windows-x64.zip)
- [SHA256SUMS.txt](https://github.com/ZJY-HSBL/Vitrunda/releases/download/v0.2.0-preview.1/SHA256SUMS.txt)
- [All Releases](https://github.com/ZJY-HSBL/Vitrunda/releases)

## Quick start · 快速使用

Launch Vitrunda to hide native desktop icons. Click the top-right corner to reveal the workspace. Right-click the corner and choose the last menu item to exit and restore Windows icons.

[本次更新](docs/releases/v0.2.0-preview.1.md) 支持 Windows 10 / 11 x64 的主屏工作区。请先退出旧版，再运行新的 Vitrunda.exe。

| 操作 | 效果 |
| --- | --- |
| 启动 | 原生桌面图标暂时隐藏，保留壁纸和任务栏 |
| 单击屏幕右上角 | 展开或收起玻璃层 |
| 按 Esc | 收起玻璃层，程序继续运行 |
| 双击或右键图标 | 打开真实项目或调用系统菜单，文件操作会影响原文件 |
| 拖动图标 | 松开后保存到 `%LOCALAPPDATA%\Vitrunda\layout.json`，不写入 Windows 桌面坐标 |
| 右键空白处或右上角 | 刷新、恢复原始排列，或退出并恢复桌面 |

玻璃层在展开前读取一次主屏工作区画面，包含当时可见的窗口。背景样本只保留在本机内存中，收起后释放。完全展开后，底座之间的区域直接透出动态壁纸或下层窗口。底座内部的折射在下次展开时更新。GPU 不可用时自动切换到透明图标和窗口裁剪动画。

开发说明见 [模块与生命周期](docs/ARCHITECTURE.md) 和 [液态玻璃渲染](docs/LIQUID_RENDERER.md)。

## Why native Windows · 为什么使用原生 Windows 技术

Vitrunda is designed as a resident desktop utility, so idle cost matters more than framework convenience.

Vitrunda 需要长期常驻，因此优先考虑待机资源占用，而不是开发框架的便利性。

- Rust main process / Rust 主程序
- Win32 windowing / Win32 窗口与热区
- DWM composition / DWM 合成
- No Electron / 不使用 Electron
- No Chromium / 不内置 Chromium
- No Python runtime / 不依赖 Python Runtime
- No local web server / 不启动本地 Web 服务
- Event-driven idle state / 待机采用事件驱动，不后台轮询

## Configuration · 配置

On first launch Vitrunda creates the configuration file.

首次启动会创建以下配置文件。

```text
%LOCALAPPDATA%\Vitrunda\config.json
```

Default settings

```json
{
  "hot_corner_size": 14,
  "animation_ms": 420,
  "glass_alpha": 214,
  "autostart": false,
  "close_on_escape": true
}
```

`glass_alpha` 调整玻璃底座和动画背景的混合强度，默认值为 214。图标和文字单独合成。修改配置后重启程序生效。

Set `autostart` to `true` and launch Vitrunda once to register it under the current Windows user.

将 `autostart` 修改为 `true` 并启动一次 Vitrunda，即可写入当前 Windows 用户的开机启动项。

## Build · 构建

Build environment

- Windows 10/11
- Rust stable

```powershell
cargo build --locked --release
```

Release executable

```text
target\release\vitrunda.exe
```

## License

MIT
