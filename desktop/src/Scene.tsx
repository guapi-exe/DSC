import { useId } from 'react';
import { MapPin, ChevronRight, ChevronDown, RefreshCw, Wind, Droplet, Waves, ThermometerSun, Cloud, CloudSun, CloudMoon, CloudRain, CloudSnow, CloudFog, CloudLightning, CloudRainWind, Sunrise, Sunset, Gauge, Eye, Search, Check, Delete, LocateFixed, Umbrella, Navigation2 } from 'lucide-react';
const coastUrl = new URL('./assets/weather-qingdao.png', import.meta.url).href;
import { Monitor, Copy, Wifi, Sun, Volume2, Moon, Settings, X, ChevronLeft, Clock, Hourglass, Timer, AlarmClock, Cpu, MemoryStick, Thermometer, Activity, Network, FileText, SquareCheck, TimerReset, Minus, Plus, CirclePlay, Fan, ArrowDown, ArrowUp, createLucideIcon } from 'lucide-react';
import type { CardScene, SceneNode } from './types';

const GraphicsCard = createLucideIcon('GraphicsCard', [
  ['path', { d: 'M2 3v18M2 6h18a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H2M6 18v2h6v-2M5 10h2M5 14h2', key: 'slot' }],
  ['circle', { cx: '15', cy: '12', r: '3.5', key: 'fan' }],
]);

const finite = (value: number | undefined, fallback = 0) => Number.isFinite(value) ? value! : fallback;
const clamp = (value: number) => Math.max(0, Math.min(1, finite(value)));

let measureContext: CanvasRenderingContext2D | null = null;
const fontFamily = "'Segoe UI', 'Microsoft YaHei UI', sans-serif";

function wrapText(text: string, width: number, fontSize: number): string[] {
  if (!measureContext) measureContext = document.createElement('canvas').getContext('2d');
  if (!measureContext) return text.split('\n');
  measureContext.font = `${fontSize}px ${fontFamily}`;
  const lines: string[] = [];
  for (const paragraph of text.split('\n')) {
    let line = '';
    for (const char of Array.from(paragraph)) {
      if (line && measureContext.measureText(line + char).width > width) {
        const breakAt = line.lastIndexOf(' ');
        if (breakAt > 0) { lines.push(line.slice(0, breakAt)); line = line.slice(breakAt + 1) + char; }
        else { lines.push(line); line = char; }
      } else line += char;
    }
    lines.push(line);
  }
  return lines;
}

