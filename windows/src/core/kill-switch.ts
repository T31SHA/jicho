export const TRIPLE_ESC_WINDOW_MS = 1000;

export function createTripleEscapeDetector(
  windowMs = TRIPLE_ESC_WINDOW_MS,
): (nowMs: number, repeat?: boolean) => boolean {
  const timestamps: number[] = [];

  return (nowMs, repeat = false) => {
    if (repeat) return false;

    while (timestamps.length > 0 && nowMs - timestamps[0] > windowMs) {
      timestamps.shift();
    }
    timestamps.push(nowMs);

    if (timestamps.length >= 3) {
      timestamps.length = 0;
      return true;
    }
    return false;
  };
}
