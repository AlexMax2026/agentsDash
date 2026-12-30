import { Fragment, useEffect, useState } from "react";
import { Icon } from "../icons";
import { usePopup } from "../popup";
import { AGENT_ORDER, agentName, shortModelName } from "../rules";
import { useApp } from "../state";
import type { PageFilterState } from "../types";
import { Segments } from "./Controls";
import { CONTENT_CLASSES } from "./MixRing";
import { Fits } from "./RangePicker";

type CatalogField = "project" | "model" | "window" | "content";
type Field = "app" | CatalogField | "direction" | "session";

const NAMES: Record<Field, string> = {
  app: "Agent",
  project: "Project",
  model: "Model",
  window: "Window",
  content: "Content",
  direction: "Direction",
  session: "Session",
};
const DIRECTIONS = [["", "Both"], ["Sent", "Sent"], ["Received", "Received"]] as const;

const display = (field: Field, value: string) =>
  field === "model" ? shortModelName(value) : field === "app" ? agentName(value) : value;
const everything = (field: CatalogField) => `All ${field}${field === "content" ? "" : "s"}`;

function fieldsOf(page: string, gateway: boolean): Field[] {
  if (page === "network") return gateway ? ["app", "model", "session"] : ["app"];
  if (page === "model") return ["app", "project"];
  const report: Field[] = ["app", "project", "model"];
  return page === "sessions" ? [...report, "window", "content", "direction"] : report;
}

export function FilterPanel() {
  const { page, view, filters, gatewayFields, setGatewayFields, selectFilter, clearFilters } = useApp();
  const { open, setOpen, root } = usePopup(page);
  const [catalog, setCatalog] = useState<CatalogField | null>(null);
  const network = page === "network";
  const fields = fieldsOf(page, network && view.networkTab === "Gateway traffic");

  useEffect(() => {
    if (!open) setCatalog(null);
  }, [open]);
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || !event.shiftKey || event.key.toLowerCase() !== "f") return;
      event.preventDefault();
      setOpen((shown) => !shown);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [setOpen]);

  const valueOf = (field: Field) =>
    network && (field === "model" || field === "session")
      ? gatewayFields[field]
      : field === "session"
        ? ""
        : filters[field];
  const active = fields
    .filter(valueOf)
    .map((field) => (field === "window" ? "Window " : "") + display(field, valueOf(field)));
  const more = active.length > 2 ? ` +${active.length - 2}` : "";
  const label = active.length ? active.slice(0, 2).join(" · ") + more : "Filter";

  const control = (field: Field) => {
    if (field === "app") {
      return (
        <Segments
          label={NAMES.app}
          items={["", ...AGENT_ORDER].map((app) => [app, app ? agentName(app) : "All"] as const)}
          value={filters.app}
          onChange={(app) => selectFilter("app", app)}
        />
      );
    }
    if (field === "direction") {
      return (
        <Segments
          label={NAMES.direction}
          items={DIRECTIONS}
          value={filters.direction}
          onChange={(direction) => selectFilter("direction", direction)}
        />
      );
    }
    if (field === "session" || (network && field === "model")) {
      return (
        <input
          placeholder={`Exact ${field} ID`}
          aria-label={`Exact ${field} ID`}
          value={gatewayFields[field]}
          onChange={(event) => setGatewayFields({ ...gatewayFields, [field]: event.target.value })}
        />
      );
    }
    const value = filters[field];
    return (
      <button
        className={"catalog-button" + (value ? " aqua" : "")}
        title={value || everything(field)}
        onClick={() => setCatalog(catalog === field ? null : field)}
      >
        <span className="cut">{value ? display(field, value) : everything(field)}</span>
        <Icon name="chevron.down" size={11} />
      </button>
    );
  };

  return (
    <div className={"report-filter" + (active.length ? " applied" : "")} ref={root}>
      <button
        className="tool"
        aria-label={active.length ? "Filter, " + active.join(", ") : "Filter"}
        aria-expanded={open}
        title={active.join(" · ") || "Filter this page  Ctrl+Shift+F"}
        onClick={() => setOpen(!open)}
      >
        <Icon name="line.3.horizontal.decrease" size={14} />
        <span className="cut">
          <Fits wide={label} narrow={active.length ? String(active.length) : ""} />
        </span>
      </button>
      {active.length > 0 && (
        <button className="clear" title="Clear filters" aria-label="Clear filters" onClick={clearFilters}>
          <Icon name="xmark" size={11} />
        </button>
      )}
      {open && (
        <div className="report-popup filter-panel">
          {fields.map((field) => (
            <Fragment key={field}>
              {field === "window" && <div className="hairline" />}
              <div className="filter-line">
                <span className="secondary">{NAMES[field]}</span>
                {control(field)}
              </div>
            </Fragment>
          ))}
          <div className="filter-note hint">
            <span>
              {page === "sessions"
                ? "Content and direction filter logged bytes. Linked requests keep all tokens."
                : "Applies to this page only."}
            </span>
            {active.length > 0 && (
              <button className="aqua" onClick={clearFilters}>
                Clear
              </button>
            )}
          </div>
          {catalog && <CatalogList field={catalog} onClose={() => setCatalog(null)} />}
        </div>
      )}
    </div>
  );
}

function CatalogList({ field, onClose }: { field: CatalogField; onClose: () => void }) {
  const { catalog, filters, selectFilter } = useApp();
  const [term, setTerm] = useState("");
  useEffect(() => setTerm(""), [field]);
  const choose = (value: string) => {
    selectFilter(field, value);
    onClose();
  };
  const all = optionsOf(field, filters, catalog);
  const options = all.filter((value) =>
    `${value} ${display(field, value)}`.toLowerCase().includes(term.trim().toLowerCase()),
  );
  return (
    <div className="report-popup catalog-list">
      {field !== "content" && (
        <input
          autoFocus
          placeholder={`Find a ${field}`}
          aria-label={`Find a ${field}`}
          value={term}
          onChange={(event) => setTerm(event.target.value)}
        />
      )}
      <button onClick={() => choose("")}>
        <span>{everything(field)}</span>
        {!filters[field] && <Icon name="checkmark" size={13} />}
      </button>
      <div className="hairline" />
      <div className="catalog-scroll">
        {options.map((value) => {
          const label = display(field, value);
          return (
            <button key={value} title={value} onClick={() => choose(value)}>
              <span className="cut">{label}</span>
              {label !== value && <span className="hint cut">{value}</span>}
              {filters[field] === value && <Icon name="checkmark" size={13} />}
            </button>
          );
        })}
        {!options.length && (
          <div className="hint">
            {field === "window" && !all.length ? "No window ID reported" : "No matches"}
          </div>
        )}
      </div>
    </div>
  );
}

function optionsOf(
  field: CatalogField,
  filters: PageFilterState,
  catalog: ReturnType<typeof useApp>["catalog"],
): string[] {
  if (field === "content") return CONTENT_CLASSES.map(([name]) => name);
  const found = new Set<string>(filters[field] ? [filters[field]] : []);
  for (const row of catalog) {
    if (filters.app && row.app !== filters.app) continue;
    if (field !== "project" && filters.project && row.project !== filters.project) continue;
    if (row[field]) found.add(row[field]);
  }
  return [...found].sort((a, b) => a.localeCompare(b));
}
