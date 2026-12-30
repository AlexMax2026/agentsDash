import { lazy, Suspense, useEffect, useState } from "react";
import { AnnualPage } from "./pages/annual/AnnualPage";
import { useAnnualDay } from "./shared/annual";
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
  useEffect(() => {
    if (page === "annual" && annualDay === null) navigate("history");
  }, [annualDay, navigate, page]);
  const [actions, setActions] = useState<HTMLDivElement | null>(null);
  const [exportScope, setExportScope] = useState<string | null>(null);

  return (
    <div className="app-shell" onContextMenu={limitContextMenu}>
      <Sidebar annual={annualDay !== null} />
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
              {page === "settings" && <SettingsPage />}
            </main>
          </div>

          <div className="hairline" />
          <BottomHintBanner />
          <Footer />
        </ActionSlot.Provider>
      </div>

      <TraceSheet />
      <CapturePanel />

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
