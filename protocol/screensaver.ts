/** Device-local idle clock. v0.2; old state uses defaults. */
export interface IdleClockSettings {
  enabled: boolean;
  idleSeconds: number; // 15..86400; real user input, not carousel/ticks/network polling
  style: 'digital' | 'minimal';
  hourFormat: '24h' | '12h';
  showSeconds: boolean;
  showDate: boolean;
  brightness: number; // 1..30; capped by saved manual brightness
  positionDrift: boolean;
  fadeSeconds: number; // 0..10; gradual dim/wake, no ambient or scheduled brightness
}

/** Device-local daily window in minutes since midnight. End is exclusive. */
export interface IdlePolicy {
  scheduled: boolean;
  startMinute: number;
  endMinute: number;
  action: 'clock' | 'off';
}
export const defaultIdlePolicy: IdlePolicy = {
  scheduled: false, startMinute: 23 * 60, endMinute: 7 * 60, action: 'clock',
};
export function idleTime(minute: number) {
  return String(Math.floor(minute / 60)).padStart(2, '0') + ':' + String(minute % 60).padStart(2, '0');
}
export function idleRange(policy: IdlePolicy) {
  const {startMinute:start,endMinute:end}=policy;
  return idleTime(start) + '–' + (end < start ? '次日 ' : '') + idleTime(end);
}
export interface DisplayRuntimeState {
  state: 'active' | 'clock' | 'off';
  reason: 'activity' | 'idle' | 'manual';
  effectiveBrightness: number;
  targetBrightness: number;
  /** Optional physical ceiling; never persist it as the requested brightness. */
  brightnessCap?: number;
  limitReason?: string;
  idleSeconds: number;
  idlePhase?: 'disabled' | 'busy' | 'awake' | 'waiting' | 'counting' | 'idle' | 'manual' | 'standby' | null;
  canStandby?: boolean;
  warning: string | null;
}

export const defaultIdleClock: IdleClockSettings = {
  enabled: false, idleSeconds: 300, style: 'digital', hourFormat: '24h',
  showSeconds: false, showDate: true, brightness: 8, positionDrift: true, fadeSeconds: 2,
};

/* DeviceSettings gains required idleClock. Old persisted files missing it migrate
 * to defaults above on both endpoints. Existing brightness is restored on wake.
 * Device HTTP authenticated:
 * GET /v1/display -> DisplayRuntimeState
 * POST /v1/display {action:'sleep'|'wake'|'off'|'standby'} -> DisplayRuntimeState
 * caps: display.idle-clock, display.idle-policy, brightness.idle-dim
 * Tauri:
 * get_device_display() -> DisplayRuntimeState (offline returns explicit error)
 * set_device_display({action}) -> DisplayRuntimeState
 * render_idle_preview({settings:DeviceSettings,width,height,at?:string}) -> CardScene
 * Preview is local, does not modify saved settings or control hardware.
 * Date/time is from device timezone. LCD backlight stays on in clock state; no OLED power claim.
 */
