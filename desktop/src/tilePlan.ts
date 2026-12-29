import type {DeviceSettings,InstalledCard,HomeSize,HomeGrid,GridLayout,HomePlacement} from './types';

export type Span = 1|2|4;
export interface Tile extends HomePlacement {id:string;page:number;x:number;y:number;w:number;h:number;innerHeight:number}
export const orientationKey=(portrait:boolean)=>portrait?'portrait':'landscape';
export const shapeMask={small:1,wide:3,tall:5,full:15};
export const anchor=(cell:number,size:HomeSize)=>size==='full'?cell&~3:size==='tall'?cell&~2:size==='wide'?cell&~1:cell;
export const tileMask=(p:HomePlacement)=>shapeMask[p.size]<<(p.cell%4);
const valid=(p:HomePlacement,portrait:boolean)=>Number.isInteger(p.cell)&&p.cell>=0&&p.cell<256&&
  Object.hasOwn(shapeMask,p.size)&&(!portrait||p.size==='wide'||p.size==='full')&&anchor(p.cell,p.size)===p.cell;
export function tileRect(cell:number,size:HomeSize,portrait:boolean){
  const room=portrait?1101:504,row=Math.floor((room-14)/2),slot=cell%4;
  return {x:34+slot%2*485,y:92+Math.floor(slot/2)*(row+14),w:size==='small'||size==='tall'?471:956,h:size==='tall'||size==='full'?room:row};
}
// Resolve in cardOrder, then compact empty pages only. Never close a hole inside a page.
// Existing serial packing remains byte-for-byte compatible when no anchors are set.
export function arrange(ids:string[],spans:DeviceSettings['cardSpans'],portrait:boolean,items:HomeGrid={},priority?:string){
  const used=new Uint8Array(64), grid=new Map<string,HomePlacement>();
  const pin=(id:string,p?:HomePlacement)=>{
    if(!p||!valid(p,portrait)||grid.has(id))return false;
    const page=p.cell>>2,mask=tileMask(p);
    if(used[page]&mask)return false;
    used[page]|=mask;grid.set(id,{cell:p.cell,size:p.size});return true;
  };
  if(priority&&ids.includes(priority))pin(priority,items[priority]);
  for(const id of ids)pin(id,items[id]);
  const manual=grid.size>0;
  let cursor=0;
  for(const id of ids){
    if(grid.has(id))continue;
    const n=spans?.[id]??1,req=items[id];
    const size=req&&valid(req,portrait)?req.size:n===4?'full':portrait||n===2?'wide':'small';
    for(let cell=manual?0:cursor;cell<256;cell++){
      if(!pin(id,{cell,size}))continue;
      cursor=cell+(size==='full'?4:size==='wide'?2:1);break;
    }
  }
  const base:number[]=[];let pages=0;
  used.forEach((mask,i)=>{if(mask)base[i]=pages++*4;});
  for(const p of grid.values())p.cell=base[p.cell>>2]+p.cell%4;
  return Object.fromEntries(grid) as HomeGrid;
}
export function tilePlan(cards:InstalledCard[],spans:DeviceSettings['cardSpans'],portrait:boolean,layout?:GridLayout){
  const ids=cards.map(c=>c.manifest.id), grid=arrange(ids,spans,portrait,layout?.[orientationKey(portrait)]);
  const tiles:Tile[]=ids.map((id,i)=>{
    const {cell,size}=grid[id],{x,y,w,h}=tileRect(cell,size,portrait);
    const [major,minor]=cards[i].manifest.version?.split('.').map(Number)??[];
    const nativePortrait=cards[i].manifest.settings?.some(item=>item.key==='dscDensity')||cards[i].builtin&&id==='weather'&&size==='full'&&h>w&&(major>1||(major===1&&minor>=1));
    return {id,cell,size,page:cell>>2,x,y,w,h,innerHeight:(!nativePortrait&&h>w*2/3?Math.floor(w*322/548):h)-(id==='ai-usage'?8:0)};
  }).sort((a,b)=>a.cell-b.cell);
  const pages=(tiles.at(-1)?.page??0)+1;
  const pageFor=(id:string)=>tiles.find(t=>t.id===id)?.page??0;
  const first=(page:number)=>tiles.find(t=>t.page===((page%pages)+pages)%pages)?.id;
  return {height:portrait?1365:768,tiles,pages,pageFor,first,grid};
}
// Keep non-overlapping anchors. Swap where possible; only displaced cards reflow.
export function place(ids:string[],grid:HomeGrid,portrait:boolean,id:string,target:number,size:HomeSize){
  if(!grid[id]||!ids.includes(id))return grid;
  const cell=anchor(target,size),next={...grid,[id]:{cell,size}};
  if(!valid(next[id],portrait))return grid;
  const displaced=ids.filter(k=>k!==id&&(grid[k].cell>>2)===(cell>>2)&&(tileMask(grid[k])&tileMask(next[id])));
  if(displaced.length===1){
    const other=displaced[0],shape=grid[other].size;
    const swap={cell:anchor(grid[id].cell,shape),size:shape};
    if(!ids.some(k=>k!==other&&(next[k].cell>>2)===(swap.cell>>2)&&(tileMask(next[k])&tileMask(swap))))next[other]=swap;
  }
  return arrange(ids,{},portrait,next,id);
}
