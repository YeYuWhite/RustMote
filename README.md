# RustMote · 遥控器语音输入与按键映射

把 Google Chromecast 语音遥控器接到 Windows 电脑上，按住麦克风键说话，松开后让输入法把文字填到光标处。RustMote 负责传声音和按键，**识别文字的是输入法**。程序可直接运行，虚拟音频驱动 VB-CABLE 需要单独安装。

## 1. 下载与准备

- Windows x64、有蓝牙低功耗（BLE）的电脑，装好电池的 Chromecast Voice Remote，以及支持语音输入的输入法。目标型号为 Google `18D1:9450`、ATVV 1.0、128 字节音频包。其他型号不保证兼容。
- **[直接下载 RustMote.exe](https://github.com/YeYuWhite/RustMote/releases/latest/download/RustMote.exe)**，或下载[含说明书与许可的便携 ZIP](https://github.com/YeYuWhite/RustMote/releases/latest/download/RustMote-windows-x64.zip)。普通用户无需编译，无需下载源码。
- 将 EXE 保存到长期保留的文件夹，例如 `D:\Apps\RustMote`。使用 ZIP 时先解压。程序未签名，仅使用可信来源；可用 PowerShell 的 `Get-FileHash .\RustMote.exe` 核对发布者提供的 SHA-256。
- 如果装过 VibeMote，先从其托盘退出并关闭旧版自启动。两个客户端不要同时连接同一只遥控器。已经配过蓝牙、装过 VB-CABLE 的用户不必重复安装。

## 2. 配对遥控器

1. Windows 11：**设置 → 蓝牙和设备 → 添加设备 → 蓝牙**。Windows 10：设置 → 设备 → 蓝牙和其他设备 → 添加蓝牙或其他设备。
2. 同时按住遥控器的 **返回 + 主页**，直到指示灯闪烁。若电视不断连回遥控器，先断开电视端连接。
3. 在 Windows 列表中选择新出现的遥控器，常见名称是 Chromecast Remote。确认显示已配对。此处配对成功不代表 Windows 已有麦克风设备。

## 3. 安装虚拟麦克风

从 [VB-Audio 官方网站](https://vb-audio.com/Cable/) 下载 Windows 版 **VB-CABLE**，解压后以管理员身份运行 `VBCABLE_Setup_x64.exe`，点击「安装驱动」（Install Driver），按提示重启。**只有驱动安装需要管理员权限**。驱动不随便携包分发。

按 `Win + R`，输入 `mmsys.cpl` 回车。两个名称容易选反：

| 在哪里 | 设备 | 要做什么 |
| --- | --- | --- |
| 播放 | CABLE Input | 属性 → 高级 → 选择双声道、48000 Hz。RustMote 自动把声音送到这里。 |
| 录制 | CABLE Output | 保持启用，在输入法里选它作为麦克风。 |

**不要把 CABLE Input 设为默认扬声器**，电脑仍用原来的耳机或音箱。输入法不能单独选麦克风时，可在「录制」里把 CABLE Output 设为默认输入设备，然后重启输入法。这样也会影响会议软件，开会时请切回实体麦克风。检查 Windows 隐私设置已允许桌面应用使用麦克风。

### 在软件里检查声音

在「语音与音频 → 音频设备」保留「自动 · VB-CABLE」。安装驱动后点「刷新」。选择其他兼容的双声道 48 kHz 输出会改变声音去向，选扬声器会直接播放说话声；请保存并应用。没有自动回退到扬声器。

输入法跟随系统时可点「设为系统默认麦克风」，切换前会备份默认录音设备。只有实际切换并保存过备份后才能「恢复原麦克风」。不改变输入法内部指定的设备。若系统接口不可用，请用上面的声音控制面板手动设置。切换不是自动的，退出程序也不会自动恢复。

连接遥控器，点「麦克风测试」，按住语音键说话。电平取自 CABLE Output，不保存录音，15 秒后或切出窗口时停止。语音快捷键可能使输入法抢焦点，测试时可暂时选择「仅音频」并保存并应用，测试完再取消。

## 4. 第一次听写（以微信输入法为例）

1. 在输入法设置里找到语音输入，确认按住说话的快捷键。先用实体键盘在记事本中测试能否弹出语音面板。示例用左 Ctrl + 左 Windows 键，实际以你的设置为准。
2. 普通权限运行 `RustMote.exe`。若设备不对，进入「设备与诊断」选已配对的遥控器。进入「语音与音频」选择「按住说话」，在输入框填入实际快捷键，例如 `CTRL + LWIN`。不要勾选「仅音频」。
3. 点「保存设置」，回「概览」点「连接遥控器」。已经连接时按「保存并应用」。如遥控器睡眠，按一次方向键唤醒。
4. 在记事本里点出光标，按住遥控器麦克风键说“一二三”，松开。成功时能看到电平变化，输入法完成识别后出现文字。

「点按一次」只发送一次按下和松开，不再代发第二次。「仅音频」只传声音，不替你按快捷键。语音连续按住最长约 90 秒。

## 5. 自定义按键

首次运行默认启用「桌面预设」：上下按住滚动，左右按住发送方向键，确认单击回车，主页按住切换窗口（启用浏览器主页键拦截）。其他键留空。升级不会修改旧配置。点「桌面预设」只补全这些键的空白项，不覆盖已有绑定，保存后生效。

在「按键映射」启用映射。点击行内的「单击 / 按住」切换方式，在空白栏直接填写快捷键，也可点「捕获」后按键、滚动滚轮或点击鼠标。Esc 取消，切出窗口会结束捕获。系统优先处理的组合键请手填，最后**保存并应用**。

| 遥控器 | 方式 | 操作示例 |
| --- | --- | --- |
| 上、下 | 按住 | 分别点捕获再向上、向下滚轮，按住连续滚动 |
| 左、右 | 单击 | `LEFT`、`RIGHT` |
| 确认 | 单击 | `ENTER` 或捕获鼠标左键 |
| 主页 | 按住 | `ALT + TAB`，按住主页时点左右选窗口，松开确认；需要遥控器能同时上报方向键 |

留空表示不额外发键。单击是按一次即释放，按住是随遥控器松开才释放，并非给一个键设置两组长短按动作。普通映射有约 5 秒防卡键超时。绿色键名表示收到过该键。支持左右 Ctrl、Alt、Shift、Win，例如 `RCTRL`、`RALT`、`WIN + BACKSLASH`。

主页仍弹浏览器、音量仍变化时，在「设备与诊断」勾选对应拦截项并保存。拦截只对已映射且成功注册的专用键生效，连接期间也会影响其他键盘上的对应专用键，不影响普通 Home 键。断开或清除映射并应用后释放。其他键仍可能触发原动作。

**信号源键**：自动识别 0x0089 和 0x0189，无需学习键码。直接填写映射动作或点「捕获」，保存并应用。仅通过红外控制电视的按键无法通过蓝牙映射。

## 6. 后台运行、自启和升级

从 0.5.0 起只需一个 RustMote.exe。普通启动会打开设置，后台尚未运行时也会启动后台。后台独立维护蓝牙、音频和按键映射，不显示托盘图标。

- **打开设置**：双击程序，或在「语音与音频」点击「添加到开始菜单」，以后按 Windows 键搜索 RustMote。
- **关闭设置**：点窗口右上角 × 释放设置进程，后台继续运行。最小化只会把窗口收到任务栏。若要完全停止，点左下角「退出 RustMote」。
- **登录自启**：在「语音与音频」开启「登录 Windows 后在后台运行」，立即生效。要自动连接，请同时勾选「后台启动后自动连接」并保存。已有匹配的登录计划任务时会使用该任务；否则使用当前用户的 Windows 启动项，系统可能延迟启动。
- **应用设置**：连接空闲时修改增益、快捷键和按键绑定，保存后通常无需重连。更换遥控器、音频输出或启用状态，或正在录音、按键过程中保存，可能触发重连。建议在松键后修改。
- **升级**：先退出旧版本（0.4.x 从托盘退出），再原位替换程序。移动目录前请关闭自启，移动后重新添加开始菜单入口。已有计划任务的用户也要更新任务中的程序路径。
- **卸载**：关闭自启、退出程序，删除程序目录及自行创建的开始菜单快捷方式。配置可另行删除。若不再使用 VB-CABLE，先恢复实体麦克风，再按驱动官方说明卸载。

### 命令行（可选）

| 参数 | 用途 |
| --- | --- |
| `--background` | 只启动后台，兼容旧的 `--tray` 参数 |
| `--settings` | 打开或激活设置窗口，与双击程序相同 |
| `--status` | 查询后台连接状态，不启动后台。在 PowerShell 中可用 `.\RustMote.exe --status 2>&1 \| Out-String` |
| `--add-shortcut` | 在当前用户的开始菜单中添加设置入口 |
| `--quit` | 请求后台断开设备并退出，设置窗口也会关闭 |
| `--diagnostics` | 在后台未运行时启动带诊断的后台 |

设置与后台通过当前登录会话的本机命名管道通信，不开放网络监听端口。

## 常见问题

| 现象 | 先检查 |
| --- | --- |
| 找不到设备、GATT 错误 | 关闭旧客户端，唤醒遥控器，确认 Windows 配对。必要时移除蓝牙设备后重新配对。 |
| 没有音频、电平不动 | 看「设备与诊断」的音频帧；检查电池、连接及 CABLE Input 的双声道 48 kHz 设置。 |
| 电平在动但没有文字 | 查看录制端 CABLE Output 的电平、输入法麦克风和权限，确认没有勾选「仅音频」。 |
| 只在某个程序里无法触发 | 在记事本中对比实体键与遥控器，检查快捷键冲突。管理员窗口可能拒绝模拟输入，优先使用普通权限运行目标程序。 |
| 没看到主窗口 | 后台没有托盘图标。双击 RustMote.exe 或从开始菜单打开设置。 |

## 从源码构建（仅供开发者）

普通用户直接下载程序即可。若要自己编译，请在 Windows x64 上安装 [Rust 稳定版](https://rustup.rs/)。使用 MSVC 工具链时，请在 Visual Studio 生成工具中安装「使用 C++ 的桌面开发」；使用 GNU 工具链时，请准备 MinGW。

在项目根目录打开 PowerShell，依次执行：

    rustup component add clippy rustfmt
    cargo fmt --check
    rustfmt --edition 2021 --check src/view.rs
    cargo test --release --locked
    cargo clippy --release --locked --all-targets -- -D warnings
    cargo build --release --locked
    ./package.ps1

编译后的程序位于 `target/release/rust-mote.exe`。打包脚本生成 `dist/RustMote-windows-x64.zip`，包含程序、使用说明和许可证，不含音频驱动。硬件验证需要已配对的遥控器和音频驱动。GitHub Actions 会生成构建产物，不会自动公开发布新版本。

## 数据与许可

配置在 `%LOCALAPPDATA%\RustMote\config.json`，含设备地址，不要上传。启动和连接记录在同目录 `startup.log`。退出后运行 `.\RustMote.exe --diagnostics` 可启用额外遥控器按键诊断和 `status.log`。分享前请脱敏。程序会检查本机 `127.0.0.1:8787` 以避免旧客户端冲突，不保存录音或听写文字。输入法可能使用云服务，请查阅其隐私政策。

协议和音频处理参考 [VibeMote](https://github.com/Tilkmilk/vibe-mote)，保留原 [MIT 许可](LICENSE)。独立项目，非 Google 官方产品。

### Optional SayHand push-to-talk bridge

Normal launches (both environment variables absent) retain the original behavior.
A missing or invalid variable in a partially configured launch cancels voice input.
A paired local launcher may set `SAYHAND_RUSTMOTE_KEY` (64 lowercase hexadecimal
characters, fresh per launch) and `SAYHAND_RUSTMOTE_PORT` (1–65535). Both
programs must use the same token/port. No token is stored in RustMote's settings
or diagnostics. The bridge connects only to IPv4 loopback.

For physical ATVV voice presses, RustMote asks SayHand to focus its dedicated
editor first. Only an authenticated READY and a matching current foreground
window allow its configured held shortcut to be pressed. Bluetooth/audio
notifications continue during the bounded 1.5-second handshake. Buffered audio
and the existing silence lead-in are released only after success, and the
existing 120 ms release delay is retained. The opt-in maximum drain is 1800 ms
to compensate for up to 1500 ms of buffered handshake audio (ordinary mode
retains its 550 ms limit). If the editor
loses focus, a connection fails, the shortcut cannot be released, or audio
cannot drain in time, the command is canceled rather than submitted. Neither
tap nor audio-only mode can use this opt-in bridge. It does not change VB-CABLE,
gain, mappings, or persistent settings. The peer must independently validate
focus, composition completion, and user authorization before submitting text.
