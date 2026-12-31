"use strict";

const byId = id => document.getElementById(id);
const preview = releases[0]?.preview === true;
const locale = new URLSearchParams(location.search).get("lang");
const chinese = locale === "zh" || (preview && locale !== "en");
const t = (en, zh) => chinese ? zh : en;
if (chinese) {
  document.documentElement.lang = "zh-CN";
  document.title = "agentsDash · 编程助手会话监控";
  byId("language").lang = "en";
  document.querySelectorAll("[data-zh]").forEach(node => node.textContent = node.dataset.zh);
  document.querySelectorAll("#install a[rel=noreferrer]").forEach(a => a.href = a.href.replace("/en-us/", "/zh-cn/"));
  document.querySelectorAll("[data-label-zh]").forEach(node => node.setAttribute("aria-label", node.dataset.labelZh));
  document.querySelectorAll("[data-alt-zh]").forEach(img => img.alt = img.dataset.altZh);
  const sample = byId("annual-sample");
  const poster = sample.querySelector("img");
  sample.href = poster.src = "annual-zh.png";
}

function updateLanguageLink() {
  const params = new URLSearchParams({lang: t("zh", "en")});
  if (location.hash === "#install") {
    const tab = document.querySelector('#install [data-platform][aria-pressed="true"]');
    if (tab) params.set("platform", tab.dataset.platform);
  }
  byId("language").href = "?" + params + location.hash;
}
updateLanguageLink();
window.addEventListener("hashchange", updateLanguageLink);

const motion = window.matchMedia("(prefers-reduced-motion: no-preference)");
const art = document.querySelector(".art");
const motionButton = byId("motion");
motionButton.hidden = false;
motionButton.onclick = () => {
  const paused = art.classList.toggle("paused");
  motionButton.setAttribute("aria-label", paused ? t("Play animation", "播放动画") : t("Pause animation", "暂停动画"));
  resetTilt();
};

function resetTilt() {
  art.style.removeProperty("--pitch");
  art.style.removeProperty("--yaw");
}
art.addEventListener("pointermove", event => {
  if (event.pointerType !== "mouse" || !motion.matches || art.classList.contains("paused")) return;
  const rect = art.getBoundingClientRect();
  art.style.setProperty("--pitch", (0.5 - (event.clientY - rect.top) / rect.height) * 18 + "deg");
  art.style.setProperty("--yaw", ((event.clientX - rect.left) / rect.width - 0.5) * 22 + "deg");
});
art.addEventListener("pointerleave", resetTilt);
motion.addEventListener("change", resetTilt);

if (window.IntersectionObserver) {
  // Leave content visible by default, including when a QR code jumps straight to a download.
  const observer = new window.IntersectionObserver(entries => {
    for (const entry of entries) {
      if (entry.target === art) {
        art.classList.toggle("offscreen", !entry.isIntersecting);
      } else if (entry.isIntersecting) {
        if (motion.matches) entry.target.classList.add("arrived");
        observer.unobserve(entry.target);
      }
    }
  });
  observer.observe(art);
  document.querySelectorAll(".shot, .annual-copy, #annual-sample, .platforms article, .info h2").forEach(node => observer.observe(node));
}

const shots = [...document.querySelectorAll(".shot")];
const viewer = byId("viewer");
const zoom = byId("zoom");
const fullImage = byId("view-image");
const viewport = fullImage.parentElement;
let selected = 0;
function showScreen(index) {
  selected = index;
  const shot = shots[index];
  const image = shot.querySelector("img");
  zoom.setAttribute("aria-pressed", "false");
  fullImage.src = image.src;
  fullImage.alt = image.alt;
  byId("view-title").textContent = shot.querySelector(".shot-label").textContent.trim();
  byId("original").href = shot.href;
}
function step(offset) {
  showScreen((selected + offset + shots.length) % shots.length);
  if (motion.matches) {
    fullImage.animate([{opacity: .55, transform: "translateX(" + offset * 24 + "px)"}, {opacity: 1, transform: "none"}],
      {duration: 240, easing: "ease-out"});
  }
}
shots.forEach((shot, index) => shot.addEventListener("click", event => {
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  showScreen(index);
  viewer.showModal();
}));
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
