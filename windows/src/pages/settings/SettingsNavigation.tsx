import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useEscape } from "../../shared/escape";
import { Icon, type IconName } from "../../shared/icons";
import { agentName } from "../../shared/rules";
import { useApp, type ViewSelection } from "../../shared/state";

type Section = ViewSelection["settingsSection"];
type Destination = { section: Section; name: string; id?: string; terms?: string };
const categories: Record<Section, { title: string; icon: IconName }> = {
  general: { title: "General", icon: "slider.horizontal.3" },
  sources: { title: "Sources & history", icon: "externaldrive" },
  computers: { title: "Computers", icon: "desktopcomputer" },
  data: { title: "Data", icon: "externaldrive" },
};

function SourceStatus() {
  const { calibration, calibrating, sources, view: { calibrated }, hostState } = useApp();
  if (calibrating && calibration) {
    const { checked, found } = calibration;
    return <span className="aqua digits">{found ? Math.min(100, Math.round(100 * checked / found)) + "%" : "…"}</span>;
  }
  const issue = !calibrated || calibration?.phase === "interrupted" || calibration?.failures ||
    hostState?.compared?.missing || sources.some((source) => source.compared?.missing || source.failures || source.vaultGaps);
  const names = new Set(sources.filter(s => s.compared?.missing || s.failures || s.vaultGaps)
    .map(s => s.origin?.name).filter(Boolean));
  return issue ? (
    <span role="img" title={names.size ? "Check sources on " + [...names].join(", ") : "Check sources"} aria-label="Check sources">
      <Icon name="exclamationmark.triangle.fill" size={15} className="gold" />
    </span>
  ) : null;
}

