export interface AuditDisplayRow {
  atMs: number;
  source: string;
  approvalId: string;
  decision: string;
}

export function formatAuditRow(row: AuditDisplayRow): { time: string; source: string; decision: string; approvalId: string } {
  return {
    time: new Date(row.atMs).toLocaleString(),
    source: row.source,
    decision: row.decision,
    approvalId: row.approvalId.length > 12 ? `${row.approvalId.slice(0, 8)}…${row.approvalId.slice(-3)}` : row.approvalId,
  };
}
