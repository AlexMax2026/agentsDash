"use strict";

const repo = "https://github.com/AlexMax2026/agentsDash";
const extensions = { mac: "dmg", macClassic: "dmg", windows: "exe", source: "zip" };
const platformName = { mac: "Mac Modern", macClassic: "Mac Classic", windows: "Windows", source: t("Source ZIP", "源码 ZIP") };
const platformKeys = ["mac", "macClassic", "windows"];
const systemFor = key => key === "macClassic" ? "mac" : key;
const signing = { mac: ["adhoc", "notarized"], windows: ["unsigned", "signed"] };

function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function link(text, href, filename) {
  const a = element("a", text);
  a.href = href;
  if (filename) a.download = filename;
  return a;
}

const invite = byId("star-invite");
byId("invite-dismiss").addEventListener("click", () => invite.close());
invite.querySelector("a.button.primary").addEventListener("click", () => invite.close());
invite.addEventListener("click", event => {
  if (event.target !== invite) return;
  const rect = invite.getBoundingClientRect();
  if (event.clientX < rect.left || event.clientX > rect.right ||
      event.clientY < rect.top || event.clientY > rect.bottom) invite.close();
});

function assetLink(anchor, file) {
  anchor.href = file.href;
  anchor.download = file.name;
  anchor.addEventListener("click", event => {
    // Let the browser handle the download before moving focus to the invitation.
    window.setTimeout(() => {
      if (!event.defaultPrevented && !invite.open) invite.showModal();
    }, 0);
  });
  return anchor;
}

function assetsFor(release) {
  const assets = {};
  const base = release.preview ? "downloads/" : repo + "/releases/download/" + release.tag + "/";
  for (const [platform, suffix] of Object.entries(extensions)) {
    const file = release[platform];
    if (typeof file?.name !== "string" || !/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(file.name) || !file.name.endsWith("." + suffix)) continue;
    if (!Number.isSafeInteger(file.size) || file.size <= 0 || typeof file.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(file.sha256)) continue;
    const accepted = signing[systemFor(platform)];
    if (accepted && !accepted.includes(file.signing)) continue;
    if (platform === "macClassic" && file.name === assets.mac?.name) continue;
    assets[platform] = { ...file, href: base + file.name, sizeLabel: (file.size / 1048576).toFixed(1) + " MiB" };
  }
  // Chromium displays extensionless text files inline for file:// links.
  let sums = base + "SHA256SUMS";
  if (release.preview && location.protocol === "file:") {
    const text = Object.values(assets).map(file => file.sha256 + "  " + file.name + "\n").join("");
    sums = "data:application/octet-stream," + encodeURIComponent(text);
  }
  return { assets, sums };
}

function copyLine(value, label) {
  const row = element("div", "", label ? "checksum" : "command");
  const heading = element("div", "", "line-head");
  const code = element("code", value);
  const button = element("button", "", "inline");
  const status = element("span", t("Copy", "复制"));
  status.setAttribute("aria-live", "polite");
  button.innerHTML = '<svg aria-hidden="true"><use href="#copy"/></svg>';
  button.append(status);
  let reset;
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(value);
      status.textContent = t("Copied", "已复制");
    } catch {
      const range = document.createRange();
      range.selectNodeContents(code);
      const selection = document.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      status.textContent = t("Selected · copy manually", "已选中，请手动复制");
    }
    clearTimeout(reset);
    reset = setTimeout(() => status.textContent = t("Copy", "复制"), 2600);
  });
  if (label) heading.append(element("span", label));
  heading.append(button);
  row.append(heading, code);
  return row;
}

