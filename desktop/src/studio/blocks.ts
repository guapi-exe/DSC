import {bounds,vacant} from './geometry';
import {check,fit,sizes,uid,type Part,type Surface} from './model';

export type Block={id:string;name:string;parts:Part[]};
const key='dsc.studio.1.blocks';
const safeId=/^p[a-z0-9]{1,24}$/;
function verified(block:Block):Block{
  if(!block||typeof block.id!=='string'||!safeId.test(block.id)||typeof block.name!=='string'||
    !block.name.trim()||[...block.name].length>26||!Array.isArray(block.parts)||block.parts.length<2)throw Error('请填写组合名称。');
  const parts=check({format:1,id:'studio-block',name:'组合',version:'1.0.0',theme:'system',accent:'#428E80',preview:[],detail:block.parts}).detail;
  return {id:block.id,name:block.name.trim(),parts};
}
/** Store plain component definitions on a neutral canvas, never the enclosing card or data snapshots. */
export function makeBlock(name:string,selection:Part[]):Block{
  const offset=bounds(selection);
  const parts=selection.map(p=>({...p,x:p.x-offset.x,y:p.y-offset.y+72,hidden:false,locked:false}));
  return verified({name,id:uid(),parts});
}
export function readBlocks():Block[]{
  try{
    const raw=localStorage.getItem(key);if(!raw||raw.length>750000)return [];
    const entries=JSON.parse(raw);if(!Array.isArray(entries)||entries.length>24)return [];
    const result:Block[]=[];
    for(const item of entries){
      try{const block=verified(item);if(!result.some(b=>b.id===block.id))result.push(block);}
      catch{/* Ignore just the damaged entry. */}
    }
    return result;
  }catch{return [];}
}
export function storeBlocks(blocks:Block[]){
  if(blocks.length>24)throw Error('最多收藏 24 个组合，请先移除不再使用的组合。');
  const clean=blocks.map(verified);localStorage.setItem(key,JSON.stringify(clean));return clean;
}
/** Use uniform downscaling only when moving to a smaller surface. Never scale up. */
export function instantiate(block:Block,items:Part[],surface:Surface,x?:number,y?:number){
  const g=bounds(block.parts),screen=sizes[surface],top=surface==='detail'?72:0;
  const scale=Math.min(1,screen.w/g.w,(screen.h-top)/g.h);
  const w=Math.round(g.w*scale),h=Math.round(g.h*scale);
  const frame={...block.parts[0],kind:'line' as const,x:0,y:top,w,h};
  const point=x===undefined||y===undefined?vacant(frame,items,surface):fit({...frame,x:x-w/2,y:y-h/2},surface);
  return block.parts.map(p=>fit({...p,id:uid(),locked:false,hidden:false,
    x:point.x+Math.round((p.x-g.x)*scale),y:point.y+Math.round((p.y-g.y)*scale),
    w:Math.round(p.w*scale),h:Math.round(p.h*scale),font:p.font*scale,radius:p.radius*scale},surface));
}
