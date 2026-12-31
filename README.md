<div align="center">
  <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/mark.svg" width="72" height="72" alt="">
  <h1>agentsDash</h1>
  <strong>All your agents. One window.</strong>
  <p>See which sessions need you, how many tokens you used, and where your time went.</p>
  <p>
    <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/codex-color.png" width="18" alt=""> &nbsp;Codex &nbsp; · &nbsp;
    <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/claude-color.png" width="18" alt=""> &nbsp;Claude Code &nbsp; · &nbsp;
    <img src="https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/antigravity-color.png" width="18" alt=""> &nbsp;Antigravity
  </p>
  <p>
    <b><a href="#download">Download</a></b> &nbsp; · &nbsp;
    <a href="https://alexmax2026.github.io/agentsDash/">Website</a> &nbsp; · &nbsp;
    <a href="https://alexmax2026.github.io/agentsDash/?lang=zh">中文官网</a> &nbsp; · &nbsp;
    <a href="#annual-token-review">Annual Token Review</a> &nbsp; · &nbsp;
    <a href="#build-from-source">Build from source</a>
  </p>
</div>

[![The macOS Monitor shows live sessions, pending approvals and time spent thinking, writing and running tools.](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-monitor.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-monitor.png)

## Download

**[v0.5.2](https://github.com/AlexMax2026/agentsDash/releases/tag/v0.5.2)** &nbsp; · &nbsp; [Release notes](https://github.com/AlexMax2026/agentsDash/releases/latest) &nbsp; · &nbsp; [SHA-256 checksums](https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.2/SHA256SUMS) &nbsp; · &nbsp; [Source ZIP](https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.2/agentsDash-source.zip)

| Download | System | Install |
| --- | --- | --- |
| [**Mac Modern** ↓](https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.2/agentsDash-0.5.2-macOS-arm64-Modern.dmg) | Apple silicon · macOS 26+ | Drag agentsDash to Applications. |
| [**Mac Classic** ↓](https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.2/agentsDash-0.5.2-macOS-arm64-Classic.dmg) | Apple silicon · macOS 14+ | Drag agentsDash to Applications. |
| [**Windows** ↓](https://github.com/AlexMax2026/agentsDash/releases/download/v0.5.2/agentsDash_0.5.2_x64-setup.exe) | Windows x64 | Run the installer for your account. |

Both Mac editions share the same app and history. Install only one. Quit agentsDash from the menu bar or system tray before upgrading. Windows includes the offline WebView2 installer.

> [!IMPORTANT]
> Check the SHA-256 digest before opening a package. The Mac downloads are signed ad hoc and have no Apple notarization. The Windows installer is unsigned. Your system may warn you or block installation. Keep system protections enabled.

## Annual Token Review

**What did your year in code look like?** Open **Annual** from **December 25 to January 7** to find your busiest day, see which models you used most, and turn your local history into a poster. In January, the review covers the previous year.

[![Annual Token Review poster with token totals, active hours, model usage and a calendar of activity](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-en.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-en.png)

Each of the three posters and its exported PNG includes three QR codes. One opens the [GitHub project](https://github.com/AlexMax2026/agentsDash). The other two take you to the macOS and Windows download cards on the official site in the poster’s language, English or Chinese.

Choose **Export PNG** to save a copy on your computer. Once the file is saved, you can open GitHub to star agentsDash or dismiss the dialog. Check the poster before sharing it.

[查看中文年度回顾示例 ↗](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/annual-zh.png)

## Explore your sessions

| **History** | **Models** |
| --- | --- |
| [![Activity calendar and hourly patterns](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-history.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-history.png) | [![Model usage, cache hits and estimated costs](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-model.png)](https://raw.githubusercontent.com/AlexMax2026/agentsDash/main/docs/macos-model.png) |
| Find busy days and see when you tend to code. | Compare token counts, cache hits and estimated costs. |

- **Overview** lets you choose a computer and compare tokens, estimated cost, message counts or data volume by app or model. You can sort sessions by the same metric.
- **Monitor** shows which agents are running, waiting for approval or ready for input.
- **Sessions** groups subagents under the task that started them.
- **Resource Optimize** helps you find leftover processes, build caches and occupied ports.

### First launch

After 24 hours from your first use of a version that supports this feature, agentsDash may invite you in English to star the project. **Star on GitHub** opens the project in your browser. You decide whether to star it on GitHub. **Never ask again** permanently turns off this invitation on this device.

Read [Privacy and controls](PRIVACY.md) before opening agentsDash. It starts indexing supported local logs on first launch. Price refreshes and subscription checks can contact providers. Estimated costs may differ from your bill.

Open agentsDash from Applications or the Windows Start menu. One supported agent is enough. If History is empty, finish a session in your agent and check again. The dashboard works without a terminal.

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
