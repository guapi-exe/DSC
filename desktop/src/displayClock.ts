// One display callback per window. Changes arriving during a tick join the next
// refresh; callbacks cancelled by a sibling's unmount are never run afterwards.
type Tick = (now: number, settle: boolean) => void;
let pending = new Set<Tick>();
let frame: number | undefined;
let listening = false;
const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)');
export const motionDisabled = () => document.hidden || !!reduced?.matches;

function listen(on: boolean) {
  if (listening === on) return;
  listening = on;
  if (on) {
    document.addEventListener('visibilitychange', settle);
    reduced?.addEventListener?.('change', settle);
  } else {
    document.removeEventListener('visibilitychange', settle);
    reduced?.removeEventListener?.('change', settle);
  }
}
function flush(now: number) {
  frame = undefined;
  const batch = pending;
  pending = new Set<Tick>();
  const end = motionDisabled();
  for (const tick of batch) {
    batch.delete(tick);
    tick(now, end);
  }
  if (!pending.size) listen(false);
}
function settle() {
  if (motionDisabled() && frame !== undefined) {
    cancelAnimationFrame(frame);
    flush(performance.now());
  }
}
export function onDisplayFrame(tick: Tick) {
  const batch = pending;
  batch.add(tick);
  listen(true);
  frame ??= requestAnimationFrame(flush);
  return () => {
    if (!batch.delete(tick) || pending.size || frame === undefined) return;
    cancelAnimationFrame(frame);
    frame = undefined;
    listen(false);
  };
}
