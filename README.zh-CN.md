# RustMote · 无线遥控麦

适用于 Windows x64 的 Chromecast Remote 桌面工具。用遥控器语音键触发输入法，音频通过 VB-CABLE 转交给微信输入法等应用。Rust 原生程序，不需要 Python、浏览器、Frida 或 WSL。应用界面为简体中文。

## 使用

1. 在 Windows 蓝牙设置中配对 Chromecast Remote。安装 [VB-CABLE](https://vb-audio.com/Cable/) 并按驱动要求重启。将 CABLE Input 播放端设置为双声道 48 kHz。输入法的录音设备选 CABLE Output。建议先用实体键确认输入法快捷键。
2. 完全退出旧的遥控器程序。旧版仅停止服务可能还占着蓝牙，出现 GATT 状态 3 时检查后台进程，避免两个客户端共用遥控器。
3. 普通权限运行 RustMote.exe。首页选择设备或在「连接诊断」选已配对设备，点「连接遥控器」。连接后显示电量（读取成功时）和实时电平。
4. 「语音与音频」设置与输入法相同的按键。默认 CTRL + LWIN 为按住说话，右 Ctrl 用 RCTRL，反斜杠用 BACKSLASH。点按模式每次按下只发一组按下/松开，不自动发第二次。仅音频模式不发语音快捷键。修改后点「保存并重连」。
5. 点击目标编辑框，按住遥控器语音键说话再松开。遇到管理员窗口无法触发时，优先把目标应用完全退出后普通启动。或打开「听写中转」，在本窗口识别，确认后点「复制并收起」，回到目标框按 Ctrl + V。操作会覆盖剪贴板，但不会自动发送消息。Windows 接受模拟键不代表输入法已识别。
6. 关闭或最小化后驻留通知区，双击图标或再次启动恢复，右键退出。「打开后自动连接」只在运行程序时生效；开机启动可在 shell:startup 放置指向 RustMote.exe 的快捷方式，参数 --tray。只保留一个客户端的自启。

## 兼容和限制

- 目标硬件为 Chromecast Remote（Google 18D1:9450），配对的公共 BLE 地址、ATVV 1.0、128 字节 ADPCM 帧、16 kHz 单声道输入，软件上采样为 48 kHz 双声道。其他协议尚未验证。软件本身不做语音识别。
- 普通按键映射为实验性。使用 WinRT HID 和 Windows Raw Input，选择首先收到受支持按键的通道。仅接收匹配设备的 consumer control 报告。不抑制原始按键；例如映射音量键仍可能调系统音量。留空不额外发键。不同遥控器和驱动可能不提供全部按键。
- 语音键按住最长 90 秒，超过约 1.5 秒没有音频时主动释放。普通按键映射最多按住 5 秒。断开后自动重试。没有麦克风直通、内置识别服务、自动更新或驱动安装程序。
- 仅在本机保存设置至 %LOCALAPPDATA%/RustMote/config.json（含蓝牙地址，不要上传）。--diagnostics 可选写入最近一次状态至同目录 status.log，不保存录音、听写内容或其他窗口标题。启动及连接时仅探测本机 127.0.0.1:8787 以避免旧客户端冲突。输入法和剪贴板服务有各自的隐私策略。

## 构建和回退

使用当前稳定版 Rust x64 Windows 工具链，执行 cargo build --release --locked。测试：cargo test --release --locked。打包：PowerShell 执行 ./package.ps1。程序未签名，虚拟音频驱动不包含在内。回退时先从托盘退出 RustMote，取消其自启，再启动旧版，勿同时运行。

参考 [VibeMote](https://github.com/Tilkmilk/vibe-mote) 的协议和解码逻辑，保留其 MIT 声明。仅供独立项目使用，非 Google 官方产品。
