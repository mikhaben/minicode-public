import type { UsageLimit } from "@minicode/protocol";
import { formatClock, formatDate, type ClockFormat } from "./time";

/**
 * Compact remaining duration, flooring to whole units: "47m", "3h 54m",
 * "6d 7h". Returns "now" once the window has already reset.
 */
export function formatResetDuration(ms: number): string {
  if (ms <= 0) return "now";
  const totalMins = Math.floor(ms / 60_000);
  if (totalMins < 60) return `${totalMins}m`;
  const hours = Math.floor(totalMins / 60);
  const mins = totalMins % 60;
  if (hours >= 24) {
    const days = Math.floor(hours / 24);
    const remHours = hours % 24;
    return remHours > 0 ? `${days}d ${remHours}h` : `${days}d`;
  }
  return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
}

/** What Resume on a usage limit that has reset sends, on both apps. */
export const CONTINUE_PROMPT = "Continue from where you left off.";

/** "03:16 · in 4h 42m" today, "26 Sep, 03:16 · in 1d 4h" on another day, on the user's clock. */
export function formatUsageLimitReset(resetsAt: number, now: number, clock: ClockFormat, locale?: string): string {
  const time = formatClock(resetsAt, clock, locale);
  const sameDay = new Date(resetsAt).toDateString() === new Date(now).toDateString();
  const when = sameDay ? time : `${formatDate(resetsAt, now, locale)}, ${time}`;
  return `${when} · in ${formatResetDuration(resetsAt - now)}`;
}

export const ACCOUNT_BLOCKED_NOTICE = "The account refused this turn. It won't continue by itself.";

export function usageLimitNotice(limit: Pick<UsageLimit, "resetsAt" | "accountBlock">, now: number, clock: ClockFormat): { waiting: boolean; text: string; blocked: boolean } {
  if (limit.accountBlock) return { waiting: false, text: ACCOUNT_BLOCKED_NOTICE, blocked: true };
  const resetsAt = limit.resetsAt ?? undefined;
  const waiting = resetsAt !== undefined && resetsAt > now;
  const text = resetsAt === undefined ? "The turn stopped here. Reset time unknown."
    : waiting ? `The turn stopped here. The window resets ${formatUsageLimitReset(resetsAt, now, clock)}.` : "The turn stopped here. The window has reset.";
  return { waiting, text, blocked: false };
}
