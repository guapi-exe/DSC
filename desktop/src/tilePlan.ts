import type {DeviceSettings,InstalledCard} from './types';

export type Span = 1|2|4;
export interface Tile {id:string; page:number; x:number; y:number; w:number; h:number; innerHeight:number}
// Keep in sync with the physical 1024-unit home canvas. Never split an item
// across rows or pages. Portrait groups rows, not pairs of narrow cards.
export function tilePlan(cards:InstalledCard[], spans:DeviceSettings['cardSpans'], portrait:boolean) {
  const height=portrait?1365:768, room=height-264, row=Math.floor((room-14)/2);
  let cursor=0;
  const tiles:Tile[]=cards.map(({manifest:{id}})=>{
    const requested=spans?.[id]??1;
    const span=portrait && requested===1?2:requested;
    cursor=Math.ceil(cursor/span)*span;
    const page=Math.floor(cursor/4),slot=cursor%4;
    const w=span===1?471:956, h=span===4?room:row;
    cursor+=span;
    return {id,page,x:34+slot%2*485,y:92+Math.floor(slot/2)*(row+14),w,h,innerHeight:(h>w*2/3?Math.floor(w*322/548):h)-(id==='ai-usage'?8:0)};
  });
  const pages=(tiles.at(-1)?.page??0)+1;
  const pageFor=(id:string)=>tiles.find(t=>t.id===id)?.page??0;
  const first=(page:number)=>tiles.find(t=>t.page===(page+pages)%pages)?.id;
  return {height,tiles,pages,pageFor,first};
}
