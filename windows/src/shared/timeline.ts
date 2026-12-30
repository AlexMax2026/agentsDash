import { useEffect, useMemo, useRef, useState } from "react";
import { minutes } from "./format";
import type { PageId } from "./types";

type Timeline = "monitor" | "usage";
export const monitorRanges = [60, 120, 240, 480, 1440];
export const fullUsage = 11 * 1440;
export const usageRanges = [...monitorRanges, 4320, 10080, fullUsage];

export function boundRange(page: Timeline, value: number) {
  return page === "monitor"
    ? Math.min(1440, Math.max(1, value))
    : Math.min(fullUsage, Math.max(30, value));
}

export function shortRange(value: number): string {
  if (value > 1440) return Math.floor(value / 1440) + "d" + (value % 1440 ? " " + shortRange(value % 1440) : "");
  return value % 60 ? minutes(value) : value / 60 + "h";
}

export function rangeTitle(value: number, usage = false) {
  if (!value) return "All indexed";
  if (value > 1440) {
    const days = value % 1440 ? shortRange(value) : value / 1440 + " days";
    return usage ? days : "Last " + days;
  }
  const hours = value === 60 ? "1 hour" : value / 60 + " hours";
  if (usage) return value % 60 ? shortRange(value) : hours;
  if (value < 60) return value === 1 ? "Last minute" : "Last " + value + " minutes";
  return "Last " + (value === 60 ? "hour" : value % 60 ? shortRange(value) : hours);
}

/** How far a notch of the wheel zooms, in the steps of a pinch: a third more or a quarter less time. */
const NOTCH = 30;

// Preview on the display clock. Only commit a settled range to storage and the live reader.
export function useTimeline(page: PageId, saved: number, save: (value: number) => void) {
  const [root, attach] = useState<HTMLDivElement | null>(null);
  const [preview, setPreview] = useState<number | null>(null);
  const cancel = useRef(() => {});
  useEffect(() => {
    if (!root || (page !== "monitor" && page !== "usage")) return;
    let value = saved;
    let frame = 0;
    let timer = 0;
    let drag: { id: number; x: number; base: number } | null = null;
    let pinch: { distance: number; base: number } | null = null;
    const touches = new Map<number, PointerEvent>();
    const reset = () => {
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      frame = 0;
      value = saved;
      drag = pinch = null;
      touches.clear();
      setPreview(null);
    };
    cancel.current = reset;
    function settle() {
      clearTimeout(timer);
      timer = window.setTimeout(() => {
        const next = Math.round(value);
        reset();
        if (next !== saved) save(next);
      }, 140);
    }
    const zoom = (next: number) => {
      value = boundRange(page, next);
      clearTimeout(timer);
      if (!frame) frame = requestAnimationFrame(() => {
        frame = 0;
        setPreview(Math.round(value));
      });
      if (!drag && !pinch) settle();
    };
    const inside = (event: Event) => event.target instanceof Element
      && event.target.closest(".timeline-axis, .lane-track, .board-charts, .limit-chart");
    function wheel(e: WheelEvent) {
      // A scroll belongs to the page. Ctrl zooms, and a pinch arrives with Ctrl too.
      if (!e.ctrlKey || !e.deltaY || !inside(e)) return;
      e.preventDefault();
      if (drag || pinch) return;
      // One notch of a wheel is far longer than the steps of a pinch, and changes at least one minute.
      const notch = e.deltaMode !== 0 || Math.abs(e.deltaY) >= NOTCH;
      const scaled = value * Math.exp((notch ? NOTCH * Math.sign(e.deltaY) : e.deltaY) / 100);
      zoom(notch && Math.abs(scaled - value) < 1 ? value + Math.sign(e.deltaY) : scaled);
    }
    const distance = () => {
      const [a, b] = touches.values();
      return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    };
    function down(e: PointerEvent) {
      const area = inside(e);
      if (!area || e.button !== 0) return;
      if (e.pointerType === "touch") {
        touches.set(e.pointerId, e);
        if (touches.size === 2) pinch = { distance: Math.max(1, distance()), base: value };
      } else if (area.matches(".timeline-axis")) {
        drag = { id: e.pointerId, x: e.clientX, base: value };
      } else return;
      clearTimeout(timer);
      area.setPointerCapture?.(e.pointerId);
    }
    function move(e: PointerEvent) {
      if (drag?.id === e.pointerId) zoom(drag.base * 2 ** ((drag.x - e.clientX) / 160));
      if (touches.has(e.pointerId)) {
        touches.set(e.pointerId, e);
        if (pinch) zoom(pinch.base * pinch.distance / Math.max(1, distance()));
      }
    }
    function up(e: PointerEvent) {
      if (drag?.id !== e.pointerId && !touches.delete(e.pointerId)) return;
      drag = pinch = null;
      settle();
    }
    root.addEventListener("wheel", wheel, { passive: false });
    root.addEventListener("pointerdown", down);
    root.addEventListener("pointermove", move);
    root.addEventListener("lostpointercapture", up);
    root.addEventListener("pointerup", up);
    root.addEventListener("pointercancel", up);
    return () => {
      reset();
      root.removeEventListener("wheel", wheel);
      root.removeEventListener("pointerdown", down);
      root.removeEventListener("pointermove", move);
      root.removeEventListener("lostpointercapture", up);
      root.removeEventListener("pointerup", up);
      root.removeEventListener("pointercancel", up);
    };
  }, [page, root, saved, save]);
  return useMemo(() => ({
    attach, minutes: preview ?? saved,
    choose(value: number) { cancel.current(); save(value); },
  }), [preview, saved, save]);
}
