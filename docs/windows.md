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
## 第三阶段

双击或右键进入标注，拖矩形或马赛克，文字工具点选后输入，Enter 提交，文字工具再次点击可编辑，移动工具拖动图层，Ctrl+Z 撤销，完成后栅格化。对照使用当前卡片和最近另一张。右键 OCR 使用本机 Windows 语言包。

实际通过：合成图绘制与 Windows OCR 识别 BetterShot、马赛克范围单测、向编辑窗口投递矩形绘制和完成消息、双图对照打开与退出。未完整验证 IME、多步编辑和超大图。
## 0.2.0 本地打包与回归

加入 Direct2D DC 渲染与 GDI 回退、原生浅色自绘菜单、圆角角标和系统投影、Mac 同参数中心旋转。使用 Win32 分层窗口及 DWM，未引入 DirectComposition。复核时新增批量恢复顺序断言触发失败，修正为整批共享起点与帧时间后连续三轮通过。剪贴板打开前后重新核对所有者。单击延迟到系统双击窗口结束，以免标注触发展开。

- 通过 cargo fmt --check、cargo clippy --release --all-targets --locked -- -D warnings、三个 release 单测、release 构建和桌面 --self-test。自测使用合成图和真实窗口消息，要求有桌面、可用的 Ctrl+Shift+Q、英文 OCR 支持和 Direct2D。
- 自测还覆盖菜单弹出取消、Direct2D 卡片渲染、Shell IDataObject 创建、隐藏恢复、游戏模式隐藏。单独使用 --self-test --test-recycle 删除专用合成 PNG，并在系统回收站确认条目。该测试会留下 BetterShot-recycle-smoke.png 回收站条目。
- NSIS 安装包使用 /S /CHECK 在隔离目录安装、运行自测、卸载，退出码全为 0，主程序卸载后不存在。/CHECK 不写开始菜单和卸载注册表项。便携 ZIP 解包运行自测通过。安装版和便携版主程序 SHA-256 与最终构建一致。安装包和主程序未签名，未发 Release。
- 尚未端到端验证系统截图工具归属、跨应用拖收、混合 DPI 真多屏、全屏游戏切换、真实开机启动、LocalSend 设备选择与传输、中文输入法和系统菜单主题组合。普通图片仅做来源过滤单测。未改动真实剪贴板、启动项或向外发送图片。手势和视觉仍需体验验收。
