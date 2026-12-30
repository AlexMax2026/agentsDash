import type { MouseEvent } from "react";
import { controlWindow } from "./bridge";

/** How far the pointer moves with the button held before the window follows, in pixels. */
const SLOP = 3;

/**
 * The free space of the toolbar is the title bar. A drag moves the window, and a double click maximizes it.
 *
 * The move starts with the pointer and not with the press. A tap on a touchpad is over before Windows can start a
 * move. The end of that move would never come, and the window would ignore every later drag.
 */
export function pressTitleBar(event: MouseEvent) {
  if (event.button !== 0 || (event.target as Element).closest("button, input, .menu, .report-popup")) return;
  // The focus stays in the page.
  event.preventDefault();
  if (event.detail === 2) {
    void controlWindow("toggleMaximize");
    return;
  }
  const { clientX, clientY } = event;
  const follow = (move: globalThis.MouseEvent) => {
    const held = move.buttons === 1;
    if (held && Math.hypot(move.clientX - clientX, move.clientY - clientY) < SLOP) return;
    end();
    if (held) void controlWindow("startDragging");
  };
  const end = () => {
    window.removeEventListener("mousemove", follow);
    window.removeEventListener("mouseup", end);
  };
  // The pointer can leave the toolbar before it has moved far enough.
  window.addEventListener("mousemove", follow);
  window.addEventListener("mouseup", end);
}

/** The menu of the browser reloads and prints the page. It opens only where it edits a field or copies a selection. */
export function limitContextMenu(event: MouseEvent) {
  const target = event.target as Element;
  const copies = !getSelection()!.isCollapsed && getComputedStyle(target).userSelect === "text";
  if (!copies && !target.matches("input, textarea")) event.preventDefault();
}
