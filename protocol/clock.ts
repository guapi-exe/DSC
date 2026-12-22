/** Device-owned clock service. It keeps running without the PC or the clock card.
 * Authenticated GET /v1/clock -> ClockSnapshot.
 * Authenticated POST /v1/clock/actions -> ClockActionResult.
 * Lua context: ctx.clock (clock permission). CardAction.clock uses ClockAction
 * and requires clock.control; it executes only after an explicit user action.
 */
export type ClockTimeZone = keyof (typeof import('./time-zones.json'))['zones'];
export type ClockSound = 'beep' | 'chime' | 'silent' | `custom-${string}`;
export interface ClockSoundEntry { id: ClockSound; name: string; sha256: string; bytes: number; durationMs: number; createdAt: string|null; referenced: boolean; available: boolean }
export interface ClockSoundPreview { playing: boolean; sound: ClockSound|null; volume: number; remainingMs: number }
export interface ClockSoundLibrary { sounds: ClockSoundEntry[]; usedBytes: number; availableBytes: number; limits: {maxFiles:number;maxBytes:number;maxFileBytes:number;maxDurationMs:number}; preview: ClockSoundPreview; warnings:string[] }
export interface ClockSoundUploadResult { sound: ClockSoundEntry; library: ClockSoundLibrary }
export interface ClockSoundDeleteResult { deleted: string; library: ClockSoundLibrary }
/** Sunday=0 ... Saturday=6. Empty means the next occurrence, then disable. */
export type ClockWeekday = 0 | 1 | 2 | 3 | 4 | 5 | 6;
export interface ClockAlarmInput {
  /** 2..48 ASCII chars, starts lowercase; remaining lowercase/digit/hyphen. */
  id: string;
  hour: number; minute: number;
  weekdays: ClockWeekday[];
  /** At most 96 UTF-8 bytes. No control characters. */
  label: string;
  enabled: boolean;
  sound: ClockSound;
  volume: number; // integer 0..100, independent PCM gain; preserves DAC/master volume
  snoozeMinutes: number; // integer 1..30
}
export interface ClockAlarm extends ClockAlarmInput {
  nextAt: string | null; // timezone-aware ISO; null when disabled/invalid clock
  lastFiredAt: string | null;
  snoozeRemainingMs: number | null; // monotonic, same runtime only
}
export interface ClockTimer {
  state: 'idle' | 'running' | 'paused' | 'finished';
  durationSeconds: number;
  remainingMs: number;
  label: string;
  sound: ClockSound;
  volume: number;
  recoveredPaused: boolean;
}
export interface ClockLap { index: number; elapsedMs: number; splitMs: number }
export interface ClockStopwatch {
  state: 'idle' | 'running' | 'paused';
  elapsedMs: number;
  laps: ClockLap[];
  recoveredPaused: boolean;
}
export interface ClockRinging {
  id: string;
  source: 'timer' | 'alarm';
  alarmId: string | null;
  label: string;
  sound: ClockSound;
  volume: number;
  startedAt: string | null;
  remainingMs: number; // automatically ends after at most 60 seconds
  canSnooze: boolean; // alarms only
}
export interface ClockSnapshot {
  schemaVersion: 1;
  revision: number;
  clockValid: boolean;
  timeZone: ClockTimeZone;
  now: string | null; // local ISO with offset; never a fabricated date
  timer: ClockTimer;
  stopwatch: ClockStopwatch;
  alarms: ClockAlarm[];
  ringing: ClockRinging[];
  soundAvailable: boolean;
  sounds?: Pick<ClockSoundEntry,'id'|'name'|'durationMs'|'available'>[];
  warnings: string[];
  limits: { alarms: 16; laps: 50; timerSeconds: 604800; stopwatchMs: 604800000; ringSeconds: 60 };
}
export interface ClockActionMeta {
  /** Optional idempotency key: 8..64 ASCII letters/digits/_/-. Last 32 successful
   * keys are persisted. Retrying the same payload returns duplicate=true even
   * with an old expectedRevision; reusing a key for different data is HTTP409. */
  id?: string;
  /** Optional optimistic revision, recommended for desktop edits. HTTP409 on
   * stale data. Time passing alone does not increment revision. */
  expectedRevision?: number;
}
export type ClockAction = ClockActionMeta & (
  | { type: 'timer.start'; durationSeconds: number; label?: string; sound?: ClockSound; volume?: number }
  | { type: 'timer.pause' | 'timer.resume' | 'timer.cancel' | 'timer.reset' }
  | { type: 'stopwatch.start' | 'stopwatch.pause' | 'stopwatch.resume' | 'stopwatch.reset' | 'stopwatch.lap' }
  | { type: 'alarm.upsert'; alarm: ClockAlarmInput }
  | { type: 'alarms.replace'; alarms: ClockAlarmInput[] } // one atomic revision/write, not N upserts
  | { type: 'alarm.remove'; alarmId: string }
  | { type: 'alarm.set-enabled'; alarmId: string; enabled: boolean }
  | { type: 'ring.dismiss'; ringId: string }
  | { type: 'ring.snooze'; ringId: string }
  | { type: 'ring.dismiss-all' }
);
export interface ClockActionResult { snapshot: ClockSnapshot; duplicate: boolean }

/** Persistence/recovery rules:
 * - Plans and explicit states are atomic; timer/stopwatch checkpoint at most once
 *   per 30 seconds while active, plus every explicit action/transition.
 * - Running timer/stopwatch recover PAUSED at the last saved checkpoint. Their
 *   elapsed time while the process was down is unknown and is not invented.
 * - Pending snoozes and ringing do not resume after restart; warnings explain it.
 * - Invalid wall time, startup, timezone changes and clock jumps never replay
 *   missed alarms. A fired local occurrence is persisted before notification.
 * - No wake-from-power-off capability is promised.
 * - timer.reset restores the configured duration and PAUSES; cancel goes idle.
 * - stopwatch.start starts a fresh run; resume continues a paused run.
 * - Disabled/deleted alarms cancel their pending snooze and active ringing.
 */
