import { MapPin, Waves, ThermometerSun, CloudSun, CloudMoon, CloudRain, CloudSnow, CloudFog, CloudLightning, CloudRainWind, Sunrise, Sunset, Search, Delete, LocateFixed, Umbrella, Navigation2 } from 'lucide-react';
import { Wind as SvgWind, Cloud as SvgCloud, Eye as SvgEye, Github as SvgGithub, GitMerge as SvgGitMerge, GitPullRequest as SvgGitPullRequest, GitCommitHorizontal as SvgGitCommitHorizontal, GitBranch as SvgGitBranch, GitFork as SvgGitFork, Star as SvgStar, BookMarked as SvgBookMarked, CircleDot as SvgCircleDot, MessageSquare as SvgMessageSquare, Package as SvgPackage, Server as SvgServer, HardDrive as SvgHardDrive, Lightbulb as SvgLightbulb, House as SvgHouse, Plug as SvgPlug, DoorOpen as SvgDoorOpen, Pin as SvgPin, Layers as SvgLayers, Bell as SvgBell, Power as SvgPower, CalendarDays as SvgCalendarDays, CircleAlert as SvgCircleAlert, WifiOff as SvgWifiOff, Droplet as SvgDroplet, Gauge as SvgGauge, Check as SvgCheck } from 'lucide-react';
import { Printer3D as SvgPrinter3D } from './Printer3D';
import { RollingSceneText } from './RollingValue';
import { useId, useMemo, useRef } from 'react';
import { avatarUri } from './avatar';
import { Sparkline } from './Sparkline';
import { Music, SkipBack, SkipForward, Disc3, Repeat, Repeat1, Monitor, Copy, Wifi, Sun, Volume2, Moon, Settings, X, ChevronLeft, Clock, Hourglass, Timer, AlarmClock, Cpu, MemoryStick, Thermometer, Activity, Network, FileText, SquareCheck, TimerReset, Minus, Plus, CirclePlay, Fan, ArrowDown, ArrowUp, Pause, List, LayoutGrid, Maximize, Minimize, VolumeX, Gamepad2, Library, Play, Heart, Info, History, Trophy, Shuffle, ChevronRight, ChevronDown, RefreshCw, createLucideIcon } from 'lucide-react';
import {CardPhoto} from './CardPhoto';
import type { CardScene, SceneNode, InstalledCard } from './types';

const coastUrl = new URL('./assets/weather-qingdao.png', import.meta.url).href;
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

