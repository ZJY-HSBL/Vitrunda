# 液态玻璃渲染

[Renderer](../src/platform/render/mod.rs) 管理设备与回退路径。[Pipeline](../src/platform/render/gpu.rs) 接收纹理和几何数据，执行 Direct3D 11 计算着色器。输出按行读回内存位图，由 Win32 的 UpdateLayeredWindow 合成。当前版本会产生一次 GPU 到 CPU 的帧拷贝。

## 输入与输出

| 资源 | 内容 | 生命周期 |
| --- | --- | --- |
| t0 | 主屏工作区背景，包括下层可见窗口 | 展开前初始化，实时模式在展开后更新同一纹理 |
| t1 | 图标与文字，采用预乘 Alpha | 图标或排列变化时重绘 |
| t2 | 每个 4 × 4 像素块对应的底座中心，零值表示空白 | 随图标层更新 |
| b0 | 分辨率、光标、进度、缩放、强度和对齐填充 | 每帧，合计 32 字节 |
| u0 | 打包成 32 位整数的预乘 BGRA | 交给窗口合成 |

[liquid.hlsl](../src/platform/render/liquid.hlsl) 以 16 × 16 线程组运行。修改参数布局时同时检查 Rust 的 `Parameters` 和 HLSL 的 `Frame`。修改底座大小时同步检查 [tiles.rs](../src/platform/render/tiles.rs) 的查找半径和 [layout.rs](../src/layout.rs) 的命中区域。

## 材质与动画

- `expandSheet` 固定右上角，用带波动的圆角距离场决定可见范围。距离梯度控制边缘折射方向。
- `refractTile` 在底座边缘偏移背景采样位置。红蓝通道的轻微错位表现色散。
- `shadeTile` 根据鼠标位置计算高光和光泽。图标和文件名在最后一步合成，保持清晰。
- `progress` 为 0 时输出完全透明，为 1 时，玻璃底座外只保留图标、文字与透明命中层，下方的动态壁纸可以直接透出。底座内部从 t0 采样折射颜色。失去 GPU 能力时改用 GDI 裁剪，不影响双击与独立布局。

## 实时背景

[LiveBackdrop](../src/platform/render/live.rs) 只在工作区完全展开且启用实时折射时运行。初始的展开动画使用显示窗口前采样的背景。收起动画复用最近一帧。

1. Windows 10 版本 2004 起支持 [WDA_EXCLUDEFROMCAPTURE](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity)。启用后检查标记并等待 DWM 完成合成，避免把玻璃和图标重复采进背景。旧版 Windows、标记设置失败或标记失效时使用静态折射。
2. 窗口计时器以 33 毫秒为目标间隔。优先使用匹配显示器的 DXGI Desktop Duplication，零等待获取新帧，跳过超时和仅光标变化的帧。通过 `CopySubresourceRegion` 直接更新 t0 的工作区图像。所有成功取得的帧都要释放。
3. 设备和输出不匹配、显示器旋转或复制会话中断时，改用可复用的 GDI 位图，每次读取间隔至少 50 毫秒。GDI 读取失败则停止实时更新。刷新背景不会重新枚举 Shell 或重建 t1 和 t2。
4. 关闭实时折射或开始收起时，释放复制会话并解除窗口排除。开启时部分截图和录屏工具也会跳过玻璃窗口。右键热区可即时切换，选择保存在 `live_refraction` 中。

[交互测试](../src/platform/render/live/tests.rs) 在绿色前景窗口下交替显示红色和蓝色，检查着色器的底座中心像素。释放采样资源后重新验证普通截图能读到绿色前景。测试不会保存屏幕画面。

## 复现渲染预览

预览使用合成条纹背景和当前桌面的真实图标及名称。默认不输出文件。以下命令会将两帧位图写入构建目录，分享前请检查文件名是否适合公开。

```powershell
$env:VITRUNDA_PREVIEW_DIR = (Resolve-Path target).Path
cargo test --locked --release --bin vitrunda glass_frames -- --ignored
Remove-Item Env:VITRUNDA_PREVIEW_DIR
```

检查 `target/opening.bmp` 的折射边缘及 `target/open.bmp` 的底座和标签。这个测试还会对比两个光标位置的像素输出。测试会逐像素比对底座范围外的图标层，检查完全展开后是否混入静态背景。它不会导出真实屏幕画面。
