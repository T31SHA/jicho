import type { SpendStatus } from "./bridge";

export interface SpendDisplay {
  spent: string;
  cap: string | null;
  percent: number;
  level: "normal" | "warning" | "danger";
}

/** Stable display and threshold logic for the monthly spend panel. */
export function spendDisplay(status: SpendStatus): SpendDisplay {
  const spent = Math.max(0, status.spentUsd);
  const cap = status.capUsd;
  const percent = cap !== null && cap > 0 ? Math.min(100, (spent / cap) * 100) : 0;
  return {
    spent: spent.toFixed(2),
    cap: cap === null ? null : cap.toFixed(2),
    percent,
    level: percent >= 100 ? "danger" : percent >= status.warnAt * 100 ? "warning" : "normal",
  };
}