type PhotoFields={cardOwner?:string;cardPhoto?:string;cardShade?:number};
function Node({ node, sceneWidth, fraction, homeFrame }: { homeFrame?:boolean; node: SceneNode & PhotoFields; sceneWidth: number; fraction: boolean }) {
  const clipId = useId();
  const { type, id } = node;
  const x = finite(node.x), y = finite(node.y), w = finite(node.width, sceneWidth - x), h = finite(node.height, 40);
  const color = node.color || '#E5E7EB';
  const opacity = clamp(node.opacity === undefined ? 1 : node.opacity);
  if (type === 'avatar') {
    const src = avatarUri(node.palette);
    return src ? <g data-node={id} opacity={opacity}>
      <clipPath id={clipId}><circle cx={x+w/2} cy={y+h/2} r={Math.min(w,h)/2} /></clipPath>
      <image x={x} y={y} width={w} height={h} href={src} clipPath={`url(#${clipId})`} />
    </g> : null;
  }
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
    const icons = {
      'map-pin': MapPin, 'waves': Waves, 'thermometer-sun': ThermometerSun, 'cloud-sun': CloudSun, 'cloud-moon': CloudMoon, 'cloud-rain': CloudRain, 'cloud-snow': CloudSnow, 'cloud-fog': CloudFog, 'cloud-lightning': CloudLightning, 'cloud-rain-wind': CloudRainWind, 'sunrise': Sunrise, 'sunset': Sunset, 'search': Search, 'delete': Delete, 'locate-fixed': LocateFixed, 'umbrella': Umbrella, 'navigation-2': Navigation2,
      'wind': SvgWind, 'cloud': SvgCloud, 'eye': SvgEye, 'github': SvgGithub, 'git-merge': SvgGitMerge, 'git-pull-request': SvgGitPullRequest, 'git-commit-horizontal': SvgGitCommitHorizontal, 'git-branch': SvgGitBranch, 'git-fork': SvgGitFork, 'star': SvgStar, 'book-marked': SvgBookMarked, 'circle-dot': SvgCircleDot, 'message-square': SvgMessageSquare, 'package': SvgPackage, 'server': SvgServer, 'hard-drive': SvgHardDrive, 'lightbulb': SvgLightbulb, 'house': SvgHouse, 'plug': SvgPlug, 'door-open': SvgDoorOpen, 'pin': SvgPin, 'layers': SvgLayers, 'bell': SvgBell, 'power': SvgPower, 'calendar-days': SvgCalendarDays, 'circle-alert': SvgCircleAlert, 'wifi-off': SvgWifiOff, 'droplet': SvgDroplet, 'gauge': SvgGauge, 'check': SvgCheck, 'printer-3d': SvgPrinter3D,
      'music': Music, 'skip-back': SkipBack, 'skip-forward': SkipForward, 'disc-3': Disc3, 'repeat': Repeat, 'repeat-1': Repeat1, monitor: Monitor, copy: Copy, wifi: Wifi, sun: Sun, 'volume-2': Volume2, moon: Moon, settings: Settings, x: X, 'chevron-left': ChevronLeft, clock: Clock, hourglass: Hourglass, timer: Timer, 'alarm-clock': AlarmClock, cpu: Cpu, 'memory-stick': MemoryStick, thermometer: Thermometer, activity: Activity, network: Network, 'file-text': FileText, 'square-check': SquareCheck, 'timer-reset': TimerReset, minus: Minus, plus: Plus, 'circle-play': CirclePlay, gpu: GraphicsCard, fan: Fan, 'arrow-down': ArrowDown, 'arrow-up': ArrowUp, 'pause': Pause, 'list': List, 'layout-grid': LayoutGrid, 'maximize': Maximize, 'minimize': Minimize, 'volume-x': VolumeX, 'gamepad-2': Gamepad2, 'library': Library, 'play': Play, heart: Heart, info: Info, history: History, trophy: Trophy, shuffle: Shuffle, 'chevron-right': ChevronRight, 'chevron-down': ChevronDown, 'refresh-cw': RefreshCw };
    const Icon = node.icon ? icons[node.icon] : null;
    return Icon ? <Icon data-node={id} x={x} y={y} width={Math.min(w,h)} height={Math.min(w,h)} color={color} opacity={opacity} strokeWidth={2} /> : null;
  }
  if (type === 'text') {
    const fontSize = finite(node.fontSize, 20), anchor = node.align === 'center' ? x + w / 2 : node.align === 'right' ? x + w : x;
    const lines = wrapText(node.text || '', Math.max(1, w), fontSize);
    const numeric = !!id && !fraction && lines.length===1 && /[0-9]/.test(lines[0]) && !/password|pair-code|editor|keyboard|text-input|^input$/.test(id) && !('terminalRow' in node);
    const step = Math.max(1,Math.min(h,.90*fontSize));
    const measure = (s:string) => {
      if (!measureContext) return 0;
      measureContext.font = `${fontSize}px ${fontFamily}`;
      return measureContext.measureText(s).width;
    };
    return <g data-node={id} opacity={opacity}>
      <defs>
        <clipPath id={clipId}><rect x={x} y={y} width={Math.max(1,w)} height={Math.max(1,h)} /></clipPath>
        {numeric && <clipPath id={clipId+'-strip'}><rect x={x} y={y+Math.max(0,Math.min(h-step,.23*fontSize))} width={Math.max(1,w)} height={step} /></clipPath>}
      </defs>
      <g clipPath={`url(#${clipId})`} fill={color} fontSize={fontSize} fontFamily={fontFamily}
         textAnchor={node.align==='center'?'middle':node.align==='right'?'end':'start'}>
        {numeric ? <RollingSceneText key={[x,y,w,h,fontSize,node.align].join(':')} id={id} text={lines[0]} anchor={anchor} align={node.align} y={y} step={step} clipId={clipId} measure={measure}/>
          : <text dominantBaseline="text-before-edge">{lines.map((line,index)=><tspan key={index} x={anchor} y={y+index*fontSize*1.2}>{line}</tspan>)}</text>}
      </g>
    </g>;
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
  if (type === 'rect') {
    const rect=<rect data-node={id} className={node.motion?'scene-selection-motion':undefined} x={x} y={y} width={Math.max(1, w)} height={Math.max(1, h)} rx={finite(node.radius)} fill={color} opacity={opacity} />;
    if (!homeFrame || !node.cardPhoto || !node.cardOwner) return rect;
    return <>{rect}<CardPhoto owner={node.cardOwner} digest={node.cardPhoto} shade={node.cardShade??64} x={x} y={y} width={w} height={h} radius={finite(node.radius)} opacity={opacity}/></>;
  }
  if (type === 'line') return <line data-node={id} x1={x} y1={y} x2={x + w} y2={y + h} stroke={color} strokeWidth={finite(node.strokeWidth, 2)} strokeLinecap="round" opacity={opacity} />;
  if (type === 'progress') {
    if (node.variant === 'ring') {
      const size=Math.max(1,Math.min(w,h)), stroke=Math.max(1, Math.min(size/2,finite(node.strokeWidth,2)));
      const r=(size-stroke)/2, cx=x+w/2, cy=y+h/2, part=clamp(node.value || 0);
      return <g data-node={id} fill="none" opacity={opacity} strokeWidth={stroke} transform={`rotate(-90 ${cx} ${cy})`}>
        <circle cx={cx} cy={cy} r={r} stroke={node.background || '#414246'}/>
        <circle className="scene-ring" cx={cx} cy={cy} r={r} pathLength={100} stroke={color}
          strokeDasharray="100 100" strokeLinecap={part > 0 ? 'round' : 'butt'} strokeDashoffset={100*(1-part)}/>
      </g>;
    }
    const filled = w * clamp(node.value || 0);
    return <g data-node={id} opacity={opacity}>
      <rect x={x} y={y} width={Math.max(1, w)} height={Math.max(1, h)} rx={finite(node.radius)} fill={node.background || '#263244'} />
      <rect className={node.knobRadius == null ? 'scene-meter' : undefined}
        x={x} y={y} width={filled} height={h} rx={finite(node.radius)} fill={color} />
      {finite(node.knobRadius) > 0 && <circle cx={x + filled} cy={y + h / 2} r={node.knobRadius} fill={color} />}
    </g>;
  }
  const values = (node.values || []).map(v => finite(v));
  if (type === 'sparkline') {
    if (values.length < 2) return null;
    const min = finite(node.rangeMin, Math.min(...values)), max = finite(node.rangeMax, Math.max(...values)), range = max - min;
    const points = values.map((v, i) => ({
      x: x + clamp(node.xValues?.[i] ?? i / (values.length - 1)) * w,
      y: y + h - (range === 0 ? .5 : clamp((v - min) / range)) * h,
    }));
    return <Sparkline key={[x,y,w,h,color].join(':')} id={id} points={points} color={color} opacity={opacity}
      stroke={finite(node.strokeWidth, 2)} baseline={y+h} shade={!!node.background}/>;
  }
  if (type === 'bars') return <g data-node={id} opacity={opacity}>{values.map((v, i) => {
    const barWidth = Math.floor(w / values.length);
    const barHeight = Math.max(0, v) / Math.max(1, ...values) * h;
    const top = y + (h - barHeight) * (node.centered ? 0.5 : 1);
    return <rect key={values.length+':'+i} className={!node.centered && values.length <= 64 ? 'scene-bar' : undefined}
      x={x + i * barWidth} y={top} width={barWidth > 3 ? barWidth - 2 : 1} height={barHeight} rx={finite(node.radius)} fill={color} />;
  })}</g>;
  return null;
}

