import { Fragment, useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useEscape } from "../escape";
import { pressTitleBar } from "../frame";
import { Icon, type IconName } from "../icons";
import { useApp } from "../state";
import type { PageId } from "../types";

export const PAGES: { id: PageId; title: string; icon: IconName; group?: string }[] = [
  { id: "overview", title: "Overview", icon: "square.grid.2x2", group: "Workspace" },
  { id: "monitor", title: "Monitor", icon: "speedometer" },
  { id: "sessions", title: "Sessions", icon: "point.3.connected.trianglepath.dotted" },
  { id: "model", title: "Model", icon: "cpu", group: "Analytics" },
  { id: "usage", title: "Usage", icon: "chart.xyaxis.line" },
  { id: "history", title: "History", icon: "calendar" },
  { id: "annual", title: "Annual", icon: "sparkles" },
  { id: "network", title: "Network", icon: "globe", group: "Tools" },
  { id: "resources", title: "Resource", icon: "memorychip" },
  { id: "settings", title: "Settings", icon: "gearshape" },
];
export const titleOf = (page: PageId) => PAGES.find((entry) => entry.id === page)!.title;

// With no saved choice, leave the report its full width.
const narrowWindow = () => document.documentElement.clientWidth < 940 + 144;
const COLLAPSED_KEY = "agentsdash.windows.sidebar.collapsed";

function savedRail() {
  try {
    const value = localStorage.getItem(COLLAPSED_KEY);
    if (value === "true" || value === "false") return value === "true";
  } catch {
    // Use the automatic layout when storage is unavailable.
  }
}

function moveFocus(event: KeyboardEvent<HTMLElement>) {
  const items = Array.from(event.currentTarget.querySelectorAll("button"));
  const index = items.indexOf(event.target as HTMLButtonElement);
  const next = { ArrowUp: index - 1, ArrowDown: index + 1, Home: 0, End: items.length - 1 }[event.key];
  if (next == null) return;
  event.preventDefault();
  items[(next + items.length) % items.length].focus();
}

export function Sidebar({ annual, updateAvailable }: { annual: boolean; updateAvailable?: boolean }) {
  const { page, hostState, navigate, updateView } = useApp();
  const [narrow, setNarrow] = useState(narrowWindow);
  const [collapsed, setCollapsed] = useState(savedRail);
  const [peek, setPeek] = useState(false);
  const sidebar = useRef<HTMLDivElement>(null);
  const rail = collapsed ?? narrow;
  const expanded = !rail || peek;
  const label = rail ? "Pin sidebar" : "Collapse sidebar";
  const needs = hostState?.attention ?? 0;
  const missing = (hostState?.compared?.missing ?? 0) > 0;
  const settingsLabel = "Settings" + (missing ? " · Usage is missing" : "") + (updateAvailable ? " · Update available" : "");
  const openSettings = useCallback(() => {
    if (updateAvailable) {
      updateView({ settingsSection: "general" });
      // General may already be open and scrolled past the release.
      document.getElementById("software-update")?.scrollIntoView({ block: "nearest" });
    }
    navigate("settings");
  }, [navigate, updateAvailable, updateView]);
  const switchSidebar = useCallback(() => {
    setPeek(false);
    setCollapsed(!rail);
    try {
      localStorage.setItem(COLLAPSED_KEY, String(!rail));
    } catch {
      // Keep the preference for this window when storage is unavailable.
    }
  }, [rail]);

  useEffect(() => {
    const resize = () => setNarrow(narrowWindow());
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  useEffect(() => setPeek(false), [rail]);
  useEffect(() => {
    const keyDown = (event: globalThis.KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key === ",") {
        event.preventDefault();
        if (!event.repeat) openSettings();
        return;
      }
      if (!event.ctrlKey || event.shiftKey || event.altKey || event.key.toLowerCase() !== "b") return;
      if (document.querySelector(".modal-backdrop, dialog[open]")) return;
      event.preventDefault();
      if (!event.repeat) switchSidebar();
    };
    window.addEventListener("keydown", keyDown);
    return () => window.removeEventListener("keydown", keyDown);
  }, [openSettings, switchSidebar]);
  useEscape(peek, () => setPeek(false));
  useEffect(() => {
    if (!peek) return;
    const dismiss = (event: Event) => {
      if (!sidebar.current?.contains(event.target as Node)) setPeek(false);
    };
    const blur = () => setPeek(false);
    window.addEventListener("blur", blur);
    document.addEventListener("pointerdown", dismiss, true);
    document.addEventListener("focusin", dismiss);
    return () => {
      window.removeEventListener("blur", blur);
      document.removeEventListener("pointerdown", dismiss, true);
      document.removeEventListener("focusin", dismiss);
    };
  }, [peek]);

  return (
    <div className={`nav-column${rail ? " icon-rail" : ""}${peek ? " peek" : ""}`} ref={sidebar}
      onPointerLeave={() => setPeek(false)}>
      <div className="nav-head" onMouseDown={pressTitleBar}>
        <button aria-controls="navigation" aria-expanded={expanded} aria-label={label}
          aria-keyshortcuts="Control+B" title={label + "  Ctrl+B"} onClick={switchSidebar}>
          <Icon name="sidebar.left" size={18} weight={1.3} />
        </button>
        <strong>agentsDash</strong>
      </div>
      <nav id="navigation" aria-label="Pages" onKeyDown={moveFocus}
        onPointerEnter={(event) => {
          if (rail && !peek && event.pointerType === "mouse" && !event.buttons) setPeek(true);
        }}
      >
        {PAGES.filter(item => item.id !== "annual" || annual).map(({ id, title, group, icon }) => (
          <Fragment key={id}>
            {group && <div className="nav-heading">{group}</div>}
            <button
              className="tab"
              aria-current={id === page ? "page" : undefined}
              aria-label={id === "settings" ? settingsLabel : title}
              title={id === "settings" ? settingsLabel + "  Ctrl+," : undefined}
              onClick={() => {
                if (id === "settings" && updateAvailable) openSettings();
                else if (page !== id) navigate(id);
              }}
            >
              <Icon name={icon} size={18} weight={1.35} />
              <span className="nav-title">{title}</span>
              {id === "settings" && updateAvailable && <span className="badge update-count" aria-hidden="true">1</span>}
              {id === "settings" && missing && <span className="gap-dot" />}
              {id === "monitor" && needs > 0 && <span className="badge" title="Sessions needing attention">{needs}</span>}
            </button>
          </Fragment>
        ))}
      </nav>
    </div>
  );
}
