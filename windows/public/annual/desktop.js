"use strict";
// Native hosts send aggregates as data. No report text is evaluated as a script.
window.AnnualDesktop = (() => {
  const mac = window.webkit?.messageHandlers?.annual;
  let pending;
  function send(message,transfer=[]) {
    if (mac) return mac.postMessage(message);
    parent.postMessage(message,location.origin,transfer);
  }
  async function save(blob,name) {
    if (mac) {
      const png = await new Promise((resolve,reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result.split(",")[1]);
        reader.onerror = reject;
        reader.readAsDataURL(blob);
      });
      return send({action:"save",png,name});
    }
    if (pending) throw Error("Export already in progress");
    const png = await blob.arrayBuffer();
    return new Promise((resolve,reject) => {
      pending = {resolve,reject};
      send({action:"save",png,name},[png]);
    });
  }
  function render(report,light) {
    document.documentElement.classList.toggle("light",light);
    if (!report) return;
    if (!report.year) {
      document.querySelector("#page").replaceChildren();
      send({action:"history"});
      return;
    }
    const {year,dates} = report;
    const count = (Date.UTC(year+1,0,1)-Date.UTC(year,0,1))/86400000;
    report.dates = Array.from({length:count},(_,i)=>({
      date:new Date(year,0,i+1,12),sessions:0,tokens:0,models:0,bytes:0,minutes:0,...dates[i]
    }));
    AnnualView.show(report,year,{},"#history",save);
  }
  if (!mac) window.addEventListener("message",event => {
    if (event.origin!==location.origin || event.source!==parent) return;
    const message = event.data;
    if (message.action==="render") render(message.report,message.light);
    if (message.action==="saved" && pending) {
      if (message.error) pending.reject(Error("Save failed"));
      else pending.resolve(message.saved);
      pending = undefined;
    }
  });
  document.addEventListener("click",event => {
    const link = event.target.closest("a");
    if (!link) return;
    event.preventDefault();
    if (link.hash==="#history") send({action:"history"});
    else if (link.protocol==="https:") send({action:"open",url:link.href});
  });
  document.addEventListener("keydown",event => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase()==="r") {
      event.preventDefault();
      send({action:"refresh"});
    }
  });
  return {render};
})();
