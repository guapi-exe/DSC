import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { useContext } from 'react';
import { CardMotion, motion } from './motion';
import {motionDisabled, onDisplayFrame} from './displayClock';

type Point = { x: number; y: number };
type Props = {
  id: string; points: Point[]; baseline: number; color: string;
  opacity: number; stroke: number; shade: boolean; samples?: boolean;
};

// Match device/src/spark_motion.h. Retained samples travel together; the
// extra control points start/end at the visible tips, never at the baseline.
function trajectory(old: Point[], next: Point[]) {
  const a = old.length, b = next.length;
  if (a < 2 || b < 2 || a > 72 || b > 64 || old[0].x > next[b-1].x || next[0].x > old[a-1].x) return;
  if (a === b && old.every((p, i) => p.x === next[i].x && p.y === next[i].y)) return;
  if (old[0].x === next[0].x && old[a-1].x === next[b-1].x &&
      old.every(p => p.y === old[0].y) && next.every(p => p.y === old[0].y)) return;
  let drop = 0;
  for (let k = Math.max(0, a-b); k <= 8 && k <= a-2; k++) {
    if (old.slice(k).every((p, i) => Math.abs(p.y-next[i].y) < .001)) { drop = k; break; }
  }
  const pairs = Array.from({ length: Math.max(a, b+drop) }, (_, i) => ({
    from: old[Math.min(a-1, i)], to: next[Math.max(0, Math.min(b-1, i-drop))],
  }));
  return (t: number) => {
    const u = t*t*(3-2*t);
    return pairs.map(({from, to}) => ({ x: from.x+(to.x-from.x)*u, y: from.y+(to.y-from.y)*u }));
  };
}

// Shape-preserving Hermite tangents in cubic Bezier form. Keep extrema on
// the actual sample and support repeated timestamps without dividing by zero.
function trace(points: Point[]) {
  const slopes = points.map((p, i) => {
    const prev = points[i-1];
    return prev && p.x-prev.x > .001 ? (p.y-prev.y)/(p.x-prev.x) : 0;
  });
  const tangents = slopes.map((a, i) => {
    const b = slopes[i+1] ?? 0;
    return a*b > 0 ? 2*a*b/(a+b) : 0;
  });
  let path = 'M'+points[0].x+' '+points[0].y;
  for (let i = 1; i < points.length; i++) {
    const a = points[i-1], b = points[i], dx = (b.x-a.x)/3;
    path += ' C'+(a.x+dx)+' '+(a.y+dx*tangents[i-1])+' '+(b.x-dx)+' '+(b.y-dx*tangents[i])+' '+b.x+' '+b.y;
  }
  return path;
}

export function Sparkline({ id, points, baseline, color, opacity, stroke, shade, samples }: Props) {
  const duration=motion('trend',useContext(CardMotion)).duration;
  const tint=useId().replace(/:/g,'')+'-trend';
  const [visible, setVisible] = useState(points);
  const current = useRef(points);
  // Parent frames can repeat while an animation is still running. Only a
  // changed sample or geometry should interrupt the current animation.
  const signature = useMemo(() => JSON.stringify(points), [points]);
  useLayoutEffect(() => {
    const sample = duration && !motionDisabled()
      ? trajectory(current.current, points) : undefined;
    function paint(frame: Point[]) { current.current = frame; setVisible(frame); }
    if (!sample) { paint(points); return; }
    const start = performance.now();
    let cancel: () => void;
    const tick = (now: number, settle: boolean) => {
      const t = Math.max(0, now-start)/duration;
      if (settle || t >= 1) { paint(points); return; }
      paint(sample(t));
      cancel = onDisplayFrame(tick);
    };
    cancel = onDisplayFrame(tick);
    return () => cancel();
  }, [signature,duration]);
  const path = trace(visible), last = visible[visible.length-1];
  return <g data-node={id} opacity={opacity}>
    {shade && <><defs><linearGradient id={tint} gradientUnits="userSpaceOnUse" x1={0} x2={0} y1={Math.min(...visible.map(p=>p.y))} y2={baseline}>
      <stop offset="0" stopColor={color} stopOpacity={.22}/><stop offset="1" stopColor={color} stopOpacity={.025}/>
    </linearGradient></defs><path d={path+' V'+baseline+' H'+visible[0].x+' Z'} fill={'url(#'+tint+')'}/></>}
    <path d={path} className={samples ? 'trend-path' : undefined} fill="none" stroke={color} strokeWidth={stroke} strokeLinecap="round" strokeLinejoin="round"/>
    {samples && visible.map((p, i) => <circle key={i} cx={p.x} cy={p.y} r="1.5" fill={color}/>)}
    {shade && <circle cx={last.x} cy={last.y} r={Math.min(10, stroke+1)} fill={color}/>}
  </g>;
}
