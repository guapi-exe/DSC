import {createContext,useLayoutEffect,useRef} from 'react';
import type {ScreenAppearance} from './types';

export type MotionMode=ScreenAppearance['motion'];
// Durations are elapsed milliseconds, independent of frame rate and distance.
// See device/src/motion_timing.h. Transform duration follows the gesture, not the number of frames.
export const cardTiming={press:64,release:105,selection:115,swipe:211,open:210,back:180,content:195,digits:190,chart:210,trend:320} as const;
export const CardMotion=createContext<MotionMode|undefined>(undefined);
const times={route:145,layout:182,pane:158,focus:cardTiming.selection,preview:145,...cardTiming};
export function motion(kind:keyof typeof times,mode?:MotionMode){
  const reduced=mode==='reduced'||document.hidden||window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
  return {duration:reduced?0:Math.round(times[kind]*(mode==='quick'&&times[kind]>90 ? .75 : 1)),easing:'cubic-bezier(.2,.78,.22,1)'};
}
export function enter(el:Element|null,kind:'pane'|'route'|'preview',mode?:MotionMode,direction=0){
  const opt=motion(kind,mode);if(!el||!opt.duration)return;
  return el.animate?.([{opacity:.76,transform:direction?'translateX('+direction*10+'px)':'translateY(3px)'},{opacity:1,transform:'none'}],opt);
}

type Box={x:number;y:number;w:number;h:number};
const boxOf=(node:HTMLElement):Box=>({x:node.offsetLeft,y:node.offsetTop,w:node.offsetWidth,h:node.offsetHeight});
const children=(el:HTMLElement)=>Array.from(el.querySelectorAll<HTMLElement>('[data-motion-key]'));
function stop(active:Map<HTMLElement,Animation>){
  for(const animation of active.values())animation.cancel();
  active.clear();
}
// Animate transforms only. Store the destination, read any interrupted transform
// before cancelling it, then animate the remaining delta from the visible frame.
export function useReflow<T extends HTMLElement>(revision:string,mode?:MotionMode){
  const ref=useRef<T>(null),boxes=useRef(new Map<string,Box>()),running=useRef(new Map<HTMLElement,Animation>());
  const extent=useRef('');
  useLayoutEffect(()=>{
    const parent=ref.current;
    if(!parent){stop(running.current);boxes.current.clear();extent.current='';return;}
    const measure=()=>parent.clientWidth+':'+parent.clientHeight;
    const size=measure(),resized=size!==extent.current;extent.current=size;
    const old=boxes.current,next=new Map<string,Box>(),active=running.current,opt=motion('layout',mode);
    const nodes=children(parent);
    const moves=nodes.map(node=>{
      const key=node.dataset.motionKey!,from=resized?undefined:old.get(key),to=boxOf(node);
      next.set(key,to);
      const tr=from&&active.has(node)?new DOMMatrixReadOnly(getComputedStyle(node).transform):null;
      return {node,from,to,tr};
    });
    stop(active);boxes.current=next;
    // CSS container units can change tile positions without a React edit.
    // Refresh resting geometry then, so the next move starts where it is visible.
    const observer=new ResizeObserver(()=>{
      const current=measure();if(current===extent.current||parent!==ref.current)return;
      extent.current=current;stop(active);
      boxes.current=new Map(children(parent).map(node=>[node.dataset.motionKey!,boxOf(node)]));
    });
    observer.observe(parent);
    if(!opt.duration||!old.size)return ()=>observer.disconnect();
    for(const {node,from,to,tr} of moves){
      if(!to.w||!to.h||!node.animate)continue;
      const dx=from?from.x-to.x+(tr?.e??0):0,dy=from?from.y-to.y+(tr?.f??0):0;
      const sx=from?from.w/to.w*(tr?.a??1):1,sy=from?from.h/to.h*(tr?.d??1):1;
      if(from&&Math.abs(dx)+Math.abs(dy)<.5&&Math.abs(1-sx)+Math.abs(1-sy)<.01)continue;
      const a=node.animate(from?[{transformOrigin:'0 0',transform:'translate('+dx+'px,'+dy+'px) scale('+sx+','+sy+')'},{transformOrigin:'0 0',transform:'none'}]:[{opacity:.5},{opacity:1}],opt);
      active.set(node,a);a.onfinish=()=>{if(active.get(node)===a)active.delete(node);};
    }
    return ()=>observer.disconnect();
  },[revision,mode]);
  useLayoutEffect(()=>()=>stop(running.current),[]);
  return ref;
}
