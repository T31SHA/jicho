import type { ApprovalInfo } from "../core/state";

export type ApprovalRisk = "read" | "write" | "exec" | "network" | "destructive" | "secret";

export function pendingApprovals(state: { pendingApproval: ApprovalInfo | null; approvalQueue: ApprovalInfo[] }): ApprovalInfo[] {
  return [state.pendingApproval, ...state.approvalQueue].filter((x): x is ApprovalInfo => !!x && !x.questions);
}

export function approvalBadge(n: number): string {
  return n <= 0 ? "" : n > 9 ? "9+" : String(n);
}

// Display only: the engine's policy classification remains authoritative.
export function riskOf(tool: string, command: string): ApprovalRisk {
  const all = `${tool} ${command}`;
  if (/(~\/\.ssh|\.env\b|id_rsa|credentials)/i.test(all)) return "secret";
  if (/(\brm\s+-\w*(?:r\w*f|f\w*r)\b|git\s+push\b.*\s(?:-f|--force|--force-with-lease)\b|git\s+reset\s+--hard|\b(?:curl|wget)\b.*\|\s*(?:sh|bash)\b|\bmkfs\b|\bdd\b.*\bof=|chmod\s+-R\s+777|\bDROP\s+TABLE\b)/i.test(all)) return "destructive";
  const parts: string[] = [];
  let part = "", quote = "", escaped = false;
  for (const c of command) {
    if (escaped) { part += c; escaped = false; continue; }
    if (c === "\\" && quote !== "'") { part += c; escaped = true; continue; }
    if (quote) { part += c; if (c === quote) quote = ""; continue; }
    if (c === "'" || c === '"') { quote = c; part += c; continue; }
    if (";&|".includes(c)) { if (part.trim()) parts.push(part.trim()); part = ""; continue; }
    part += c;
  }
  if (part.trim()) parts.push(part.trim());
  const classify = (s: string, fallback: ApprovalRisk = "read"): ApprovalRisk => {
    if (/^(?:Read|Grep|Glob|LS)$/i.test(s.trim())) return "read";
    if (/^(?:Edit|Write|MultiEdit|apply_patch)$/i.test(s.trim())) return "write";
    if (/^(?:WebFetch|WebSearch|curl|wget)$/i.test(s.trim())) return "network";
    if (/^(?:Bash|Shell|run_shell_command|exec_command)$/i.test(s.trim())) return "exec";
    if (/(~\/\.ssh|\.env\b|id_rsa|credentials)/i.test(s)) return "secret";
    if (/(\brm\s+-\w*(?:r\w*f|f\w*r)\b|git\s+push\b[^;&|]*\s(?:-f|--force|--force-with-lease)\b|git\s+reset\s+--hard|\b(?:curl|wget)\b[^;&|]*\|\s*(?:sh|bash)\b|\bmkfs\b|\bdd\b[^;&|]*\bof=|chmod\s+-R\s+777|\bDROP\s+TABLE\b)/i.test(s)) return "destructive";
    if (/\b(?:WebFetch|WebSearch|curl|wget)\b/i.test(s)) return "network";
    if (/\b(?:Edit|Write|MultiEdit|apply_patch)\b/i.test(s)) return "write";
    if (/\b(?:Read|Grep|Glob|LS)\b/i.test(s)) return "read";
    if (/\b(?:Bash|Shell|run_shell_command|exec_command)\b/i.test(s)) return "exec";
    return fallback;
  };
  const rank: ApprovalRisk[] = ["read", "write", "network", "exec", "destructive", "secret"];
  return [classify(tool, "exec"), ...(parts.length ? parts.map((s) => classify(s)) : [classify(command)])].reduce((best, next) => rank.indexOf(next) > rank.indexOf(best) ? next : best);
}

export function isApproveShortcut(e: { key: string; ctrlKey: boolean; metaKey: boolean; shiftKey?: boolean; altKey?: boolean }, isMac: boolean): boolean {
  return e.key === "Enter" && !e.shiftKey && !e.altKey && (isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey);
}

export function sourceLabel(value: { pid?: number; exe?: string } | null | undefined): string {
  if (!value || typeof value.pid !== "number") return "";
  // The hook sends pid today and exe only when a caller supplies it, so a pid alone is still shown.
  const base = typeof value.exe === "string" ? (value.exe.replace(/\\/g, "/").split("/").pop() ?? "") : "";
  return base ? `${base} (pid ${value.pid})` : `pid ${value.pid}`;
}
