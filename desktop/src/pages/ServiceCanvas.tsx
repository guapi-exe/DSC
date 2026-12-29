import { useLayoutEffect, useRef } from 'react';
import type { CardScene, InstalledCard } from '../types';
import Scene from '../Scene';

const allowed=/^(back|fleet|rooms|activity|dismiss|follow|page-next|page-prev|(?:tab|host|event|room)-[0-9]+|peek-[a-z]+)$/;

/** Preserve browser wheel, touch inertia and pointer capture. Buttons use the
 * same clipped coordinate space as the picture. No device commands here. */
export function ServiceCanvas({card,scene,label,offset,move,select}:{card?:InstalledCard;scene:CardScene;label:string;offset:number;move:(y:number)=>void;select:(id:string)=>void}){
  const area=useRef<HTMLDivElement>(null);
  const drag=useRef<{y:number;top:number;moved:boolean}|undefined>(undefined);
  const lane=scene.scroll;
  useLayoutEffect(()=>{
    const el=area.current;
    if(!el||!lane)return;
    const align=()=>{const y=offset*el.clientHeight/lane.height;if(Math.abs(y-el.scrollTop)>1)el.scrollTop=y;};
    align();const observer=new ResizeObserver(align);observer.observe(el);return ()=>observer.disconnect();
  },[lane,offset]);
  const shift=lane ? lane.offset-Math.max(lane.minOffset,Math.min(offset,lane.maxOffset)) : 0;
  const buttons=(inside:boolean)=>(scene.actions||[]).map((a,i)=>{
    if(!allowed.test(a.id)||!!(lane&&i>=lane.actionStart&&i<lane.actionEnd)!==inside)return null;
    const content=inside&&lane;
    const y=content?a.y-lane.top+lane.offset:a.y;
    const height=content?lane.height:scene.height;
    return <button key={a.id} className="cs-sim-action" type="button" aria-label={`预览：${a.label||a.id}`} onClick={e=>{
      if(content && (offset!==lane.offset-shift || (e.detail&&drag.current?.moved)))return;
      select(a.id);
    }} style={{left:a.x/scene.width*100+'%',top:y/height*100+'%',width:a.width/scene.width*100+'%',height:a.height/height*100+'%'}}/>;
  });
  return <><Scene card={card} scene={scene} label={label} scrollOffset={offset}/>{buttons(false)}
    {lane&&<div ref={area} className="cs-scroll" role="region" aria-label={label+'滚动区域'} tabIndex={0}
      style={{top:lane.top/scene.height*100+'%',height:lane.height/scene.height*100+'%'}}
      onScroll={e=>{const el=e.currentTarget;if(el.clientHeight>0)move(Math.max(0,Math.min(lane.extent-lane.height,Math.round(el.scrollTop*lane.height/el.clientHeight))));}}
      onPointerDown={e=>{drag.current=e.pointerType==='mouse'&&e.button===0?{y:e.clientY,top:e.currentTarget.scrollTop,moved:false}:undefined;}}
      onPointerMove={e=>{const p=drag.current;if(!p||!e.buttons||(!p.moved&&Math.abs(e.clientY-p.y)<4))return;
        if(!p.moved)e.currentTarget.setPointerCapture(e.pointerId);p.moved=true;e.currentTarget.scrollTop=p.top+p.y-e.clientY;}}
      onPointerCancel={()=>{drag.current=undefined;}}>
      <div aria-hidden="true" style={{height:lane.extent/lane.height*100+'%'}}/>{buttons(true)}
    </div>}
  </>;
}
