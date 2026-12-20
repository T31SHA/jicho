export interface AuditDisplayRow {
  atMs: number;
  source: string;
  approvalId: string;
  decision: string;
}

export function formatAuditJsonl(rows: readonly AuditDisplayRow[]): string {
  if (rows.length === 0) return "";
  return rows.map((row) => JSON.stringify({
    atMs: row.atMs,
    isoTime: new Date(row.atMs).toISOString(),
    source: row.source,
    approvalId: row.approvalId,
    decision: row.decision,
  })).join("\n") + "\n";
}

export function formatAuditRow(row: AuditDisplayRow): { time: string; source: string; decision: string; approvalId: string } {
  return {
    time: new Date(row.atMs).toLocaleString(),
    source: row.source,
    decision: row.decision,
    approvalId: row.approvalId.length > 12 ? `${row.approvalId.slice(0, 8)}…${row.approvalId.slice(-3)}` : row.approvalId,
  };
}