export default function Scene({ scene, card, photo, homeFrame, label = '卡片屏幕预览', onAction, scrollOffset }: { card?:InstalledCard; photo?:{owner:string;digest:string;shade:number;jpeg:string};homeFrame?:boolean;scene: CardScene & PhotoFields; label?: string; scrollOffset?: number; onAction?: (id:string,navigation?:'home')=>void }) {
  const point = scene.nodes.findIndex(n=>n.id?.includes('watch-digit-') && n.text==='.');
  const clip=useId().replace(/:/g,'')+'-lane';
  const lane=scene.scroll;
  const shift=lane ? lane.offset-Math.min(lane.maxOffset,Math.max(lane.minOffset,scrollOffset??lane.offset)) : 0;
  const framePhoto=homeFrame&&scene.cardOwner&&scene.cardPhoto?{owner:scene.cardOwner,digest:scene.cardPhoto,shade:scene.cardShade??64}:undefined;
  const background=photo??framePhoto??(card?.builtin&&typeof card.settings.dscBackground==='string'&&card.settings.dscBackground?{owner:card.manifest.id,digest:card.settings.dscBackground,shade:Number(card.settings.dscShade??64)}:undefined);
  const nodes=useMemo(()=>scene.nodes.slice(0,256).map((node,i)=><Node homeFrame={homeFrame} key={node.id} node={node} fraction={point>=0 && i>point && node.id?.includes('watch-digit-')} sceneWidth={scene.width}/>),[scene,point,homeFrame]);
  const touch=useRef<{pointer:number;x:number;y:number;cancelled:boolean}|null>(null);
  const renderAction=(a:NonNullable<CardScene['actions']>[number])=><rect key={'action:'+a.id}
    className="scene-hit" x={a.x} y={a.y} width={a.width} height={a.height} rx={Math.min(14,a.height*.24)}
    role="button" tabIndex={0} aria-label={a.label||a.id} aria-pressed={a.tabSelected}
    onPointerDown={e=>{if(e.isPrimary)touch.current={pointer:e.pointerId,x:e.clientX,y:e.clientY,cancelled:false};}}
    onPointerMove={e=>{const t=touch.current;if(t&&t.pointer===e.pointerId&&Math.hypot(t.x-e.clientX,t.y-e.clientY)>8)t.cancelled=true;}}
    onPointerCancel={()=>{if(touch.current)touch.current.cancelled=true;}}
    onClick={e=>{if(e.detail&&touch.current?.cancelled)return;onAction?.(a.id,a.navigation);}}
    onKeyDown={e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();if(!e.repeat)onAction?.(a.id,a.navigation);}}}/>;
  const actions=onAction ? (scene.actions??[]).map(renderAction) : [];
  const clipped=(items:React.ReactNode)=><g clipPath={`url(#${clip})`}><g transform={`translate(0 ${shift})`}>{items}</g></g>;
  return <svg role={onAction && scene.actions?.length ? 'group' : 'img'} aria-label={label} viewBox={`0 0 ${scene.width} ${scene.height}`} preserveAspectRatio="xMidYMid meet" className="card-scene" data-status={scene.dataStatus??'ready'} style={{background:scene.background}}>
    <rect width={scene.width} height={scene.height} fill={scene.background}/>
    {background&&<CardPhoto {...background} width={scene.width} height={scene.height}/>}
    {lane ? <>
      <defs><clipPath id={clip}><rect x={0} y={lane.top} width={scene.width} height={lane.height}/></clipPath></defs>
      {nodes.slice(0,lane.nodeStart)}{clipped(nodes.slice(lane.nodeStart,lane.nodeEnd))}{nodes.slice(lane.nodeEnd)}
      <rect x={scene.width-10} y={lane.top+(lane.offset-shift)*lane.height/lane.extent} width={4} rx={2} height={lane.height*lane.height/lane.extent} fill="#92969c" opacity={.65}/>
      {actions.slice(0,lane.actionStart)}{clipped(actions.slice(lane.actionStart,lane.actionEnd))}{actions.slice(lane.actionEnd)}
    </> : <>{nodes}{actions}</>}
  </svg>;
}