export function SettingsNavigation({ section, select, showUpdates }: {
  showUpdates: boolean;
  section: Section;
  select: (section: Section, id?: string) => void;
}) {
  const { sources, openCapture } = useApp();
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const results = useRef<HTMLDivElement>(null);
  const sections = Object.keys(categories) as Section[];
  const several = sources.some(source => source.origin?.here === false);
  const entries: Destination[] = [
    { section: "general", id: "appearance-options", name: "Appearance", terms: "light dark theme" },
    { section: "general", id: "refresh", name: "Refresh interval", terms: "automatic update 1s 2s 3s 5s 10s" },
    { section: "general", id: "fields", name: "Event fields", terms: "inspector summary json" },
    { section: "general", id: "reset", name: "Reset view", terms: "saved views filters time ranges" },
    { section: "general", id: "startup", name: "Start with Windows", terms: "startup launch sign in background system tray" },
    ...(showUpdates ? [
      { section: "general" as const, id: "app-version", name: "Software Update", terms: "version check now download" },
      { section: "general" as const, id: "daily-updates", name: "Check for updates daily", terms: "automatic version release" },
    ] : []),
    { section: "general", id: "metrics", name: "System metrics", terms: "cpu gpu memory network monitoring" },
    ...sources.map((source, index) => ({
      section: "sources" as const, id: "log-" + index, name: [agentName(source.app), several && source.origin?.name].filter(Boolean).join(" · "), terms: "logs files sessions tokens missing usage scan",
    })),
    { section: "sources", id: "calibration", name: "History calibration", terms: "calibrate check files" },
    { section: "sources", id: "storage", name: "Local data folder", terms: "storage index path monitoring" },
    { section: "computers", id: "link", name: "Add a computer", terms: "pair code hostname sync tailscale firewall live steps" },
    { section: "data", id: "backup", name: "Daily backup", terms: "folder restore go back take over" },
  ];
  const phrase = query.trim().toLowerCase();
  const terms = phrase.split(/\s+/);
  const matches = (text: string) => terms.every((term) => text.toLowerCase().includes(term));
  const show = Boolean(phrase) && open;
  const rank = (item: Destination) => item.name.toLowerCase().startsWith(phrase) ? 0 : matches(item.name) ? 1 : 2;
  const items = !show ? [] : sections.flatMap<Destination>((section) => [
    { section, name: categories[section].title },
    ...entries.filter((entry) => entry.section === section),
  ]).filter((item) => matches([categories[item.section].title, item.name, item.terms].join(" ")))
    .sort((a, b) => rank(a) - rank(b));
  const capture = show && matches("capture approvals recording gateway rules storage retention dev");
  const clear = () => {
    setQuery("");
    setOpen(false);
  };
  useEscape(show, () => { clear(); input.current?.focus(); });
  useEffect(() => {
    const find = (event: globalThis.KeyboardEvent) => {
      if (!event.ctrlKey || event.key.toLowerCase() !== "k" || document.querySelector(".modal-backdrop")) return;
      event.preventDefault();
      input.current?.focus();
      input.current?.select();
    };
    window.addEventListener("keydown", find);
    return () => window.removeEventListener("keydown", find);
  }, []);

  function move(event: KeyboardEvent<HTMLDivElement>, list: HTMLButtonElement[], vertical: boolean) {
    if (event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    const index = list.indexOf(event.target as HTMLButtonElement);
    if (event.key === "Enter" && event.target === input.current) {
      event.preventDefault();
      list[0]?.click();
      return;
    }
    const keys: Record<string, number> = vertical
      ? { ArrowUp: (index < 0 ? 0 : index) - 1, ArrowDown: index + 1 }
      : { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: list.length - 1 };
    if (keys[event.key] == null || !list.length) return;
    event.preventDefault();
    const next = list[(keys[event.key] + list.length) % list.length];
    next.focus();
    if (!vertical) next.click();
  }

  const openRules = () => { clear(); openCapture("Capture"); };
  return (
    <div className="settings-nav">
      <div className="segments" role="group" aria-label="Settings categories"
        onKeyDown={(event) => move(event, Array.from(event.currentTarget.querySelectorAll("button")), false)}>
        {sections.map((key) => (
          <button key={key} aria-pressed={section === key} aria-controls="settings-content"
            onClick={() => { clear(); select(key); }}>
            {categories[key].title}
            {key === "sources" && <SourceStatus />}
          </button>
        ))}
      </div>
      <button className="tool capture-link" aria-label="Capture & approvals" title="Capture & approvals" onClick={openRules}>
        <Icon name="shield" size={16} /><span>Capture &amp; approvals</span><Icon name="arrow.up.right" size={11} />
      </button>
      <div className="find-settings"
        onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}
        onKeyDown={(event) => { if (show && results.current) move(event, Array.from(results.current.querySelectorAll("button")), true); }}>
        <div className="page-search">
          <Icon name="magnifyingglass" size={15} />
          <input ref={input} placeholder="Search settings" aria-label="Search settings"
            aria-controls="settings-results" value={query} onFocus={() => setOpen(true)}
            onClick={() => setOpen(true)} onChange={(event) => { setQuery(event.target.value); setOpen(true); }} />
          {query ? (
            <button aria-label="Clear search" onClick={() => { clear(); input.current?.focus(); }}>
              <Icon name="xmark.circle.fill" size={15} />
            </button>
          ) : <kbd>Ctrl+K</kbd>}
        </div>
        <div hidden={!show} className="glass-panel" id="settings-results" ref={results} aria-label="Search results">
          {items.map(({ section, id, name }) => (
            <button key={id ?? section} onClick={() => { clear(); select(section, id); }}>
              <Icon name={categories[section].icon} />
              <span>{name}{id && <small>{categories[section].title}</small>}</span>
            </button>
          ))}
          {capture && (
            <button onClick={openRules}><Icon name="shield" />Capture &amp; approvals<Icon name="arrow.up.right" /></button>
          )}
          {show && !items.length && !capture && <p className="hint" role="status">No matching settings</p>}
        </div>
      </div>
    </div>
  );
}
