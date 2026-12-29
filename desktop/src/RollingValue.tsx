import './rolling-value.css';
import { useContext } from 'react';
import { CardMotion, motion } from './motion';
import {motionDisabled, onDisplayFrame} from './displayClock';
import { type CSSProperties, useLayoutEffect, useMemo, useRef, useState } from 'react';

// Mirror device/src/digit_motion.h: a carry moves with the whole reading,
// not with the lexical direction of that particular digit (59 -> 00).
type Cell = { from: number; to: number; dir: number };
const field = /[+\-−]?\d+(?:,\d+)*(?::\d+)*(?:\.\d+)?/g;

function compare(a: string, b: string, fraction = false) {
  if (fraction) {
    const length = Math.max(a.length,b.length);
    a = a.padEnd(length,'0'); b = b.padEnd(length,'0');
  } else {
    a = a.replaceAll(',','').replace(/^0+/,''); b = b.replaceAll(',','').replace(/^0+/,'');
  }
  if (a.length !== b.length) return a.length < b.length ? 1 : -1;
  return a === b ? 0 : a < b ? 1 : -1;
}
// Match the actual Token and byte formatters; B in 1.02B is not B/s.
function unitAt(text: string, pos: number) {
  const tail = text.slice(pos);
  const bytes = /^ ([KMGT]?)(B\/s|iB)/.exec(tail);
  if (bytes) return {family:bytes[2], rank:' KMGT'.indexOf(bytes[1]), space:true};
  const token = /^[kMB](?![A-Za-z/])/.exec(tail);
  return {family:'tokens', rank:token ? ' kMB'.indexOf(token[0]) : 0, space:false};
}
function plan(from: string, to: string, id: string) {
  if (from===to || !from || !to || from.length>48 || to.length>48 || /[\r\n\t\uD800-\uDFFF]/.test(from+to)) return;
  const old=Array.from(from.matchAll(field)), next=Array.from(to.matchAll(field));
  if (!old.length || old.length!==next.length) return;
  const cells: Cell[]=[];
  let i=0,j=0;
  function pair(left=true,right=true) {
    cells.push({from:left?i++:-1, to:right?j++:-1, dir:0});
  }
  function columns(x:string,y:string,decimal=false) {
    const length=Math.max(x.length,y.length);
    for(let k=0;k<length;k++) pair(decimal?k<x.length:k>=length-x.length,decimal?k<y.length:k>=length-y.length);
  }
  for(let n=0;n<old.length;n++) {
    const a=old[n],b=next[n];
    if(from.slice(i,a.index)!==to.slice(j,b.index)) return;
    while(i<a.index!) pair();
    const begin=cells.length;
    const signedA=/^[+\-−]/.test(a[0]),signedB=/^[+\-−]/.test(b[0]);
    if(signedA||signedB)pair(signedA,signedB);
    const [aInt,aFrac='']=a[0].slice(Number(signedA)).split('.');
    const [bInt,bFrac='']=b[0].slice(Number(signedB)).split('.');
    const x=aInt.split(':'),y=bInt.split(':');
    if(x.length!==y.length)return;
    let dir=0;
    for(let k=0;k<x.length;k++) {
      if(k)pair();
      dir ||= compare(x[k],y[k]);
      columns(x[k],y[k]);
    }
    if(aFrac||bFrac) {
      pair(!!aFrac,!!bFrac);
      dir ||= compare(aFrac,bFrac,true);
      columns(aFrac,bFrac,true);
    }
    const u=unitAt(from,i),v=unitAt(to,j);
    if(u.family===v.family && u.rank!==v.rank) {
      dir=u.rank<v.rank?1:-1;
      if(u.space)pair();
      pair(!!u.rank,!!v.rank);
    }
    const negA=/^[-−]/.test(a[0]),negB=/^[-−]/.test(b[0]);
    if(negA!==negB)dir=negA?1:-1;
    else if(negA)dir=-dir;
    if(id.includes('watch-digit-') || (id.includes('time')&&!id.includes('timer')&&x.length>1&&x[0]==='23'&&y[0]==='00'))dir=1;
    for(let k=begin;k<cells.length;k++) {
      const c=cells[k];
      if(from[c.from]===to[c.to])continue;
      if(!dir)return;
      c.dir=dir;
    }
  }
  if(from.slice(i)!==to.slice(j))return;
  while(i<from.length)pair();
  return cells;
}

