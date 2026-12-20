import type { AgentTask } from "../core/state";
import { State } from "../core/state";
import { onEvent } from "../core/bridge";
import { t } from "../i18n/i18n";

export function killSwitchMessage(count: number): string {
  return count > 0 ? t("Stopped all agents") : t("Nothing was running");
}

export function registerKillSwitchHandler(): void {
  void onEvent<number>("kill-switch-engaged", (count) => {
    State.noteMessage = killSwitchMessage(count);
    State.view = "note";
    State.notify();
  });
}

/** Agent pills, including one created for a session that was not declared. */
export function listedSessions(tasks: AgentTask[]): AgentTask[] {
  return tasks.filter((task) => task.source === "agent");
}

/** The hook v2 phase when the line carried one, otherwise the pill's own state. */
export function phaseText(task: { corePhase?: string; state: string }): string {
  const phase = task.corePhase?.trim();
  return phase ? phase : task.state;
}

/**
 * Two or more agent sessions get the list, and those pills leave the grid.
 * One agent session stays in the grid, including when it is not the focused pill.
 */
export function pillsBesideList<T extends { id: string; source: string }>(
  tasks: T[],
  focusId: string | null,
): { list: T[]; pills: T[] } {
  const sessions = tasks.filter((task) => task.source === "agent");
  const others = tasks.filter((task) => task.id !== focusId);
  if (sessions.length >= 2) {
    return { list: sessions, pills: others.filter((task) => task.source !== "agent").slice(0, 4) };
  }
  return { list: [], pills: others.slice(0, 4) };
}
