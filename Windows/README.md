# BetterShot 0.2.5 · Windows 11 x64 预览版

Justin Zhou

启动 BetterShot.exe 后查看系统托盘（可能在折叠区）。左键打开菜单，右键框选。默认 Ctrl + Shift + S，冲突时用托盘切到 A、Q 或 X。Esc 取消。系统 Win + Shift + S 始终保留，仅当剪贴板所有者为可识别的截图进程并提供位图时接入。

- 默认保存在用户的 Pictures/BetterShot。托盘左键可更改并打开保存目录。仍在悬浮窗中的截图可通过“打开待保存截图目录”查看。单击 ×、向所在侧外滑、关闭全部或退出时保存。同次运行内可从最近一次关闭开始逐批恢复。右键删除使用回收站，删除恢复出的副本不会影响已保存原图。
- 默认沿边缘排开，单击缩略图收起，单击小堆叠展开。向外快速滑动 45 个逻辑像素后松手保存，拖回取消。堆叠上滚轮翻图，角标显示当前页和总数。右键操作当前图。折叠堆叠短拖可换角，长按后向内拖出最新文件。长按预览，双击标注。选文字工具再次点击文字可修改，移动工具拖动，Ctrl + Z 撤销。点完成后导出扁平 PNG，同一次运行中重开卡片仍可编辑图层。颜色圆点选择八种颜色，旁边的黑点选择 2、4 或 8 像素线宽。
- 右键 OCR 会将结果复制到剪贴板。双图对照左侧固定当前图，底栏或左右键切换右图。T 联动开关，Tab 切换操作侧，滚轮缩放，拖动平移，0 复位，Esc 返回。钉图后可自由拖动，Ctrl + 滚轮调整透明度。
- 悬停按 Alt 切换 LocalSend 入口，再按取消，点击后交给本机 LocalSend 客户端，在客户端选设备发送。请先安装 LocalSend。
- 全屏应用在前台时隐藏卡片。游戏模式暂停捕获与显示。登录启动、自动复制、双 Ctrl、悬停展开均为可选项。
- 便携包解压即用。配置和待保存图片写入 %LOCALAPPDATA%\BetterShot，异常退出可在那里查找待保存 PNG。切换版本或卸载前请先从托盘退出。卸载保留个人图片及偏好。

## 构建

使用 Rust stable x86_64-pc-windows-gnu、MinGW-w64（含 windres）、NSIS 3。运行 cargo build --locked --release 和 makensis setup.nsi。输出位于 target/release/BetterShot.exe 和 target/BetterShot-Setup.exe。测试与已知限制见 ../docs/windows.md。
