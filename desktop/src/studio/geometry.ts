import {fit,sizes,type Part,type Surface} from './model';
export type DragMode='move'|'resize';
export type Guides={x?:number;y?:number};
function snapTo(points:number[],targets:number[],epsilon:number){
  let distance=epsilon,delta=0,at:number|undefined;
  for(const pt of points)for(const line of targets){
    const diff=line-pt;
    if(Math.abs(diff)<distance){distance=Math.abs(diff);delta=diff;at=line;}
  }
  return {delta,at};
}
export function transform(item:Part,list:Part[],surface:Surface,deltaX:number,deltaY:number,mode:DragMode,snap:boolean,tolerance:number){
  const resize=mode==='resize',box=sizes[surface],move=fit({...item,...(resize?{w:Math.min(box.w-item.x,item.w+deltaX),h:Math.min(box.h-item.y,item.h+deltaY)}:{x:item.x+deltaX,y:item.y+deltaY})},surface);
  const guides:Guides={};
  if(snap){
    const tx=[0,box.w,box.w/2,28,box.w-28],ty=[surface==='detail'?72:0,box.h,box.h/2,surface==='detail'?88:24,box.h-24];
    for(const p of list)if(p.id!==item.id&&!p.hidden){tx.push(p.x,p.x+p.w/2,p.x+p.w);ty.push(p.y,p.y+p.h/2,p.y+p.h);}
    const a=snapTo(resize?[move.x+move.w]:[move.x,move.x+move.w/2,move.x+move.w],tx,tolerance);
    const b=snapTo(resize?[move.y+move.h]:[move.y,move.y+move.h/2,move.y+move.h],ty,tolerance);
    if(resize){move.w=Math.min(box.w-item.x,move.w+a.delta);move.h=Math.min(box.h-item.y,move.h+b.delta);}
    else{move.x+=a.delta;move.y+=b.delta;}
    guides.x=a.at;guides.y=b.at;
  }
  return {item:fit(move,surface),guides};
}

/** Click-to-add seeks an open gap. Explicit drops stay under the pointer. */
export function vacant(item:Part,items:Part[],surface:Surface){
  const box=sizes[surface],top=surface==='detail'?72:0;
  const content=items.filter(p=>!p.hidden&&p.kind!=='rect');
  const base=fit(item,surface),cx=Math.round((box.w-base.w)/2),cy=Math.round((box.h+top-base.h)/2);
  const xs=new Set([cx,16,box.w-16-base.w]),ys=new Set([cy,top+14,box.h-14-base.h]);
  for(const p of content){
    xs.add(p.x);xs.add(p.x+p.w+6);xs.add(p.x-base.w-6);
    ys.add(p.y);ys.add(p.y+p.h+6);ys.add(p.y-base.h-6);
  }
  let best=base,low=Infinity;
  for(const x of xs)for(const y of ys){
    if(x<5||y<top+5||x+base.w>box.w-5||y+base.h>box.h-5)continue;
    let score=(x-cx)**2+(y-cy)**2;
    for(const p of content){
      const dx=Math.min(x+base.w,p.x+p.w+3)-Math.max(x,p.x-3);
      const dy=Math.min(y+base.h,p.y+p.h+3)-Math.max(y,p.y-3);
      if(dx>0&&dy>0)score+=dx*dy*1e6;
      if(score>=low)break;
    }
    if(score<low){best={...base,x,y};low=score;}
  }
  return best;
}

export type Axis='x'|'y';
export type Alignment='start'|'middle'|'end'|'space';
export function bounds(parts:Part[]){
  const x=Math.min(...parts.map(p=>p.x)),y=Math.min(...parts.map(p=>p.y));
  return {x,y,w:Math.max(...parts.map(p=>p.x+p.w))-x,h:Math.max(...parts.map(p=>p.y+p.h))-y};
}
export const movable=(p:Part)=>!p.locked&&!p.hidden;
export function inMarquee(items:Part[],area:ReturnType<typeof bounds>){
  return items.filter(p=>movable(p)&&p.x>=area.x&&p.y>=area.y&&p.x+p.w<=area.x+area.w&&p.y+p.h<=area.y+area.h).map(p=>p.id);
}
export function patchParts(items:Part[],changed:Part[]){
  const byId=new Map(changed.map(p=>[p.id,p]));
  return items.map(p=>byId.get(p.id)??p);
}
/** Snap one envelope and apply the same delta to all members, even at an edge. */
export function translate(parts:Part[],items:Part[],surface:Surface,dx:number,dy:number,snap=false,tolerance=0){
  const box=bounds(parts),ids=new Set(parts.map(p=>p.id));
  const next=transform({...parts[0],...box,kind:'line'},items.filter(p=>!ids.has(p.id)),surface,dx,dy,'move',snap,tolerance);
  const x=next.item.x-box.x,y=next.item.y-box.y;
  return {parts:parts.map(p=>({...p,x:p.x+x,y:p.y+y})),guides:next.guides};
}
export function alignParts(parts:Part[],axis:Axis,how:Alignment){
  if(parts.length<2)return parts;
  const extent=axis==='x'?'w':'h',box=bounds(parts);
  if(how==='space'){
    const gap=(box[extent]-parts.reduce((total,p)=>total+p[extent],0))/(parts.length-1);
    if(parts.length<3||gap<0)return parts;
    let start=box[axis];
    const moved=[...parts].sort((a,b)=>a[axis]-b[axis]).map((p,i)=>{
      const pos=Math.round(start+i*gap);start+=p[extent];return {...p,[axis]:pos};
    });
    return patchParts(parts,moved);
  }
  const t=how==='start'?0:how==='middle'?.5:1;
  return parts.map(p=>({...p,[axis]:Math.round(box[axis]+t*(box[extent]-p[extent]))}));
}
