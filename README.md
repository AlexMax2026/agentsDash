# agentsDash

[Website](https://alexmax2026.github.io/agentsDash/) · [Downloads and checksums](https://github.com/AlexMax2026/agentsDash/releases/latest) · [Annual Token Review](#annual-token-review) · [Build from source](#build-from-source)

Follow Codex, Claude Code and Antigravity sessions in one desktop dashboard. See which task needs attention, compare model usage and estimated costs, and explore activity over time. Resource Optimize finds processes, build caches and local ports that finished work left behind.

The Rust core indexes local logs and serves both desktop apps. The Mac app uses SwiftUI and a menu bar process. The Windows app runs the core inside a Tauri host with a React interface. Fingerprint evaluations, Dynamic Island and per-agent power readings are Mac features.

Read [Privacy and controls](PRIVACY.md) before opening the app. The first launch starts indexing. Price refreshes and subscription checks can contact providers. Cost estimates can differ from actual bills.

## Install and get started

Choose one installer from the [latest release](https://github.com/AlexMax2026/agentsDash/releases/latest). Both Mac editions require Apple silicon and share the same app name and local history. Install only one edition at a time.

| Computer | Package | Installation |
| --- | --- | --- |
| Apple silicon, macOS 26 or later | Modern | Open the disk image and drag agentsDash to Applications. |
| Apple silicon, macOS 14 or later | Classic | Open the disk image and drag agentsDash to Applications. |
| Windows x64 | Current-user installer | Run the installer under your own account. It includes the offline WebView2 Runtime installer. |

Open agentsDash from Applications or the Windows Start menu. Each package includes the command-line helper. You can use the dashboard without a terminal or developer tools. Quit the running copy from the menu bar or system tray before replacing it.

Check the source and SHA-256 digest of a downloaded package before opening it. macOS may block an ad hoc signed app without Apple notarization. Windows may warn about or block an unsigned installer. Keep system protections enabled.

Open the dashboard even if you have no agents installed. The first time you use Codex, Claude Code or Antigravity, agentsDash discovers supported local logs automatically. An empty history can mean that no supported session has been saved yet. You can use just one agent. Local activity and the resource monitor work independently of subscription checks.

Open Sessions to see subagents under their parent session. To combine history from trusted computers, pair them in Settings with a temporary code. Review [what gets shared](PRIVACY.md) first.

For subscription readings, install and sign in to the corresponding client with its provider. Return to Overview or Usage to recheck. Existing history stays available if you remove the client. The optional Mac power helper needs administrator approval. Dynamic Island needs macOS 27.3 or later and system permission. You can leave both off.

For support, run the bundled helper with `capabilities` (`Contents/Helpers/agentsdash` inside the Mac app or `agentsdash-cli.exe` beside the Windows app). It checks local folders, installed clients and the last recorded quota result without starting a client. A detected executable does not confirm sign-in. The diagnostic excludes paths, accounts, prompts and credentials.

## Annual Token Review

From December 25 through January 7, open **Annual** to see your token totals, busiest day and activity patterns. The review uses your local calendar and the history available on this computer. In January it covers the previous year.

Choose **Export PNG** to save a poster locally. Review the image before sharing it. The poster includes the project address and a QR code. After saving, you can open [agentsDash on GitHub](https://github.com/AlexMax2026/agentsDash) to give the project a star. This is optional.

## Build from source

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