type Roll = { from: string; to: string; cells: Cell[]; phase: number; start: number };
function useRoll(text: string, id: string, cssOnly=false) {
  const duration=motion('digits',useContext(CardMotion)).duration;
  const previous=useRef(text), latest=useRef(text), cancel=useRef<(() => void) | null>(null);
  const [roll,setRoll]=useState<Roll>();
  useLayoutEffect(()=>()=>{cancel.current?.();cancel.current=null;},[id]);
  useLayoutEffect(()=>{
    latest.current=text;
    function settle(){
      cancel.current?.();cancel.current=null;previous.current=latest.current;setRoll(undefined);
    }
    if(!duration||motionDisabled()||!(/\d/).test(text)){settle();return;}
    if(cancel.current)return;
    function begin(){
      const from=previous.current,to=latest.current,cells=plan(from,to,id);
      previous.current=to;
      if(!cells){settle();return;}
      const start=performance.now();
      const tick=(now:number,skip:boolean)=>{
        const t=Math.max(0,now-start)/duration;
        if(skip){settle();return;}
        if(t>=1){begin();return;}
        // Ordinary labels animate their transform in CSS; only SVG needs sampled positions.
        if(!cssOnly||now===start)setRoll({from,to,cells,start,phase:t*t*(3-2*t)});
        cancel.current=onDisplayFrame(tick);
      };
      tick(start,false);
    }
    begin();
  },[text,id,cssOnly,duration]);
  return roll;
}

type SceneReading = {
  id: string; text: string; anchor: number; y: number; step: number;
  align?: string; clipId: string; measure: (value: string) => number;
};
function positions(text:string, props:SceneReading) {
  const scale = props.align==='center' ? .5 : props.align==='right'?1:0;
  const start = props.anchor-scale*props.measure(text);
  return Array.from({length:text.length},(_,i)=>start+props.measure(text.slice(0,i)));
}
export function RollingSceneText(props:SceneReading) {
  const {text,id,anchor,y,step}=props;
  const roll=useRoll(text,id);
  const xs=useMemo(()=>roll ? [positions(roll.from,props),positions(roll.to,props)] : undefined,
    [roll?.from,roll?.to,anchor,props.align]);
  if(!roll||!xs)return <text dominantBaseline="text-before-edge" x={anchor} y={y}>{text}</text>;
  const {cells,phase,from,to}=roll;
  return <g textAnchor="start" xmlSpace="preserve" data-roll="active">{cells.map(({from:a,to:b,dir},k)=>{
    const x0=xs[0][a]??xs[1][b],x1=xs[1][b]??x0;
    // A new leading place slides in alongside the units column, without
    // covering the digit next to it as 9 becomes 10 (or the reverse).
    let x=x0+(x1-x0)*phase;
    if(a<0||b<0){
      const next=cells.slice(k+1).find(cell=>cell.from>=0&&cell.to>=0);
      if(next) x+=(xs[0][next.from]-xs[1][next.to])*(a<0?1-phase:-phase);
    }
    if(!dir)return <text dominantBaseline="text-before-edge" key={k} x={x} y={y}>{from[a]}</text>;
    return <text dominantBaseline="text-before-edge" key={k} clipPath={`url(#${props.clipId}-strip)`}>
      {a>=0&&<tspan x={x} y={y-dir*step*phase} opacity={1-.45*phase*phase}>{from[a]}</tspan>}
      {b>=0&&<tspan x={x} y={y+dir*step*(1-phase)} opacity={1-.45*(1-phase)*(1-phase)}>{to[b]}</tspan>}
    </text>;
  })}</g>;
}

// Outgoing ink is a CSS glyph so selection and textContent contain only the
// new reading. bdi avoids inheriting the page's label/span layout rules.
export function RollingValue({text,clock=false}:{text:string|number;clock?:boolean}) {
  const value=String(text);
  const duration=motion('digits',useContext(CardMotion)).duration;
  const roll=useRoll(value,clock?'time':'metric',true);
  if(!roll)return <>{value}</>;
  const {cells,from,to}=roll;
  const style={'--roll-ms':`${duration}ms`} as CSSProperties;
  return <bdi key={roll.start} className="dsc-roll" dir="ltr" role="img" aria-label={value} style={style}>
    {cells.map(({from:a,to:b,dir},i)=>{
      if(!dir)return from[a];
      return <bdi key={i} aria-hidden="true" data-old={from[a]??''} data-dir={dir}
        data-width={a<0?'enter':b<0?'leave':undefined}>
        <bdi>{to[b]??''}</bdi>
      </bdi>;
    })}
  </bdi>;
}