function Node({ node, sceneWidth }: { node: SceneNode; sceneWidth: number }) {
  const clipId = useId();
  const { type, id } = node;
  const x = finite(node.x), y = finite(node.y), w = finite(node.width, sceneWidth - x), h = finite(node.height, 40);
  const color = node.color || '#E5E7EB';
  const opacity = clamp(node.opacity === undefined ? 1 : node.opacity);
  if(type==='heatmap') {
    const values=node.values||[],offset=node.startWeekday||0,gap=finite(node.cellGap,2),cols=Math.ceil((offset+values.length)/7)||1;
    const dx=(w+gap)/cols,dy=(h+gap)/7,cell=Math.max(1,Math.floor(Math.min(dx,dy)-gap));
    const palette=node.palette||['#2D3035','#2F4A60','#426C89','#699AB7','#9DCEE8'];
    return <g data-node={id} opacity={opacity}>{values.map((value,i)=>{
      const n=offset+i,xx=x+Math.round(Math.floor(n/7)*dx),yy=y+Math.round((n%7)*dy);
      return value===-2?<circle key={i} cx={xx+cell/2} cy={yy+cell/2} r={cell>6?1:.5} fill={color} opacity={.5}/>:<rect key={i} x={xx} y={yy} width={cell} height={cell} rx={cell>6?2:0} fill={value<0?'none':palette[Math.min(4,value>0?Math.ceil(value*4):0)]} stroke={value<0?color:'none'} opacity={value<0?.5:1}/>;
    })}</g>;
  }
  if(type==='usage-chart') {
    const series=node.series||[],count=series[0]?.values.length||0;if(!count||!series.length)return null;
    if(node.variant==='candles') {
      const bucket=Math.max(1,node.bucketSize||1),total=Math.ceil(count/bucket),step=w/total,part=step/series.length;
      return <g data-node={id} opacity={opacity}>{Array.from({length:total},(_,b)=>{
        const end=count-(total-1-b)*bucket,start=Math.max(0,end-bucket);
        return series.map((s,k)=>{const values=s.values.slice(start,end).filter(v=>v>=0);if(!values.length)return null;
          const open=values[0],close=values.at(-1)!,high=Math.max(...values),low=Math.min(...values),xx=x+b*step+(k+.5)*part,bw=Math.max(1,Math.floor(part*.65));
          const top=y+h-1-Math.max(open,close)*(h-1),bottom=y+h-1-Math.min(open,close)*(h-1);
          return <g key={b+'-'+k} fill={s.color} stroke={s.color}><line x1={xx} x2={xx} y1={y+h-1-high*(h-1)} y2={y+h-1-low*(h-1)}/><rect x={xx-bw/2} y={top} width={bw} height={Math.max(1,bottom-top)} stroke="none" opacity={close<open?2/3:1}/></g>;
        });
      })}</g>;
    }
    const step=w/count;
    return <g data-node={id} opacity={opacity}>{Array.from({length:count},(_,i)=>{let sum=0;return series.map((s,k)=>{const v=s.values[i];if(v<0)return null;const bottom=y+h-Math.min(1,sum)*h;sum+=v;const top=y+h-Math.min(1,sum)*h;return bottom>top?<rect key={i+'-'+k} x={x+Math.floor(i*step)} y={top} width={Math.max(1,Math.ceil(step)-1)} height={bottom-top} fill={s.color}/>:null;});})}</g>;
  }
  if (type === 'icon') {
    if (node.icon === 'wx-coast') return <image data-node={id} x={x} y={y} width={w} height={h} href={coastUrl} opacity={opacity} preserveAspectRatio="xMidYMid meet" />;
    const icons = { 'map-pin': MapPin, 'chevron-right': ChevronRight, 'chevron-down': ChevronDown, 'refresh-cw': RefreshCw, 'wind': Wind, 'droplet': Droplet, 'waves': Waves, 'thermometer-sun': ThermometerSun, 'cloud': Cloud, 'cloud-sun': CloudSun, 'cloud-moon': CloudMoon, 'cloud-rain': CloudRain, 'cloud-snow': CloudSnow, 'cloud-fog': CloudFog, 'cloud-lightning': CloudLightning, 'cloud-rain-wind': CloudRainWind, 'sunrise': Sunrise, 'sunset': Sunset, 'gauge': Gauge, 'eye': Eye, 'search': Search, 'check': Check, 'delete': Delete, 'locate-fixed': LocateFixed, 'umbrella': Umbrella, 'navigation-2': Navigation2, monitor: Monitor, copy: Copy, wifi: Wifi, sun: Sun, 'volume-2': Volume2, moon: Moon, settings: Settings, x: X, 'chevron-left': ChevronLeft, clock: Clock, hourglass: Hourglass, timer: Timer, 'alarm-clock': AlarmClock, cpu: Cpu, 'memory-stick': MemoryStick, thermometer: Thermometer, activity: Activity, network: Network, 'file-text': FileText, 'square-check': SquareCheck, 'timer-reset': TimerReset, minus: Minus, plus: Plus, 'circle-play': CirclePlay, gpu: GraphicsCard, fan: Fan, 'arrow-down': ArrowDown, 'arrow-up': ArrowUp };
    const Icon = node.icon ? icons[node.icon] : null;
    return Icon ? <Icon data-node={id} x={x} y={y} width={Math.min(w,h)} height={Math.min(w,h)} color={color} opacity={opacity} strokeWidth={2} /> : null;
  }
  if (type === 'text') {
    const fontSize = finite(node.fontSize, 20), anchor = node.align === 'center' ? x + w / 2 : node.align === 'right' ? x + w : x;
    const lines = wrapText(node.text || '', Math.max(1, w), fontSize);
    return <g data-node={id} opacity={opacity}><defs><clipPath id={clipId}><rect x={x} y={y} width={Math.max(1, w)} height={Math.max(1, h)} /></clipPath></defs><text fill={color} fontSize={fontSize} fontFamily={fontFamily} textAnchor={node.align === 'center' ? 'middle' : node.align === 'right' ? 'end' : 'start'} dominantBaseline="text-before-edge" clipPath={`url(#${clipId})`}>{lines.map((line, index) => <tspan key={index} x={anchor} y={y + index * fontSize * 1.2}>{line}</tspan>)}</text></g>;
  }
  if (type === 'rect' && id === 'tv-code' && 'modules' in node && typeof node.modules === 'string' && /^[01]{1089}$/.test(node.modules)) {
    // Match the receiver's 33 x 33 grid and four-module clear border.
    const size = Math.floor(Math.min(w, h) / 41);
    const left = x + Math.floor((w - 33 * size) / 2), top = y + Math.floor((h - 33 * size) / 2);
    let cells = '';
    for (let i = 0; i < node.modules.length; ++i) {
      if (node.modules[i] === '1') cells += `M${i % 33} ${Math.floor(i / 33)}h1v1h-1Z`;
    }
    return <g data-node={id} opacity={opacity}>
      <rect x={x} y={y} width={w} height={h} rx={finite(node.radius)} fill="#fff" />
      <path transform={`translate(${left} ${top}) scale(${size})`} d={cells} fill="#101315" shapeRendering="crispEdges" />
    </g>;
  }
  if (type === 'rect') return <rect data-node={id} className={node.motion?'scene-selection-motion':undefined} x={x} y={y} width={Math.max(1, w)} height={Math.max(1, h)} rx={finite(node.radius)} fill={color} opacity={opacity} />;
  if (type === 'line') return <line data-node={id} x1={x} y1={y} x2={x + w} y2={y + h} stroke={color} strokeWidth={finite(node.strokeWidth, 2)} strokeLinecap="round" opacity={opacity} />;
  if (type === 'progress') {
    const filled = w * clamp(node.value || 0);
    return <g data-node={id} opacity={opacity}>
      <rect x={x} y={y} width={Math.max(1, w)} height={Math.max(1, h)} rx={finite(node.radius)} fill={node.background || '#263244'} />
      {filled > 0 && <rect x={x} y={y} width={filled} height={h} rx={finite(node.radius)} fill={color} />}
      {finite(node.knobRadius) > 0 && <circle cx={x + filled} cy={y + h / 2} r={node.knobRadius} fill={color} />}
    </g>;
  }
  const values = (node.values || []).map(v => finite(v));
  if (type === 'sparkline') {
    if (values.length < 2) return null;
    const min = finite(node.rangeMin, Math.min(...values)), max = finite(node.rangeMax, Math.max(...values)), range = max - min;
    const points = values.map((v, i) => `${x + (node.xValues?.[i] ?? i / (values.length - 1)) * w},${y + h - (range === 0 ? .5 : clamp((v - min) / range)) * h}`).join(' ');
    if (node.background) {
      const stroke = finite(node.strokeWidth, 2);
      const last = values[values.length - 1];
      const cy = y + h - (range === 0 ? .5 : clamp((last - min) / range)) * h;
      return <g data-node={id} opacity={opacity}>
        <polygon points={`${x},${y+h} ${points} ${x+w},${y+h}`} fill={color} fillOpacity={1/7} />
        <polyline points={points} fill="none" stroke={color} strokeWidth={stroke} strokeLinecap="round" strokeLinejoin="round" />
        <circle cx={x+w} cy={cy} r={Math.min(10,stroke+1)} fill={color} />
      </g>;
    }
    return <polyline data-node={id} points={points} fill="none" stroke={color} strokeWidth={finite(node.strokeWidth, 2)} strokeLinecap="round" strokeLinejoin="round" opacity={opacity} />;
  }
  if (type === 'bars') return <g data-node={id} opacity={opacity}>{values.map((v, i) => {
    const barWidth = Math.floor(w / values.length);
    const barHeight = Math.max(0, v) / Math.max(1, ...values) * h;
    const top = y + (h - barHeight) * (node.centered ? 0.5 : 1);
    return barHeight > 0 ? <rect key={i} x={x + i * barWidth} y={top} width={barWidth > 3 ? barWidth - 2 : 1} height={barHeight} rx={finite(node.radius)} fill={color} /> : null;
  })}</g>;
  return null;
}

export default function Scene({ scene, label = '卡片屏幕预览', onAction }: { scene: CardScene; label?: string; onAction?: (id:string,navigation?:'home')=>void }) {
  return <svg role={onAction && scene.actions?.length ? 'group' : 'img'} aria-label={label} viewBox={`0 0 ${scene.width} ${scene.height}`} preserveAspectRatio="xMidYMid meet" className="card-scene" style={{ background: scene.background }}>
    <rect width={scene.width} height={scene.height} fill={scene.background} />
    {scene.nodes.slice(0, 256).map(node => <Node key={node.id} node={node} sceneWidth={scene.width} />)}
    {onAction&&scene.actions?.map(a=><rect key={a.id} x={a.x} y={a.y} width={a.width} height={a.height} fill="transparent" role="button" tabIndex={0} aria-label={a.label||a.id} aria-pressed={a.tabSelected} style={{cursor:'pointer'}} onClick={()=>onAction(a.id,a.navigation)} onKeyDown={e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();onAction(a.id,a.navigation);}}}/>)}
  </svg>;
}