function enableVerification(assets) {
  const input = byId("file");
  const picker = byId("choose");
  const output = byId("result");
  let attempt = 0;
  function result(state, message) {
    output.dataset.state = state;
    output.textContent = message;
  }
  async function check(file) {
    const id = ++attempt;
    if (!file) return result("error", t("Choose one download at a time.", "请每次选择一个下载文件。"));
    const mismatch = t("File does not match this version. Do not install it.", "文件与此版本不匹配，请勿安装。");
    // Reject unexpected sizes before loading any data into memory.
    const candidates = Object.entries(assets).filter(([, asset]) => file.size === asset.size);
    if (!candidates.length) return result("error", mismatch);
    result("busy", t("Checking SHA-256…", "正在计算 SHA-256…"));
    try {
      const digest = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
      if (id !== attempt) return;
      const hex = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, "0")).join("");
      const match = candidates.find(([, asset]) => asset.sha256 === hex);
      if (!match) return result("error", mismatch);
      result("match", platformName[match[0]] + t(" · SHA-256 matches", " · SHA-256 一致"));
    } catch {
      if (id === attempt) result("error", t("Unable to check here. Use the command below.", "浏览器无法校验，请使用下方命令。"));
    }
  }
  picker.onclick = () => input.click();
  input.onchange = () => {
    check(input.files[0]);
    input.value = "";
  };
  picker.ondragover = event => {
    event.preventDefault();
    picker.classList.add("over");
  };
  picker.ondragleave = () => picker.classList.remove("over");
  picker.ondrop = event => {
    event.preventDefault();
    picker.classList.remove("over");
    const files = event.dataTransfer.files;
    return check(files.length === 1 ? files[0] : null);
  };
}

function showMacRequirements(file) {
  const island = byId("island-system");
  island.hidden = !file.islandMinimum;
  const system = "macOS " + file.islandMinimum;
  island.textContent = file.islandMinimum
    ? t("Dynamic Island requires " + system + " or later.", "灵动岛需要 " + system + " 及以上版本。") : "";
  byId("guide-mac").querySelector(".signing-note").hidden = file.signing !== "adhoc";
}

function setupInstaller(assets) {
  function select(platform) {
    for (const key of platformKeys) {
      byId("tab-" + key).setAttribute("aria-pressed", String(key === platform));
    }
    updateLanguageLink();
    const file = assets[platform];
    const mac = systemFor(platform) === "mac";
    byId("guide-mac").hidden = !mac;
    byId("guide-windows").hidden = mac;
    if (mac) showMacRequirements(file);
    const command = mac ? "shasum -a 256 " : "Get-FileHash -Algorithm SHA256 -LiteralPath ";
    byId("command-title").textContent = mac ? t("Verify in Terminal", "使用终端校验") : t("Verify in PowerShell", "使用 PowerShell 校验");
    byId("command").replaceChildren(copyLine(command + "'" + file.name + "'"));
  }
  const available = platformKeys.filter(key => assets[key]);
  const dualMac = assets.mac && assets.macClassic;
  if (!assets.macClassic) byId("macClassic-card").remove();
  byId("mac-choice").hidden = !dualMac;
  if (!available.length) return;
  byId("install").hidden = byId("guide-link").hidden = false;
  byId("view-downloads").hidden = true;
  byId("requirements").hidden = false;
  for (const platform of platformKeys) {
    const file = assets[platform];
    byId("tab-" + platform).hidden = !file;
    if (!file) continue;
    const type = extensions[platform].toUpperCase();
    const button = assetLink(element("a"), file);
    button.innerHTML = '<svg aria-hidden="true"><use href="#download"/></svg>';
    button.append(element("span", t("Download ", "下载 ") + type));
    button.setAttribute("aria-label", button.textContent + " · " + platformName[platform]);
    button.addEventListener("click", () => select(platform));
    byId(platform).replaceChildren(button);
    const system = systemFor(platform);
    if (system === "mac" && file.minimum) {
      byId(platform + "-system").textContent = "macOS " + file.minimum + t("+", " 及以上");
    }
    byId(platform + "-size").textContent = " · " + file.sizeLabel;
    byId(platform + "-hash").replaceChildren(copyLine(file.sha256, "SHA-256"));
    const card = byId(platform + "-card");
    card.querySelector(".notice").hidden = false;
    const warning = card.querySelector(".warning");
    warning.hidden = file.signing !== "adhoc" && file.signing !== "unsigned";
    if (system === "windows") byId("guide-windows").querySelector(".signing-note").hidden = warning.hidden;
    if (system !== "mac" || !dualMac) {
      const quick = byId("quick-" + system);
      quick.hidden = false;
      assetLink(quick, file);
      quick.addEventListener("click", () => select(platform));
      const platformInfo = card.querySelector(".platform h3").textContent;
      const details = card.querySelector(".platform p").textContent;
      quick.title = [platformInfo, type, details, !warning.hidden && warning.textContent].filter(Boolean).join(" · ");
    }
    document.querySelectorAll('[data-platform="' + platform + '"]').forEach(node => {
      node.addEventListener("click", () => select(platform));
    });
  }
  if (dualMac) {
    const quick = byId("quick-mac");
    quick.hidden = false;
    quick.href = "#downloads";
    quick.querySelector("span").textContent = t("Choose Mac edition", "选择 Mac 版本");
  }
  // A poster may be scanned on a different device from the one being set up.
  const guide = new URLSearchParams(location.search).get("platform");
  const target = location.hash === "#install" && available.includes(guide)
    ? guide : available.find(key => location.hash === "#" + key + "-card");
  const preferred = target ?? (navigator.userAgent.includes("Windows") && assets.windows ? "windows" : available[0]);
  if (preferred === "windows" && (assets.mac || assets.macClassic)) showMacRequirements(assets.mac || assets.macClassic);
  const primary = byId("quick-" + systemFor(preferred));
  primary.classList.add("primary");
  primary.parentElement.prepend(primary);
  select(preferred);
  enableVerification(assets);
}

