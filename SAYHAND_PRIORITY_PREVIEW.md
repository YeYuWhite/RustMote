# RustMote · SayHand 优先预览

基于稳定 v0.5.0，原黑色语音键、ATVV 收音、音频帧、VB-CABLE 输出、预留、尾音和原普通按键映射均不改动。没有新增主动开麦、第二语音按键或软件联动服务。

- 设置「语音与音频」勾选 **SayHand 运行时优先**，指定信任的 SayHand.exe 完整路径（默认关闭）。仅当该路径的 SayHand 窗口真实存在、同 Windows 用户/会话且其相邻 settings.toml 的 `[hotkeys] ime_ptt_enabled=true` 且按键为 F24（已知版本缺省 F24），黑色键才改为按住 F24。
- 未匹配时，原语音快捷键与原按住/点按行为保持不变；仅音频模式不发送任何键。
- 每次原录音开始只选一次，键在该次尾音结束后按原逻辑释放；途中关闭 SayHand 或改配置不重选，不同时发送 F24 和 Ctrl+Win。
- 开启后状态显示 "SayHand 优先 · F24"，仅代表 Windows 送键，不代表输入法已识别。请先使用 SayHand 演示模式验证。
- 独立配置目录 `%LOCALAPPDATA%\RustMote-SayHandPriorityPreview`，预览不修改原登录启动项或开始菜单。两版本不应同时运行；保留原进程/后台互斥。

`RustMote.exe --route-check` 是只读诊断入口，只报告此刻的选路（SayHand F24 / 原快捷键 / 仅音频）；不会连接遥控器、启动后台、打开麦克风或发送键。
