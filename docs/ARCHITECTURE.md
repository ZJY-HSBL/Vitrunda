# Vitrunda 模块与生命周期

从 [main.rs](../src/main.rs) 进入。普通启动调用 `platform::run`，恢复进程使用 `--restore-desktop` 进入 `platform::watch`。所有窗口、Shell 对象和绘图资源都由创建它们的线程持有。

## 代码导航

| 希望修改的行为 | 入口 | 边界 |
| --- | --- | --- |
| 动画节奏和中途反向 | [animation.rs](../src/animation.rs) | 调用方传入时间，返回 0 到 1 的进度 |
| 点击范围、拖动和布局文件 | [layout.rs](../src/layout.rs) | 物理像素坐标与 JSON，不依赖 Win32 |
| 热区、鼠标、菜单和生命周期 | [window](../src/platform/window/mod.rs) | 把窗口消息转换成操作，协调桌面和渲染 |
| 枚举项目、双击和右键菜单 | [desktop](../src/platform/desktop/mod.rs) | Shell 读取原始位置，叠加本地布局 |
| 原生图标的隐藏和恢复 | [guard.rs](../src/platform/desktop/guard.rs) | 只切换列表的可见性 |
| 图标、高光和折射 | [render](../src/platform/render/mod.rs) | 接收图标和位置，生成窗口像素 |
| 实时背景 | [live.rs](../src/platform/render/live.rs) | 管理窗口采样排除和背景纹理，独立于桌面项目与布局 |
| 设置与开机启动 | [config.rs](../src/config.rs) 和 [autostart.rs](../src/platform/autostart.rs) | 配置文件与当前用户的启动项 |

## 一次展开如何完成

1. 启动时先验证 Shell 和布局，创建热区。若原生图标可见，主程序和守护进程核对同一个图标窗口句柄，再隐藏它。若用户已经隐藏图标，退出时尊重原状。
2. `App` 在主线程等候窗口消息和守护进程退出信号。Win32 窗口回调可能在 COM 调用中重入，因此回调只处理原生窗口事务，排队的输入和计时器交由消息循环处理。
3. 展开时创建 `Workspace`。读取桌面，应用独立坐标，生成图标层，在窗口显示前采样背景。动画期间每帧只传入进度和光标位置。中途反向时复用同一份背景。
4. 完全展开且启用实时折射时，`App` 启动背景更新计时器。`LiveBackdrop` 持有窗口采样排除状态和采样资源。有新背景才重新绘制，鼠标高光也可以独立触发绘制。
5. 松开拖动的图标后，先把独立布局写入同目录临时文件，再替换旧文件。刷新图标不会重复采样屏幕。
6. 开始收起或关闭实时折射时停止计时器，释放采样资源并解除窗口排除。收起后销毁 `Workspace` 及其背景、图标层和帧纹理。设备与着色器可以在下次展开时复用。隐藏时不轮询屏幕。
7. 退出时管道关闭，恢复进程检查窗口身份后显示原生图标。主进程意外结束时，管道也会关闭。若两个进程被同时强制终止，就无法依靠这条恢复路径。

## 验证

常规检查不会操作桌面。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

下面的测试需要交互式 Windows 会话、Direct3D 11、默认开启的实时折射和 Esc 设置，以及可见的原生桌面图标。先退出已有的 Vitrunda 实例。第一条只在内存中绘图。第二条在两个小窗口中验证动态折射和截图恢复。第三条会暂时隐藏真实图标，检查热区、窗口采样状态和重复展开，并对比正常退出和强制结束主进程前后的图标坐标。

```powershell
cargo test --locked --release --bin vitrunda glass_frames -- --ignored
cargo test --locked --release --bin vitrunda live_refraction -- --ignored --nocapture
cargo test --locked --release --test workspace restore_layout -- --ignored --nocapture
```
