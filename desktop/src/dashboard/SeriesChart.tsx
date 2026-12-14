import { useId } from 'react';

export type SeriesPoint = { label: string; value: number | null };
export function SeriesChart({ points, style, label }: { points: SeriesPoint[]; style: 'line' | 'bar'; label: string }) {
  const id = useId();
  // Aggregate contiguous periods to keep the entire selected range on screen.
  const stepSize = Math.max(1, Math.ceil(points.length / 90));
  const sample: SeriesPoint[] = [];
  for (let start=0; start<points.length; start+=stepSize) {
    const group=points.slice(start,start+stepSize);
    const total=group.reduce<number|null>((sum,p)=>sum===null||p.value===null?null:sum+p.value,0);
    sample.push({label:group.length===1?group[0].label:`${group[0].label} – ${group[group.length-1].label}`,value:total});
  }
  const valid = sample.flatMap(p => p.value !== null && Number.isFinite(p.value) ? [p.value] : []);
  if (!valid.length) return <p className="widget-empty">此范围内没有已记录的数据</p>;
  const maximum = Math.max(...valid) || 1;
  const left = 6, width = 588, baseline = 111;
  const step = width / sample.length;
  const x = (index: number) => left + (index + 0.5) * step;
  const y = (value: number) => baseline - 100 * Math.max(0, value) / maximum;
  let path = '', penDown = false;
  sample.forEach((point, index) => {
    if (point.value === null) { penDown = false; return; }
    path += `${penDown ? ' L ' : ' M '}${x(index)} ${y(point.value)}`;
    penDown = true;
  });
  return <div className="series-chart"><div className="series-plot"><div className="series-scale" aria-hidden="true"><span>{maximum.toLocaleString('zh-CN',{maximumFractionDigits:4})}</span><span>0</span></div><svg role="img" aria-labelledby={id} viewBox="0 0 600 116" preserveAspectRatio="none">
    <title id={id}>{label}，已记录 {valid.length}  个时间段，最高 {Math.max(...valid).toLocaleString()}。</title>
    {[11,61,111].map(at => <line key={at} x1="0" y1={at} x2="600" y2={at} stroke="#d9dfda" vectorEffect="non-scaling-stroke" />)}
    {style === 'line' && <path d={path} fill="none" stroke="currentColor" strokeWidth="2" vectorEffect="non-scaling-stroke" />}
    {sample.map((p, i) => p.value === null ? null : style === 'bar'
      ? <rect key={p.label} x={x(i)-step*.31} y={y(p.value)} width={step*.62} height={baseline-y(p.value)} fill="currentColor"><title>{p.label} · {p.value.toLocaleString()}</title></rect>
      : <circle key={p.label} cx={x(i)} cy={y(p.value)} r={sample.length < 35 ? 2.5 : 1.5} fill="currentColor"><title>{p.label} · {p.value.toLocaleString()}</title></circle>)}
  </svg></div><div className="series-axis"><span>{points[0].label}</span><span>{points.at(-1)?.label}</span></div></div>;
}
