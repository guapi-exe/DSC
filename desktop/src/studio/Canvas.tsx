import {useRef,useState,useLayoutEffect,type PointerEvent} from 'react';
import type {CardScene,ScreenAppearance} from '../types';
import {enter} from '../motion';
import Scene from '../Scene';
import {type Surface,type Part,type Frame,sizes,title} from './model';
import {transform,translate,inMarquee,bounds,type DragMode,type Guides} from './geometry';

type Props={surface:Surface;items:Part[];select:(ids:string[])=>void;selection:string[];multiple:boolean;
  scene:CardScene;snap:boolean;editing:boolean;preview:(parts:Part[]|null)=>void;commit:(parts:Part[])=>void;
  action:(id:string)=>void;motion?:ScreenAppearance['motion']};
type Position=Pick<PointerEvent,'clientX'|'clientY'|'altKey'>;
type Grip={parts:Part[];mode:DragMode|'area';pointer:number;left:number;top:number;scale:number;
  startX:number;startY:number;append:boolean;target?:string;live?:Part[];area?:Frame;
  sample?:Position;frame?:number;clean:()=>void};
const sameFrame=(a:Frame,b:Frame)=>a.x===b.x&&a.y===b.y&&a.w===b.w&&a.h===b.h;
const toggle=(ids:string[],id:string)=>ids.includes(id)?ids.filter(k=>k!==id):[...ids,id];
export default function Canvas({surface,items,scene,select,selection,multiple,snap,editing,preview,commit,action,motion}:Props){
  const ref=useRef<HTMLDivElement>(null),grip=useRef<Grip|null>(null),[lines,guide]=useState<Guides>({});
  const [area,box]=useState<Frame|null>(null),{w,h}=sizes[surface];
  const rect=(p:Frame)=>({left:p.x/w*100+'%',top:p.y/h*100+'%',width:p.w/w*100+'%',height:p.h/h*100+'%'});
  useLayoutEffect(()=>{
    const a=enter(ref.current,'pane',motion,surface==='detail'?1:-1);
    return ()=>a?.cancel();
  },[surface,motion]);
  // Keep only the newest move in a display frame. Finish with the actual
  // pointer-up coordinate even if the browser never painted that last move.
  function release(g:Grip){
    grip.current=null;
    if(g.frame!==undefined)cancelAnimationFrame(g.frame);
    g.clean();
  }
  function abort(){
    const g=grip.current;if(!g)return;
    release(g);preview(null);guide({});box(null);
  }
  useLayoutEffect(()=>()=>{if(grip.current)release(grip.current);},[]);
  const begin=(e:PointerEvent,item?:Part,mode:DragMode='move')=>{
    const el=ref.current;
    if(!editing||grip.current||!e.isPrimary||e.button!==0||item?.locked||!el)return;
    e.preventDefault();e.stopPropagation();
    const append=multiple||e.shiftKey||e.ctrlKey||e.metaKey;
    const current=items.filter(p=>selection.includes(p.id)&&!p.hidden&&!p.locked);
    const parts=item?(current.includes(item)?current:append?[...current,item]:[item]):[];
    if(item&&!current.includes(item)&&!append)select([item.id]);
    const rect=el.getBoundingClientRect(),scale=w/rect.width,inFlight=e.pointerId;
    el.setPointerCapture(inFlight);
    const esc=(key:KeyboardEvent)=>{if(key.key==='Escape'){key.preventDefault();key.stopPropagation();abort();}};
    window.addEventListener('keydown',esc,true);
    window.addEventListener('blur',abort);
    window.addEventListener('resize',abort);
    grip.current={parts,mode:item?mode:'area',pointer:inFlight,left:e.clientX,top:e.clientY,scale,
      startX:(e.clientX-rect.left)*scale,startY:(e.clientY-rect.top)*scale,append,target:item?.id,
      clean(){
        window.removeEventListener('keydown',esc,true);
        window.removeEventListener('blur',abort);
        window.removeEventListener('resize',abort);
        if(el.hasPointerCapture(inFlight))el.releasePointerCapture(inFlight);
      }};
  };
  function applyPoint(g:Grip,e:Position,last=false){
    const dx=e.clientX-g.left,dy=e.clientY-g.top;
    if(!g.sample&&Math.hypot(dx,dy)<3)return;
    if(g.mode==='area'){
      const {startX:x,startY:y}=g;
      const x1=Math.max(0,Math.min(w,x+dx*g.scale)),y1=Math.max(0,Math.min(h,y+dy*g.scale));
      g.area={x:Math.min(x,x1),y:Math.min(y,y1),w:Math.abs(x-x1),h:Math.abs(y-y1)};
      if(!last)box(g.area);return;
    }
    const args=[items,surface,dx*g.scale,dy*g.scale] as const,magnet=snap&&!e.altKey,epsilon=Math.min(9,g.scale*4);
    const next=g.parts.length>1?translate(g.parts,...args,magnet,epsilon)
      :transform(g.parts[0],...args,g.mode,magnet,epsilon);
    const parts='parts' in next?next.parts:[next.item];
    if(!last){
      guide(prev=>prev.x===next.guides.x&&prev.y===next.guides.y?prev:next.guides);
      if(!g.live||!sameFrame(g.live[0],parts[0]))preview(parts);
    }
    g.live=parts;
  }
  function move(e:PointerEvent){
    const g=grip.current;if(!g||g.pointer!==e.pointerId)return;
    if(!g.sample&&Math.hypot(e.clientX-g.left,e.clientY-g.top)<3)return;
    g.sample={clientX:e.clientX,clientY:e.clientY,altKey:e.altKey};
    if(g.frame===undefined)g.frame=requestAnimationFrame(()=>{
      g.frame=undefined;if(grip.current===g&&g.sample)applyPoint(g,g.sample);
    });
  }
  const end=(e:PointerEvent,cancel=false)=>{
    const g=grip.current;if(!g||g.pointer!==e.pointerId)return;
    if(cancel)return abort();
    applyPoint(g,e,true);release(g);preview(null);guide({});box(null);
    if(g.area){
      const ids=inMarquee(items,g.area);
      select(g.append?[...new Set([...selection,...ids])]:ids);
    }else if(g.live)commit(g.live);
    else if(g.target)select(g.append?toggle(selection,g.target):[g.target]);
    else select([]);
  };
  const members=items.filter(p=>selection.includes(p.id)&&!p.hidden&&!p.locked);
  return <div className="studio-page-canvas" data-surface={surface} data-editing={editing} ref={ref} style={{aspectRatio:w+'/'+h}}
    onPointerMove={move} onPointerUp={e=>end(e)} onPointerCancel={e=>end(e,true)} onLostPointerCapture={e=>end(e,true)}
    onPointerDown={e=>{if(e.target===e.currentTarget)begin(e);}}>
    <Scene scene={scene} label={surface==='detail'?'详情设计画布':'首页设计画布'} onAction={editing?undefined:action}/>
    {editing&&items.filter(p=>!p.hidden).map((p,i)=>{
      const active=selection.includes(p.id);
      return <button type="button" key={p.id} className="studio-bounds" aria-label={title(p)+'，图层 '+(i+1)} aria-pressed={active} disabled={p.locked}
        data-locked={p.locked} style={rect(p)}
        onPointerDown={e=>begin(e,p,'move')} onClick={e=>{if(!e.detail)select(multiple||e.shiftKey?toggle(selection,p.id):[p.id]);}}>
        {active&&members.length===1&&!p.locked&&!multiple&&<span className="studio-handle" title="拖动调整大小" onPointerDown={e=>begin(e,p,'resize')}/>}
      </button>;
    })}
    {editing&&members.length>1&&<i className="studio-envelope" style={rect(bounds(members))}/>}
    {area&&<i className="studio-marquee" style={rect(area)}/>}
    {lines.x!==undefined&&<i className="studio-guide vertical" style={{left:lines.x/w*100+'%'}}/>}
    {lines.y!==undefined&&<i className="studio-guide" style={{top:lines.y/h*100+'%'}}/>}
    {editing&&!items.some(p=>!p.hidden)&&<span className="studio-empty-canvas">从左侧添加组件</span>}
  </div>;
}
