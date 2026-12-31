"use strict";
const AnnualView = (() => {
  const $ = selector => document.querySelector(selector);
  const segments = (label,items,current) => `<div class="segments" role="group" aria-label="${label}">${items.map(([id,name]) =>
    `<button data-value="${id}" aria-pressed="${id===current}">${name}</button>`).join("")}</div>`;
  const editions = ["Canopy","Orbit","Press"];
  let settings, data, year, historyURL, save;
  const editionLabel = id => "ABC"[editions.indexOf(id)]+" · "+tr(AnnualArt.themes[id].name,id);
  const tr = (zh,en) => settings.zh ? zh : en;
  const starLabel = () => tr("去 GitHub 点 Star","Star on GitHub");

  function notes() {
    const soane = '<a href="https://www.soane.org/collections/research-library-and-archive" target="_blank" rel="noopener">'+tr("约翰·索恩爵士博物馆","Sir John Soane’s Museum")+'</a>';
    const trinity = '<a href="https://www.tcd.ie/library/old-library/" target="_blank" rel="noopener">'+tr("都柏林圣三一学院图书馆长厅","Trinity College Dublin’s Long Room")+'</a>';
    const ratio = '<a href="https://help.openai.com/en/articles/4936856-understanding-and-counting-tokens" target="_blank" rel="noopener">OpenAI</a>';
    return `<dialog class="method-sheet" aria-labelledby="method-title">
      <form method="dialog"><button class="command">${tr("关闭","Close")}</button></form>
      <h2 id="method-title">${tr("统计与换算","About these numbers")}</h2>
      <p>${tr("汇总 History 中本机与已同步完成的设备。同一会话可能使用多个模型。模型按 Token 数显示前九名，项目显示前五名。活跃时间按分钟去重，多个会话或设备重合只计一次。消息热力图按本地时间统计，日志字节不等于网络流量。",
        "Includes this computer and complete History copies. History counts one session toward each model it used. Rankings show the top nine models and five projects by token count. Overlapping active minutes count once across sessions and devices. Messages use local time. Logged bytes measure content, excluding network overhead.")}</p>
      <p>${tr("日历按每日 Token 最多的模型着色，并列时分色。圆点表示有活动但没有 Token 用量。开发节奏仅统计本人消息，不含子代理。累计图与 History 一样，每周一根柱，标记达到各档用量的日期。峰值日按 Token 总量选择，工具按调用次数列出前四类。","Calendar colors show the leading model by daily tokens. Ties share a cell. A dot marks activity without tokens. Rhythm counts your messages, excluding subagents. As in History, each bar shows cumulative tokens through that week. Dots mark the dates each milestone was reached. The peak day is ranked by tokens and shows up to four tool categories by call count.")}</p>
      <p>${tr("输入包含缓存读取和写入。书籍换算扣除缓存读取，按","Input includes cache reads and writes. After subtracting cache reads, we use")} ${ratio}
        ${tr("的英文粗估比例，每 100 Token 约合 75 个英文单词。假设每本书 75,000 词。代码、图片、语言和重复内容都会影响估算，不能据此推断个人实际阅读量。","’s rough English estimate of 75 words per 100 tokens and assume 75,000 words per book. Code, images, language and repetition affect this comparison. It does not measure human reading.")}</p>
      <p>${soane} · ${tr("索恩藏书约 7,000 册","Soane’s collection of 7,000 books")}<br>${trinity} · ${tr("约 200,000 册","200,000 books")}</p>
      <p>${tr("导出仅含年报。默认隐藏项目名，不含会话原文、路径或账号。","Only the report is exported. Project names are hidden by default. Prompts, paths and accounts are excluded.")}</p>
    </dialog>`;
  }

  function inviteStar(title) {
    if ($(".star-sheet[open]")) return;
    const sheet = document.createElement("dialog");
    sheet.className = "star-sheet";
    sheet.lang = settings.zh ? "zh-CN" : "en";
    sheet.setAttribute("aria-labelledby","star-title");
    sheet.setAttribute("aria-describedby","star-description");
    sheet.innerHTML = `<h2 id="star-title">${title}</h2>
      <p id="star-description">${tr("如果 agentsDash 对你有帮助，欢迎在 GitHub 上给项目点个 Star。","If agentsDash has been helpful, consider giving the project a star on GitHub.")}</p>
      <div class="star-actions">
        <button class="command" autofocus>${tr("关闭","Close")}</button>
        <a class="command filled" href="${AnnualEditions.repo}" target="_blank" rel="noopener">★ ${starLabel()} ↗</a>
      </div>`;
    sheet.querySelector("button").onclick = sheet.querySelector("a").onclick = () => sheet.close();
    sheet.onclose = () => sheet.remove();
    // A native data refresh replaces the report while the invitation may still be open.
    document.body.append(sheet);
    sheet.showModal();
  }

  function download() {
    const status = $("#file-status"), button = $("#download"), {zh,edition} = settings;
    delete status.dataset.busy;
    button.disabled = true;
    status.textContent = tr("正在生成…","Exporting…");
    $("#poster").toBlob(async blob => {
      if (!blob) { button.disabled = false; status.textContent = tr("导出失败，请重试","Export failed. Retry."); return; }
      const name = `agentsDash-${year}-${zh?"zh":"en"}-${edition}.png`;
      try {
        const result = await save(blob,name);
        if (status.dataset.busy === "changed") return;
        if (result !== true && !result?.saved) { status.textContent = "1800 × 3900"; return; }
        status.textContent = save === browserSave ? tr("已开始下载","Download started") : tr("已导出 PNG","PNG exported");
        if (result.invite !== false) inviteStar(status.textContent);
      } catch {
        status.textContent = tr("导出失败，请重试","Export failed. Retry.");
      } finally { button.disabled = false; }
    },"image/png");
  }

  function update() {
    const canvas = $("#poster"), tip = $("#inspect"), scroll = $(".annual-scroll");
    const areas = AnnualPoster.paint(canvas,data,settings);
    if ($("#download").disabled) $("#file-status").dataset.busy = "changed";
    $("#file-status").textContent = "1800 × 3900";
    tip.hidden = true;
    for (const button of document.querySelectorAll("#page [data-value]"))
      button.setAttribute("aria-pressed",[settings.edition,settings.zh?"zh":"en"].includes(button.dataset.value));
    canvas.onpointermove = event => {
      const rect = canvas.getBoundingClientRect(), scale = 900/rect.width;
      const x = (event.clientX-rect.left)*scale, y = (event.clientY-rect.top)*scale;
      const hit = areas.find(a => x>=a.x && x<a.x+a.w && y>=a.y && y<a.y+a.h);
      tip.hidden = !hit;
      if (!hit) return;
      tip.textContent = hit.text;
      const page = $("#page").getBoundingClientRect();
      tip.style.left = Math.min(event.clientX-page.left+14,page.width-tip.offsetWidth-8)+"px";
      tip.style.top = (event.clientY+tip.offsetHeight+18>page.bottom ? event.clientY-page.top-tip.offsetHeight-10 : event.clientY-page.top+12)+"px";
    };
    scroll.onscroll = canvas.onpointerleave = () => tip.hidden = true;
  }

  function compare() {
    const sheet = document.createElement("dialog");
    sheet.className = "version-sheet";
    sheet.setAttribute("aria-labelledby","versions-title");
    sheet.innerHTML = `<header><h2 id="versions-title">${tr("选择年报设计","Choose a design")}</h2>
      <form method="dialog"><button class="command">${tr("关闭","Close")}</button></form></header>
      <div class="versions">${editions.map(id => `<button data-edition="${id}" aria-pressed="${id===settings.edition}">
        ${editionLabel(id)}<canvas width="540" height="1170" aria-hidden="true"></canvas></button>`).join("")}</div>`;
    $("#page").append(sheet);
    for (const button of sheet.querySelectorAll("[data-edition]")) {
      const edition = button.dataset.edition;
      AnnualPoster.paint(button.querySelector("canvas"),data,{...settings,edition});
      button.onclick = () => {
        settings.edition = edition;
        update();
        sheet.close();
      };
    }
    sheet.onclose = () => sheet.remove();
    sheet.showModal();
  }

  function draw() {
    const page = $("#page"), empty = !data?.sessions;
    const lang = settings.zh ? "zh" : "en";
    page.lang = settings.zh ? "zh-CN" : "en";
    document.title = tr("年度开发报告","Year in code")+" · agentsDash";
    const repo = AnnualEditions.repo;
    const actions = $(".page-actions");
    if (actions) actions.innerHTML = `<a class="release-link" href="${repo}" target="_blank" rel="noopener">${repo.slice(8)} ↗</a>`;
    const toolbar = `<div class="annual-tools">
      ${segments("Language",[["zh","中文"],["en","English"]],lang)}
      ${empty ? "" : `
      ${segments(tr("设计版本","Design"),editions.map(id=>[id,editionLabel(id)]),settings.edition)}
      <button class="command" id="compare">${tr("三版对比","Compare")}</button>
      <label><input type="checkbox" id="names" ${settings.names?"checked":""}>${tr("显示项目名","Project names")}</label>
      <button id="method" class="command">${tr("统计口径","Method")}</button>
      <span id="file-status" role="status"></span><button id="download" class="command filled">↓ ${tr("导出长图","Export PNG")}</button>`}
    </div>`;
    page.innerHTML = toolbar + (empty ? `<div class="annual-empty"><h3>${tr(year+" 年暂无会话记录","No sessions recorded in "+year)}</h3>
      <a href="${historyURL}">${tr("查看历史记录","View History")}</a></div>` :
      `<div class="annual-scroll" tabindex="0" aria-label="${tr("年度开发报告","Year in code")}">
        <div class="poster-page">
          <canvas id="poster" role="img" width="1800" height="3900"></canvas>
          <button id="poster-star" aria-haspopup="dialog" aria-label="${starLabel()}"></button>
          <a href="${repo}" aria-label="${repo}" target="_blank" rel="noopener"></a>
          <a class="repo-code" href="${repo}" aria-label="GitHub" target="_blank" rel="noopener"></a>
        </div>
      </div><div id="inspect" hidden></div>${notes()}`);
    $(".annual-tools").onclick = event => {
      const button = event.target.closest("button");
      if (!button) return;
      const {value} = button.dataset;
      if (value === "en" || value === "zh") {
        const top = $(".annual-scroll")?.scrollTop;
        settings.zh = value === "zh";
        draw();
        if (top) $(".annual-scroll").scrollTop = top;
        $(`[data-value="${value}"]`).focus({preventScroll:true});
      } else if (editions.includes(value)) {
        settings.edition = value;
        update();
      } else if (button.id === "compare") compare();
      else if (button.id === "download") download();
      else if (button.id === "method") $(".method-sheet").showModal();
    };
    if (empty) return;
    if (data.lost || data.totals.missing) {
      const warning = document.createElement("div");
      warning.className = "annual-warning";
      warning.textContent = tr("部分历史记录或用量缺失，年报仅统计已记录的数据。","Some activity or usage is missing. Totals cover recorded data only.");
      $(".annual-scroll").before(warning);
    }
    $("#poster-star").onclick = () => inviteStar(tr("支持 agentsDash","Support agentsDash"));
    $("#names").onchange = event => { settings.names = event.target.checked; update(); };
    update();
  }
  function browserSave(blob,name) {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href),30000);
    return true;
  }

  function show(report,editionYear,choice={},history="#history",saver=browserSave) {
    settings ??= {zh:choice.lang !== "en",names:false,
      edition:editions.includes(choice.edition) ? choice.edition : editions[0]};
    data = report;
    year = editionYear;
    historyURL = history;
    save = saver;
    const top = $(".annual-scroll")?.scrollTop;
    draw();
    if (top && $(".annual-scroll")) $(".annual-scroll").scrollTop = top;
  }
  return {show};
})();
