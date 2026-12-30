import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "../icons";
import { useApp } from "../state";

/**
 * The search of the page. The toolbar opens it on demand. With `fixed`, the page has its own place for it.
 * `immediate` filters the rows that are already loaded. Otherwise Return starts the search.
 */
export function PageSearch({
  prompt,
  immediate,
  fixed = false,
}: {
  prompt: string;
  immediate: boolean;
  fixed?: boolean;
}) {
  const { page, search, setSearch } = useApp();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(search);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => setDraft(search), [search, page]);
  useEffect(() => setOpen(false), [page]);
  useEffect(() => {
    if (open) field.current?.focus();
  }, [open]);

  const start = useCallback(() => {
    setOpen(true);
    field.current?.focus();
  }, []);
  const clear = () => {
    setDraft("");
    setSearch("");
    setOpen(false);
  };

  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "k") return;
      event.preventDefault();
      start();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [start]);

  if (!fixed && !open && !search && !draft) {
    return (
      <button className="tool" title="Search this page  Ctrl+K" aria-label="Search this page" onClick={start}>
        <Icon name="magnifyingglass" size={14} />
      </button>
    );
  }
  const waits = !immediate && draft.trim() !== search;
  return (
    <div className="page-search" title={immediate ? prompt : "Press Enter to search this page"}>
      <button aria-label="Search this page" onClick={start}>
        <Icon name="magnifyingglass" size={14} />
      </button>
      <input
        ref={field}
        value={draft}
        placeholder={prompt}
        aria-label={prompt}
        onChange={(event) => {
          setDraft(event.target.value);
          if (immediate || !event.target.value) setSearch(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") setSearch(draft.trim());
          if (event.key !== "Escape") return;
          event.preventDefault();
          clear();
        }}
        onBlur={() => {
          if (!draft && !search) setOpen(false);
        }}
      />
      {waits && (
        <button title="Press Enter to search" aria-label="Search" onClick={() => setSearch(draft.trim())}>
          <Icon name="return" size={13} />
        </button>
      )}
      {fixed && !draft ? (
        <button onClick={start}>Ctrl+K</button>
      ) : (
        <button aria-label="Clear search" onClick={clear}>
          <Icon name="xmark.circle.fill" size={14} />
        </button>
      )}
    </div>
  );
}
