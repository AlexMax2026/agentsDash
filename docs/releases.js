const releases = [
  {
    "tag": "v0.5.3",
    "mac": {
      "name": "agentsDash-0.5.3-macOS-arm64-Modern.dmg",
      "size": 39732851,
      "sha256": "1b004c1474f065c0846853e47f23f2fa22b9e8dcd6a533240fcbefd7c59382b6",
      "signing": "adhoc",
      "minimum": "26.0",
      "islandMinimum": "27.3"
    },
    "macClassic": {
      "name": "agentsDash-0.5.3-macOS-arm64-Classic.dmg",
      "size": 39801872,
      "sha256": "86ae6868c51d1a8f5636fac2de6030759e98711d894194b9cd5e43a104a62a8d",
      "signing": "adhoc",
      "minimum": "14.0",
      "islandMinimum": "27.3"
    },
    "windows": {
      "name": "agentsDash_0.5.3_x64-setup.exe",
      "size": 330885227,
      "sha256": "214a871826061e747af95dbbbef7fe6b723d9f3879b00385afcd4d31edd0014e",
      "signing": "unsigned"
    },
    "source": {
      "name": "agentsDash-source.zip",
      "size": 9832067,
      "sha256": "cf10f43a5d4df0eb268b3740296fe5ae3c793bea7e6cbb17061a842f798441ce"
    },
    "date": "2026-12-31",
    "notes": "agentsDash 0.5.3 adds quiet update reminders, keeps weekly estimates visible between readings and reduces background work.",
    "notesZh": "agentsDash 0.5.3 新增静默更新提醒，等待新读数时保留上次的周额度估算，并减少后台开销。"
  },
  {
    "tag": "v0.5.2",
    "mac": {
      "name": "agentsDash-0.5.2-macOS-arm64-Modern.dmg",
      "size": 39602665,
      "sha256": "7ab8a8494661f1821a6fcbd5a394987f9aabc12c49868691edb407deefe8309a",
      "signing": "adhoc",
      "minimum": "26.0",
      "islandMinimum": "27.3"
    },
    "macClassic": {
      "name": "agentsDash-0.5.2-macOS-arm64-Classic.dmg",
      "size": 39642080,
      "sha256": "751f79faf961d611c6f553ad5771578a069b9bea923bc16a7993e923fec1b09f",
      "signing": "adhoc",
      "minimum": "14.0",
      "islandMinimum": "27.3"
    },
    "windows": {
      "name": "agentsDash_0.5.2_x64-setup.exe",
      "size": 330785094,
      "sha256": "060eee4efe92fa6fa7dfe456e92780035f355fa40c5c17cbbcb455fa888144f3",
      "signing": "unsigned"
    },
    "source": {
      "name": "agentsDash-source.zip",
      "size": 9817816,
      "sha256": "b8a3e22c46cb935bf33fc940507f0c4eedd557737dbd817b2787147aefd6c0f5"
    },
    "date": "2026-12-31",
    "notes": "agentsDash 0.5.2 adds shared Overview controls on macOS and Windows so you can compare usage and sort sessions by the same metric.",
    "notesZh": "agentsDash 0.5.2 为 macOS 和 Windows 版的概览页新增统一控件，可用同一指标对比用量并为会话排序。"
  },
  {
    "tag": "v0.5.1",
    "mac": {
      "name": "agentsDash-0.5.1-macOS-arm64-Modern.dmg",
      "size": 39545702,
      "sha256": "96072423cf328f1c4d9375fa370632b5bf9a9d6296184d93125a1f2f34a3fc15",
      "signing": "adhoc",
      "minimum": "26.0",
      "islandMinimum": "27.3"
    },
    "macClassic": {
      "name": "agentsDash-0.5.1-macOS-arm64-Classic.dmg",
      "size": 39586909,
      "sha256": "f76a2c40a01281e519f88982a53dbbd0bc780a1c814eae34cf496a6ff2a1c64f",
      "signing": "adhoc",
      "minimum": "14.0",
      "islandMinimum": "27.3"
    },
    "windows": {
      "name": "agentsDash_0.5.1_x64-setup.exe",
      "size": 330720421,
      "sha256": "b992cff3d48af4b12a877a58aab7a271c7b2a902e5e91b72790f61c6b040c106",
      "signing": "unsigned"
    },
    "source": {
      "name": "agentsDash-source.zip",
      "size": 9835475,
      "sha256": "efffd54296680cb519ea85759cb1272f13bf89c8527f2411c06cc5d30b41b451"
    },
    "date": "2026-12-31",
    "notes": "agentsDash 0.5.1 updates the Annual Token Review on macOS and Windows and the download links on the official site.",
    "notesZh": "agentsDash 0.5.1 更新了 macOS 和 Windows 版的年度 Token 回顾及官网下载链接。"
  },
  {
    "tag": "v0.5.0",
    "mac": {
      "name": "agentsDash-0.5.0-macOS-arm64-Modern.dmg",
      "size": 39543618,
      "sha256": "692df7b70d96d395b327a1f22e01681cbf5c3674c8f64fd5df0a0f1e926724fb",
      "signing": "adhoc",
      "minimum": "26.0",
      "islandMinimum": "27.3"
    },
    "macClassic": {
      "name": "agentsDash-0.5.0-macOS-arm64-Classic.dmg",
      "size": 39587227,
      "sha256": "83ab563bf4ea50660610a67e4822d41ebb2655de75b11841dea4d10bc2bddd43",
      "signing": "adhoc",
      "minimum": "14.0",
      "islandMinimum": "27.3"
    },
    "windows": {
      "name": "agentsDash_0.5.0_x64-setup.exe",
      "size": 330714593,
      "sha256": "01344b799999fb821a2ccd7d63895ac331c7c375d9aa8ca1b4d98994f5a135b8",
      "signing": "unsigned"
    },
    "source": {
      "name": "agentsDash-source.zip",
      "size": 9833545,
      "sha256": "4106ad36a55eaf75310a4708f466f140bb3b88a614204dd81a7ca8ffcc745f7b"
    },
    "date": "2026-12-30",
    "notes": "Follow Codex, Claude Code and Antigravity sessions, compare usage and estimated costs, and see which local processes, build caches and ports are still in use.",
    "notesZh": "在一个桌面应用中查看 Codex、Claude Code 和 Antigravity 会话，对比用量与估算费用，检查本机进程、构建缓存和端口占用。"
  }
];
