# Release history

## 0.5.3 · 2026-12-31

agentsDash 0.5.3 adds quiet update reminders, keeps weekly estimates visible between readings and reduces background work.

agentsDash 0.5.3 新增静默更新提醒，等待新读数时保留上次的周额度估算，并减少后台开销。

### Highlights

- By default, agentsDash checks GitHub daily for the latest stable release. GitHub receives your IP address and standard request metadata. The app sends no telemetry. A small **1** beside **Settings** signals an update. In **Settings → General → Software Update**, you can turn off daily checks or select **Check Now**.
- **Ignore This Version** hides the reminder for that release. Select **Show Update** to bring it back. **Download** opens your browser. You choose when to install.
- While **Usage** waits for fresh readings after a reset or during calibration, it can show the last valid weekly estimate and its date. The estimate does not affect your current remaining allowance.
- Background checks for settings and prices skip unrelated history. Monitor does less work when you hover over a session on Mac or leave the search field empty on Windows.

### 主要功能

- agentsDash 默认每天向 GitHub 查询最新稳定版。GitHub 会收到你的 IP 地址和常规请求信息，应用不会发送遥测数据。发现新版本时，侧栏的 **Settings** 旁会显示数字 **1**。在 **Settings → General → Software Update** 中可关闭每日检查，或选择 **Check Now** 手动检查。
- 选择 **Ignore This Version** 可忽略本次更新，选择 **Show Update** 可恢复提醒。点击 **Download** 会在浏览器中打开下载链接，安装时间由你决定。
- 额度重置后或校准期间，**Usage** 在等待新读数时可显示上次有效的周额度估算及其日期。该估算不参与当前剩余额度的计算。
- 后台读取设置和价格时会跳过无关的历史记录。Mac 版在鼠标悬停于会话时、Windows 版在搜索框为空时，Monitor 都会减少重复计算。

## 0.5.2 · 2026-12-31

agentsDash 0.5.2 adds shared Overview controls on macOS and Windows so you can compare usage and sort sessions by the same metric.

agentsDash 0.5.2 为 macOS 和 Windows 版的概览页新增统一控件，可用同一指标对比用量并为会话排序。

### Highlights

- Choose a computer, then compare tokens, estimated cost, message counts or data volume by app or model. The live chart and usage breakdown follow your selection.
- Live data availability and session status reflect the selected computer. Shortened computer names are easier to tell apart, and versions of the same model tier appear together.
- After 24 hours from your first use of a version that supports this feature, agentsDash may invite you in English to star the project. **Star on GitHub** opens the project in your browser. You decide whether to star it on GitHub. **Never ask again** permanently turns off this invitation on this device.

### 主要功能

- 选择电脑后，可按应用或模型对比 Token 数、预估费用、消息数或数据量。实时图表和用量分布会随选择同步更新。
- 实时数据的覆盖时段和会话状态会随所选电脑更新。缩短后的电脑名称更容易区分，同一模型档位的不同版本会合并显示。
- 首次使用支持此功能的版本满 24 小时后，应用可能会用英文邀请你为项目加星。选择 **Star on GitHub** 会在浏览器中打开项目页，不会自动加星。选择 **Never ask again** 可在这台设备上永久关闭此邀请。

## 0.5.1 · 2026-12-31

agentsDash 0.5.1 updates the Annual Token Review on macOS and Windows and the download links on the official site.

agentsDash 0.5.1 更新了 macOS 和 Windows 版的年度 Token 回顾及官网下载链接。

### Highlights

- Scan any of the three Annual posters or its exported PNG to open the [GitHub project](https://github.com/AlexMax2026/agentsDash) or the macOS or Windows download card. Each destination has its own QR code.
- The download codes open the [official site](https://alexmax2026.github.io/agentsDash/) in English or Chinese to match the poster and take you straight to the selected platform.
- After the PNG is saved, a dialog lets you open GitHub to star agentsDash or dismiss the invitation.

### 主要功能

- 三张年度回顾海报及导出的 PNG 均带有三个二维码，分别指向 [GitHub 项目](https://github.com/AlexMax2026/agentsDash)、macOS 下载卡片和 Windows 下载卡片。
- 扫描下载二维码可直达[官网](https://alexmax2026.github.io/agentsDash/?lang=zh)对应平台的下载卡片。中文海报打开中文页面，英文海报打开英文页面。
- PNG 保存成功后会弹出提示，可前往 GitHub 给项目加星，也可直接关闭提示。

## 0.5.0 · 2026-12-30

Follow Codex, Claude Code and Antigravity sessions, compare usage and estimated costs, and see which local processes, build caches and ports are still in use.

在一个桌面应用中查看 Codex、Claude Code 和 Antigravity 会话，对比用量与估算费用，检查本机进程、构建缓存和端口占用。

### Highlights

- Sort sessions by status or project and inspect subagents alongside their parent session.
- Choose Modern for Apple silicon on macOS 26 or later, Classic for Apple silicon starting at macOS 14, or the Windows x64 installer.
- Open **Annual** from December 25 through January 7 for your Annual Token Review. Export a PNG locally and, if you like, [star the project on GitHub](https://github.com/AlexMax2026/agentsDash).
- Pair trusted computers with a temporary code in Settings. Sync is optional and can include account email addresses. See PRIVACY.md before pairing.
- Compare models, explore usage history and track weekly allowances separately when you change plans. Cost estimates can differ from your actual bill.
- Inspect local resources before choosing what to stop or clean up. Automatic cleanup starts off.

### 主要功能

- 按状态或项目整理会话，在主会话中查看子代理的活动。
- Apple 芯片 Mac 可选 Modern（macOS 26 起）或 Classic（macOS 14 起）。Windows 提供 x64 安装包。
- 每年 12 月 25 日至次年 1 月 7 日，打开 **Annual** 查看年度 Token 回顾，可将长图导出为本地 PNG。导出后也可以[前往 GitHub 给项目加星](https://github.com/AlexMax2026/agentsDash)。
- 可在设置中用临时配对码连接信任的电脑。同步默认关闭，开启后可能共享账号邮箱。配对前请阅读 PRIVACY.md。
- 对比模型、回顾用量并查看订阅额度。变更套餐后，按不同套餐分别估算每周额度。费用为估算值，实际金额以服务商账单为准。
- 查看本机资源占用后，自行选择要停止或清理的项目。自动清理默认关闭。