function displayable(entry) {
  if (!/^v\d+\.\d+\.\d+$/.test(entry?.tag)) return false;
  if (entry.preview === true) return true;
  // A draft has a null date. JavaScript also normalizes impossible dates into the next month.
  if (entry.preview || !/^\d{4}-\d\d-\d\d$/.test(entry.date)) return false;
  const day = new Date(entry.date);
  return Number.isFinite(day.getTime()) && day.toISOString().slice(0, 10) === entry.date;
}

function showReleases() {
  const valid = releases.filter(displayable);
  if (!valid.length) return;
  const current = valid[0];
  const { assets, sums } = assetsFor(current);
  byId("edition").textContent = (current.preview ? t("Local preview", "本地预览") : t("Latest release", "最新版本")) + " " + current.tag;
  if (assets.source) {
    assetLink(byId("source"), assets.source);
    byId("source").querySelector("span").textContent = t("Source ZIP", "下载源码");
  }
  if (Object.keys(assets).length) {
    byId("sums").href = sums;
    byId("sums").download = "SHA256SUMS";
    byId("sums").hidden = false;
  }
  setupInstaller(assets);

  const history = byId("history");
  history.replaceChildren();
  for (const release of valid) {
    const { tag, date, notes } = release;
    const { assets, sums } = assetsFor(release);
    const row = element("div", "", "release");
    const status = release.preview ? t("Local preview", "本地预览") : date;
    const summary = release.preview ? t(
      "Monitor sessions, explore usage and costs, and review processes, build caches and ports. This build is for local review only.",
      "支持会话监控、用量与费用统计，也能查看进程、构建缓存和端口。此版本仅供本地预览，尚未公开发布。"
    ) : t(notes, release.notesZh || notes);
    row.append(element("h3", tag + " · " + status), element("p", summary));
    const links = element("div", "", "links");
    if (!release.preview) links.append(link(t("Release notes", "发布说明"), repo + "/releases/tag/" + tag));
    for (const [platform, asset] of Object.entries(assets)) {
      const size = platform === "source" ? " · " + asset.sizeLabel : "";
      const caution = asset.signing === "adhoc" ? t(" · Not notarized", " · 未公证")
        : asset.signing === "unsigned" ? t(" · Unsigned", " · 未签名") : "";
      links.append(assetLink(element("a", platformName[platform] + size + caution), asset));
    }
    if (Object.keys(assets).length) links.append(link("SHA256SUMS", sums, "SHA256SUMS"));
    row.append(links);
    if (assets.source) row.append(copyLine(assets.source.sha256, t("Source ZIP", "源码 ZIP") + " · SHA-256"));
    history.append(row);
  }
}

showReleases();
