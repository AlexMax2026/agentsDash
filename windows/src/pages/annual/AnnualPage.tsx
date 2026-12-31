import { useEffect, useRef, useState } from "react";
import { repository, starPromptDismissed } from "../../shared/annual";
import { dispatch, openExternal, saveAnnual } from "../../shared/bridge";
import { FirstRead, UnreadIndex } from "../../shared/components/Blank";
import { PageActions } from "../../shared/components/PageActions";
import { useRead } from "../../shared/read";
import { NOTHING_READ, useApp } from "../../shared/state";

export function AnnualPage({ day }: { day: number }) {
  const { view, refresh, navigate, reportFooter, setProblem } = useApp();
  const { answer, issue } = useRead(
    String(day), () => dispatch<{ year: number | null }>(["annual"]),
    () => reportFooter(NOTHING_READ), 300,
  );
  const frame = useRef<HTMLIFrameElement>(null);
  const [ready, setReady] = useState(false);
  const light = view.theme === "Light";
  useEffect(() => {
    const receive = (event: MessageEvent) => {
      const child = frame.current?.contentWindow;
      if (!child || event.source !== child || event.origin !== location.origin) return;
      const message = event.data;
      switch (message?.action) {
        case "history": navigate("history"); break;
        case "refresh": refresh(); break;
        case "open":
          if (message.url?.startsWith("https://")) void openExternal(message.url).catch(e => setProblem(String(e)));
          break;
        case "save":
          if (!(message.png instanceof ArrayBuffer) || typeof message.name !== "string") break;
          void saveAnnual(message.png, message.name).then(
            saved => child.postMessage({
              action: "saved",
              saved: saved && starPromptDismissed() ? { saved: true, invite: false } : saved,
            }, location.origin),
            () => child.postMessage({ action: "saved", error: true }, location.origin),
          );
      }
    };
    window.addEventListener("message", receive);
    return () => window.removeEventListener("message", receive);
  }, [navigate, refresh, setProblem]);

  useEffect(() => {
    if (ready) frame.current?.contentWindow?.postMessage({ action: "render", report: answer, light }, location.origin);
  }, [ready, answer, light]);

  if (!answer) return issue ? <UnreadIndex reason={issue} /> : <FirstRead>Reading History…</FirstRead>;
  return <>
    <PageActions>
      <button className="command" onClick={() => void openExternal(repository).catch(e => setProblem(String(e)))}>
        {repository.slice(8)} ↗
      </button>
    </PageActions>
    <iframe ref={frame} title="Annual" src="/annual/index.html" onLoad={() => setReady(true)}
      style={{ width: "100%", height: "100%", display: "block", border: 0 }} />
  </>;
}
