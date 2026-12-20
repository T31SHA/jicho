export interface Booking {
  id: string; title: string; start: Date; end: Date;
  attendeeName: string; attendeeEmail: string; attendeeNotes: string;
  meetingUrl: string;
}

export const NEXT_UP_WINDOW_MS = 10 * 60 * 1000;

export function isSafeJoinUrl(url: string): boolean {
  return url.length <= 2048 && url.startsWith("https://") && !/[\s\u0000-\u001f\u007f-\u009f]/u.test(url);
}

/** Invalid data must not appear as an empty, successfully loaded calendar. */
export function readBookings(value: unknown): Booking[] | null {
  if (!Array.isArray(value)) return null;
  const out: Booking[] = [];
  for (const raw of value) {
    if (!raw || typeof raw.id !== "string" || typeof raw.start !== "string" || typeof raw.end !== "string") return null;
    const start = new Date(raw.start), end = new Date(raw.end);
    if (!Number.isFinite(start.getTime()) || !Number.isFinite(end.getTime()) || end < start) return null;
    const text = (key: string) => typeof raw[key] === "string" ? raw[key] : "";
    out.push({ id: raw.id, title: text("title"), start, end, attendeeName: text("attendeeName"),
      attendeeEmail: text("attendeeEmail"), attendeeNotes: text("attendeeNotes"),
      meetingUrl: isSafeJoinUrl(text("meetingUrl")) ? text("meetingUrl") : "" });
  }
  return out.sort((a, b) => a.start.getTime() - b.start.getTime());
}

export function findNextUp(bookings: readonly Booking[], nowMs: number, skippedIds: ReadonlySet<string> = new Set()): Booking | null {
  return bookings.filter((booking) => !skippedIds.has(booking.id) && booking.start.getTime() <= nowMs + NEXT_UP_WINDOW_MS
    && booking.end.getTime() > nowMs).reduce<Booking | null>((earliest, booking) =>
      !earliest || booking.start.getTime() < earliest.start.getTime() ? booking : earliest, null);
}

export function minutesUntil(booking: Booking, nowMs: number): number {
  return Math.max(0, Math.ceil((booking.start.getTime() - nowMs) / 60000));
}

/** Local calendar dates, independent of UTC offset and daylight-saving transitions. */
export function dayKey(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}
export function monthIndex(date: Date): number { return date.getFullYear() * 12 + date.getMonth(); }
export function monthDays(month: Date): Date[] {
  const first = new Date(month.getFullYear(), month.getMonth(), 1);
  const offset = (first.getDay() + 6) % 7;
  return Array.from({ length: 42 }, (_, index) => new Date(first.getFullYear(), first.getMonth(), index + 1 - offset));
}
