"use strict";

const byId = id => document.getElementById(id);
const preview = releases[0]?.preview === true;
const locale = new URLSearchParams(location.search).get("lang");
const chinese = locale === "zh" || (preview && locale !== "en");
const t = (en, zh) => chinese ? zh : en;
if (chinese) {
  document.documentElement.lang = "zh-CN";
  document.title = "agentsDash · 编程助手会话监控";
  byId("language").href = "?lang=en";
  byId("language").lang = "en";
  document.querySelectorAll("[data-zh]").forEach(node => node.textContent = node.dataset.zh);
  document.querySelectorAll("#install a[rel=noreferrer]").forEach(a => a.href = a.href.replace("/en-us/", "/zh-cn/"));
  document.querySelectorAll("[data-label-zh]").forEach(node => node.setAttribute("aria-label", node.dataset.labelZh));
  const sample = byId("annual-sample");
  const poster = sample.querySelector("img");
  sample.href = poster.src = "annual-zh.png";
  poster.alt = "年度回顾示例海报，展示 345 个活跃日内的 546.2 亿 Token 用量，日历按每天用量最高的模型着色。";
}

const descriptions = {
  monitor: t("Monitor shows sessions across Codex, Claude Code and Antigravity, with approval requests and activity timelines.",
             "会话监控按状态列出 Codex、Claude Code 和 Antigravity 的会话、待批准操作与活动时间线。"),
  history: t("History compares activity across agents and shows daily token usage and hours of activity.",
             "历史统计显示三个助手的每日 Token 用量、活动时段和汇总数据。"),
  model: t("Model compares token counts, cache hit rates and estimated costs for three selected models.",
           "模型对比显示三个选中模型的 Token 用量、缓存命中率和预估费用。"),
};
const screenButtons = [...document.querySelectorAll("button[data-screen]")];
const viewer = byId("viewer");
const zoom = byId("zoom");
const fullImage = byId("view-image");
const viewport = fullImage.parentElement;
let selected = 0;
function showScreen(index) {
  selected = index;
  const key = screenButtons[index].dataset.screen;
  const filename = "macos-" + key + ".png";
  byId("screen").src = filename;
  byId("screen").alt = descriptions[key];
  byId("screenshot").href = filename;
  screenButtons.forEach((button, i) => button.setAttribute("aria-pressed", String(i === index)));
  if (viewer.open) updateViewer();
}
function updateViewer() {
  zoom.setAttribute("aria-pressed", "false");
  fullImage.src = byId("screen").src;
  fullImage.alt = byId("screen").alt;
  byId("view-title").textContent = screenButtons[selected].textContent.trim();
  byId("original").href = byId("screen").src;
}
function step(offset) {
  showScreen((selected + offset + screenButtons.length) % screenButtons.length);
}
screenButtons.forEach((button, index) => button.addEventListener("click", () => showScreen(index)));
showScreen(0);
byId("inspect").onclick = () => {
  updateViewer();
  viewer.showModal();
};
byId("previous").onclick = () => step(-1);
byId("next").onclick = () => step(1);
byId("close").onclick = () => viewer.close();
viewer.onkeydown = event => {
  if (zoom.getAttribute("aria-pressed") === "true") {
    const direction = {ArrowLeft: [-80, 0], ArrowRight: [80, 0], ArrowUp: [0, -80], ArrowDown: [0, 80]}[event.key];
    if (direction) {
      event.preventDefault();
      viewport.scrollBy(...direction);
    }
    return;
  }
  if (event.key === "ArrowLeft") step(-1);
  if (event.key === "ArrowRight") step(1);
};
function toggleZoom(x, y) {
  const enlarge = zoom.getAttribute("aria-pressed") !== "true";
  zoom.setAttribute("aria-pressed", String(enlarge));
  if (enlarge) {
    viewport.scrollLeft = x * fullImage.offsetWidth - viewport.clientWidth / 2;
    viewport.scrollTop = y * fullImage.offsetHeight - viewport.clientHeight / 2;
  }
}
zoom.onclick = () => toggleZoom(0.5, 0.5);
fullImage.onclick = event => {
  const box = fullImage.getBoundingClientRect();
  toggleZoom((event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height);
};
viewport.onclick = event => {
  if (event.target === viewport) viewer.close();
};

const menu = byId("menu");
const navigation = byId("navigation");
const menuOpen = () => menu.getAttribute("aria-expanded") === "true";
menu.onclick = () => {
  menu.setAttribute("aria-expanded", String(!menuOpen()));
  if (menuOpen()) navigation.querySelector("a").focus();
};
function dismissMenu(event) {
  if (menuOpen() && !menu.contains(event.target)) menu.setAttribute("aria-expanded", "false");
}
document.addEventListener("click", dismissMenu);
document.addEventListener("focusin", event => {
  if (!navigation.contains(event.target)) dismissMenu(event);
});
document.addEventListener("keydown", event => {
  if (event.key === "Escape" && menuOpen()) {
    menu.setAttribute("aria-expanded", "false");
    menu.focus();
  }
});
