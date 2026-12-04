import type { AgentTask } from "../core/state";

/** Agent pills, including one created for a session that was not declared. */
export function listedSessions(tasks: AgentTask[]): AgentTask[] {
  return tasks.filter((task) => task.source === "agent");
}

/** The hook v2 phase when the line carried one, otherwise the pill's own state. */
export function phaseText(task: { corePhase?: string; state: string }): string {
  const phase = task.corePhase?.trim();
  return phase ? phase : task.state;
}
