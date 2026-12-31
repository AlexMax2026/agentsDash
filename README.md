[![agentsDash — All your agents. One window.](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/readme.svg)](https://alexmax2026.github.io/agentsDash/)

<div align="center">
  <p>
    <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/codex-color.png" width="16" alt="">&nbsp;<strong>Codex</strong> ·
    <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/claude-color.png" width="16" alt="">&nbsp;<strong>Claude&nbsp;Code</strong> ·
    <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/antigravity-color.png" width="16" alt="">&nbsp;<strong>Antigravity</strong>
  </p>
  <p>Track live sessions, pending approvals and remaining quotas in one desktop app.</p>
  <p>
    <a href="https://github.com/AlexMax2026/agentsDash"><strong>⭐ Star on GitHub</strong></a> &nbsp; · &nbsp;
    <a href="https://alexmax2026.github.io/agentsDash/">Website</a> &nbsp; · &nbsp;
    <a href="https://alexmax2026.github.io/agentsDash/?lang=zh">中文官网</a> &nbsp; · &nbsp;
    <a href="#annual-token-review">Annual review</a> &nbsp; · &nbsp;
    <a href="#build-from-source">Build from source</a>
  </p>
</div>

## Download

<div align="center">
  <a href="https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.3/agentsDash-0.5.3-macOS-arm64-Modern.dmg"><img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/get-modern.svg" width="164" alt="Download Mac Modern · Apple silicon · macOS 26+"></a>
  <a href="https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.3/agentsDash-0.5.3-macOS-arm64-Classic.dmg"><img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/get-classic.svg" width="164" alt="Download Mac Classic · Apple silicon · macOS 14+"></a>
  <a href="https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.3/agentsDash_0.5.3_x64-setup.exe"><img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/get-windows.svg" width="164" alt="Download Windows x64 installer"></a>
  <a href="https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.3/agentsDash-source.zip"><img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/get-source.svg" width="164" alt="Download source ZIP · AFPL v8"></a>
  <p>
    <a href="https://github.com/AlexMax2026/agentsDash/releases/tag/v0.5.3"><strong>v0.5.3 notes</strong></a> &nbsp; · &nbsp;
    <a href="https://alexmax2026.github.io/agentsDash/#install">Install guide</a> &nbsp; · &nbsp;
    <a href="https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.3/SHA256SUMS">SHA-256</a>
  </p>
</div>

> [!IMPORTANT]
> Mac builds are signed ad hoc and have no Apple notarization. The Windows installer is unsigned. Verify the SHA-256 checksum before opening a download. Keep system protections enabled.

<details>
<summary><strong>Which download should I choose?</strong></summary>

Quit agentsDash from the menu bar or system tray before upgrading. Your system may warn you or block installation.

- **Mac Modern** requires Apple silicon and macOS 26 or later for Liquid Glass.
- **Mac Classic** runs on Apple silicon with macOS 14 or later. Both Mac editions share your history. Drag only one into Applications.
- **Windows x64** installs for your account and includes the offline WebView2 installer.
- **Source ZIP** contains the matching source files and license. See [Build from source](#build-from-source).

</details>

## Monitor

See who needs your approval and how long each agent spends thinking, writing and using tools.

[![Monitor shows live agent sessions and pending approvals on macOS with sample data.](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-monitor.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-monitor.png)

<p align="center"><sub>macOS · Sample data · Select any screenshot to view it full size.</sub></p>

## Explore your sessions

| History | Models |
| --- | --- |
| [![Activity calendar and hourly patterns](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-history.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-history.png) | [![Model usage, cache hits and estimated costs](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-model.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-model.png) |
| Find your busiest days and hours. | Compare token counts, cache hits and estimated costs. |

- **Overview** compares tokens, estimated cost, messages or data volume by app or model on the selected computer. Sort sessions by the same metric.
- **Sessions** groups subagents under the task that started them.
- **Resource Optimize** helps you find leftover processes, build caches and occupied ports.

## Annual Token Review

Which day was your busiest? Which models did you rely on? From **December 25 to January 7**, open **Annual** to turn local history into a poster. In January, the review covers the previous year.

<p align="center">
  <a href="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-en.png"><img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-en.png" width="33%" alt="Annual Token Review · English sample"></a>
  &nbsp;
  <a href="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-zh.png"><img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-zh.png" width="33%" alt="年度用量回顾 · 中文示例"></a>
</p>

<p align="center"><a href="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-en.png">English poster ↗</a> &nbsp; · &nbsp; <a href="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-zh.png">中文年报 ↗</a></p>

Pick one of three designs and choose **Export PNG**. Each poster includes QR codes for GitHub and the Mac and Windows download pages in the selected language. Review your image before sharing it.

## First launch

Read [Privacy and controls](PRIVACY.md) before opening agentsDash. On first launch, the app indexes supported local logs. Price refreshes and subscription checks can contact providers. Estimated costs may differ from your bill.

Open agentsDash from Applications or the Windows Start menu. One supported agent is enough. If History is empty, finish a session in your agent and check again. The dashboard works without a terminal.

<details>
<summary><strong>Software updates</strong></summary>

agentsDash checks GitHub daily for the latest stable release by default. A small **1** beside **Settings** means an update is available. In **Settings → General → Software Update**, turn off daily checks or select **Check Now**. See [what GitHub receives](PRIVACY.md#software-updates).

Choose **Ignore This Version** to skip a release or **Show Update** to bring it back. **Download** opens your browser. Install the update when you’re ready.

</details>

<details>
<summary><strong>GitHub Star reminders</strong></summary>

You may see a Star invitation 24 hours after first use or after exporting a poster. **Star on GitHub** opens the repository in your browser. You decide whether to star it there. **Never ask again** permanently disables automatic invitations on this device.

</details>

<details>
<summary><strong>Accounts, pairing and optional Mac features</strong></summary>

Sign in to the corresponding client to see subscription readings, then return to Overview or Usage. Local history and resource monitoring work independently of subscription checks. Removing a client leaves existing history available.

To combine history from trusted computers, pair them in Settings with a temporary code. Review [what gets shared](PRIVACY.md) first.

Fingerprint evaluations, Dynamic Island and per-agent power readings are Mac features. Dynamic Island requires macOS 27.3 or later and system permission. Per-agent power readings require a developer-signed build and administrator approval.

</details>

<details>
<summary><strong>Check which agents were detected</strong></summary>

Run the bundled helper with `capabilities` using `Contents/Helpers/agentsdash` inside the Mac app or `agentsdash-cli.exe` beside the Windows app. It checks local folders, installed clients and the last recorded quota result without starting a client. A detected executable does not confirm sign-in. The diagnostic excludes paths, accounts, prompts and credentials.

</details>

## Build from source

A shared Rust core indexes local logs. The Mac app uses SwiftUI and a menu bar process. The Windows app runs the core in a Tauri host with a React interface.

Use a current stable Rust toolchain with Cargo, edition 2024 support and standard library file locking. Keep the lockfiles. Start in the repository root, with the default Cargo target directory. These steps build local copies. Installing an existing release alongside another copy can affect the same running collector and local database.

### macOS on Apple silicon

Both editions need full Xcode with Swift 6 and the macOS 27.3 SDK or later to compile the bundled Dynamic Island extension. The dashboard itself runs on the older systems listed above.

Run one of these commands from the source root. Modern is the default when you omit `AGENTSDASH_MAC_EDITION`.

```sh
AGENTSDASH_MAC_EDITION=modern bash mac/build.sh --release
AGENTSDASH_MAC_EDITION=classic bash mac/build.sh --release
```

Both commands write `build/agentsDash.app`. Set `AGENTSDASH_BUILD_DIR=build/classic` on the Classic command to keep both outputs. Copy the desired app to Applications and open it there.

The script looks for an Apple Development signing identity. Set `AGENTSDASH_SIGN_IDENTITY` to select a specific identity or `-` for ad hoc signing. Without a certificate it signs ad hoc. Per-agent power readings require a developer signature and administrator approval.

### Windows x64

Install the Rust MSVC toolchain, Visual Studio C++ build tools, WebView2 and Node.js 22 or later. Use a new PowerShell session.

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --locked --release
Remove-Item Env:RUSTFLAGS
Set-Location windows
npm ci
npm run tauri -- build --bundles nsis --config src-tauri/installer.json
```

Run the current-user installer under `windows/src-tauri/target/release/bundle/nsis/`. The installer includes the CLI. The flag links the Visual C++ runtime into it, so it also starts on computers without that runtime. The first normal launch enables startup at sign-in. You can change this in Settings.

## Verify a source archive

When a release provides `SHA256SUMS`, compare its source entry with the digest of the attached `agentsDash-source.zip`. GitHub’s automatically generated repository archives have different checksums.

## Licensing

agentsDash is distributed under the [Aladdin Free Public License, version 8](LICENSE). You may run it at work. The license sets conditions on redistribution, including source requirements and restrictions on paid distribution by commercial organizations.

Open or print `LICENSE` from the source folder. The same text is in `Contents/Resources/LICENSE.txt` inside the Mac app and `LICENSE.txt` in the Windows installation folder. Bundled third-party materials retain their own licenses. See [third-party notices](THIRD-PARTY-NOTICES.md).
