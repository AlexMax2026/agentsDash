import { lazy, Suspense, useEffect, useState } from "react";
import { AnnualPage } from "./pages/annual/AnnualPage";
import { dismissStarPrompt, repository, starPromptDueAt, useAnnualDay } from "./shared/annual";
import { openExternal } from "./shared/bridge";
import { HistoryPage } from "./pages/history/HistoryPage";
import { ModelPage } from "./pages/model/ModelPage";
import { MonitorPage } from "./pages/monitor/MonitorPage";
import { NetworkPage } from "./pages/network/NetworkPage";
import { OverviewPage } from "./pages/overview/OverviewPage";
import { SessionsPage } from "./pages/sessions/SessionsPage";
import { SettingsPage } from "./pages/settings/SettingsPage";
import { UsagePage } from "./pages/usage/UsagePage";
import { BottomHintBanner, TopBanners } from "./shared/components/Banners";
import { CapturePanel } from "./shared/components/CapturePanel";
import { Footer } from "./shared/components/Footer";
import { ActionSlot } from "./shared/components/PageActions";
import { Sidebar } from "./shared/components/Sidebar";
import { Confirm } from "./shared/components/Sheet";
import { Toolbar } from "./shared/components/Toolbar";
import { TraceSheet } from "./shared/components/TraceSheet";
import { limitContextMenu } from "./shared/frame";
import { useSoftwareUpdate } from "./shared/softwareUpdate";
import { AppProvider, useApp, type QuitQuestion } from "./shared/state";

const ResourcesPage = lazy(() => import("./pages/resources/ResourcesPage").then(page => ({ default: page.ResourcesPage })));

const QUIT: Record<QuitQuestion, { title: string; children: string }> = {
  export: {
    title: "Quit agentsDash and stop the export?",
    children: "The export has not finished, so its file will not be saved.",
  },
  gateway: {
    title: "Quit agentsDash and stop the gateway?",
    children:
      "Apps connected through the local gateway will lose their connection. Close the window instead to keep it running.",
  },
};

function StarPrompt() {
  const { windowVisible, windowFocused, setProblem, problem, quitQuestion, page } = useApp();
  const [state, setState] = useState<"waiting" | "open" | "closed">("waiting");
  useEffect(() => {
    if (!windowVisible && state === "open") setState("closed");
    if (state !== "waiting" || !windowVisible || !windowFocused) return;
    const due = starPromptDueAt();
    if (due === null) return;
    let timer: number;
    let observer: MutationObserver | undefined;
    const check = () => {
      const remaining = due - Date.now();
      if (remaining > 0) {
        timer = window.setTimeout(check, Math.min(remaining, 2_147_483_647));
        return;
      }
      // Sheets are portals on the body. Annual also has native dialogs inside its frame.
      const annual = document.querySelector<HTMLIFrameElement>('iframe[title="Annual"]')?.contentDocument;
      const dialog = annual?.querySelector("dialog[open]");
      if (document.querySelector(".modal-backdrop") || dialog) {
        observer ??= new MutationObserver(check);
        observer.observe(document.body, { childList: true });
        if (dialog) observer.observe(dialog, { attributes: true, attributeFilter: ["open"] });
        return;
      }
      setState("open");
    };
    check();
    return () => {
      clearTimeout(timer);
      observer?.disconnect();
    };
  }, [state, windowVisible, windowFocused, page]);

  if (state !== "open" || !windowVisible || problem || quitQuestion) return null;
  const remember = () => {
    try {
      dismissStarPrompt();
    } catch (error) {
      setProblem(String(error));
    }
  };
  return (
    <Confirm title="Enjoying agentsDash?" action="Star on GitHub" close={() => setState("closed")}
      secondary={{ label: "Never ask again", act: remember }}
      act={() => {
        remember();
        void openExternal(repository).catch(error => setProblem(String(error)));
      }}>
      A star on GitHub helps other people discover agentsDash.
    </Confirm>
  );
}

function Shell() {
  const {
    page, navigate,
    problem,
    setProblem,
    quitQuestion,
    setQuitQuestion,
    quit,
  } = useApp();
  const annualDay = useAnnualDay();
  const updates = useSoftwareUpdate();
  useEffect(() => {
    if (page === "annual" && annualDay === null) navigate("history");
  }, [annualDay, navigate, page]);
  const [actions, setActions] = useState<HTMLDivElement | null>(null);
  const [exportScope, setExportScope] = useState<string | null>(null);

  return (
    <div className="app-shell" onContextMenu={limitContextMenu}>
      <Sidebar annual={annualDay !== null} updateAvailable={updates?.available} />
      <div className="dashboard-body">
        <ActionSlot.Provider value={actions}>
          <Toolbar actionsRef={setActions} exportScope={exportScope} />
          <div className="hairline" />
          <TopBanners />

          <div className="report-viewport">
            <main className="page">
              {page === "overview" && <OverviewPage />}
              {page === "monitor" && <MonitorPage />}
              {page === "sessions" && <SessionsPage onExportScope={setExportScope} />}
              {page === "model" && <ModelPage />}
              {page === "usage" && <UsagePage />}
              {page === "history" && <HistoryPage />}
              {page === "annual" && annualDay !== null && <AnnualPage day={annualDay} />}
              {page === "network" && <NetworkPage />}
              {page === "resources" && <Suspense fallback={<div className="blank secondary">Opening Resource…</div>}>
                <ResourcesPage />
              </Suspense>}
              {page === "settings" && <SettingsPage updates={updates} />}
            </main>
          </div>

          <div className="hairline" />
          <BottomHintBanner />
          <Footer />
        </ActionSlot.Provider>
      </div>

      <TraceSheet />
      <CapturePanel />
      <StarPrompt />

      {problem && (
        <Confirm title="Local monitor" action="Close" close={() => setProblem(null)}>
          {problem}
        </Confirm>
      )}
      {quitQuestion && (
        <Confirm {...QUIT[quitQuestion]} action="Quit" act={() => quit(quitQuestion)} close={() => setQuitQuestion(null)} />
      )}
    </div>
  );
}

export default function App() {
  return (
    <AppProvider>
      <Shell />
    </AppProvider>
  );
}
