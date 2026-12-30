import { useEffect, useState } from "react";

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
