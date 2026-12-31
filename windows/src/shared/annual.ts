import { useEffect, useState } from "react";

export const repository = "https://github.com/AlexMax2026/agentsDash";
const STAR_PROMPT = "agentsdash.windows.starPrompt";
const DAY_MS = 24 * 60 * 60 * 1000;

// The shell and successful Annual exports share one invitation preference.
export function starPromptDismissed() {
  try {
    return localStorage.getItem(STAR_PROMPT) === "dismissed";
  } catch {
    return false;
  }
}

export function dismissStarPrompt() {
  localStorage.setItem(STAR_PROMPT, "dismissed");
}

export function starPromptDueAt(): number | null {
  if (starPromptDismissed()) return null;
  try {
    const first = Number(localStorage.getItem(STAR_PROMPT));
    if (Number.isSafeInteger(first) && first > 0) return first + DAY_MS;
    const now = Date.now();
    localStorage.setItem(STAR_PROMPT, String(now));
    return now + DAY_MS;
  } catch {
    // Do not invite users if we cannot persist their choice.
    return null;
  }
}

export function annualYear(now: Date): number | null {
  if (now.getMonth() === 11 && now.getDate() >= 25) return now.getFullYear();
  if (now.getMonth() === 0 && now.getDate() <= 7) return now.getFullYear() - 1;
  return null;
}

// Recheck after sleep and at local midnight, including 23- and 25-hour days.
export function useAnnualDay() {
  const today = () => new Date().setHours(0, 0, 0, 0);
  const [day, setDay] = useState(today);
  useEffect(() => {
    let timer: number;
    const check = () => {
      clearTimeout(timer);
      setDay(today());
      const tomorrow = new Date().setHours(24, 0, 0, 0);
      timer = window.setTimeout(check, Math.max(1, tomorrow - Date.now()));
    };
    check();
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, []);
  return annualYear(new Date(day)) == null ? null : day;
}
