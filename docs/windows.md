# BetterShot Windows 11 · Justin Zhou

基线 main 0871930。仅在 windows-dev 的 Windows/ 和 docs/ 开发，Mac 路径、脚本和发布保持原样。

1. 常驻托盘、主动框选与系统截图归属识别、卡片堆叠、文件拖放、保存、撤回关闭、回收站。
2. 预览、角落布局、悬停与键盘选项、全屏和游戏策略、钉图。
3. 编辑、识别、对照和显式选择设备的局域网传输。
4. 本机便携包、安装包和验收记录。禁止自动发布。

## 规范

Rust + windows-rs。屏幕捕获使用虚拟桌面物理像素，常驻缩略图不激活窗口。普通复制图片不得自动入库。缓存与输出分离，保存失败保留原图，不永久删除。测试使用隔离目录，禁止提交截图、机器路径和构建产物。

Mac 对照见 Sources/main.swift 和 ScreenshotTransitions.swift。堆叠展开 320 ms，悬停周期 800 ms，删除 450 ms 原位缩至 4% 并从 62% 起淡出，隐藏 1700 ms，恢复 460 ms。
## 0.1.0 验收

Windows 11 26H2 build 26300，Rust GNU x64，LLVM-MinGW windres。构建命令 cargo build --release --locked。先 cargo test --release，再运行 target/release/BetterShot.exe --self-test，检查退出码 0。自测短暂显示选择层，桌面像素仅驻内存，合成图写入临时目录。

已过：来源和裁切单测，注册托盘、热键及剪贴板监听，真实虚拟屏幕抓取和模拟窗口鼠标消息裁切 100×60，合成双卡片展示、焦点不变、展开、关闭落盘、恢复及拒绝覆盖。代码复查后改用 IFileOperation 的回收标志，修正按消息坐标取框选范围。

待手验：Win+Shift+S 各版本剪贴板来源（只接受识别到截图进程的位图）、外部拖放、真实回收站、混合 DPI、视觉一致性。第一版以 GDI、分层窗口和 DWM 实现，系统原生菜单跟随主题。默认 Ctrl+Shift+S，托盘左键设置，右键框选。默认 Pictures/BetterShot。折叠堆叠短拖移角，长按后拖文件。
## 第二阶段

加入角落移动、长按预览、悬停横向轻摇、Alt 切换 LocalSend 入口、悬停展开与延时收起、双 Ctrl、全屏检测、游戏模式、登录启动和托盘收放过渡。手动展开与自动状态分离。启动开关只在用户选择时写入当前用户 Run。LocalSend 使用已安装客户端选择设备。未向任何设备发图，未更改测试机启动设置。

cargo clippy --release 和桌面自测通过。自测仅覆盖第一阶段路径，新增交互待人工验收。钉图使用独立窗口，Ctrl 滚轮调透明度。
