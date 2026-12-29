import {check, uid, type Design, type Surface, type Part} from './model';
import {design} from './templates';
import {sameObject} from '../equal';

export interface Frame {doc:Design; surface:Surface; selected:string; selection?:string[]}
export interface Session {current:Frame; past:Frame[]; future:Frame[]; group?:string; stamp?:number}
export type Edit={type:'set';frame:Frame;group?:string;stamp:number}|{type:'focus';surface:Surface;selected:string;selection?:string[]}|{type:'undo'|'redo'}|{type:'reset';frame:Frame};
export const begin=(current:Frame):Session=>({current,past:[],future:[]});
export function reduce(s:Session,action:Edit):Session {
  const {current,past,future}=s;
  switch(action.type){
    case 'reset':return begin(action.frame);
    case 'focus':return {...s,group:undefined,current:{...current,surface:action.surface,selected:action.selected,selection:action.selection}};
    case 'set':{
      if(sameObject(action.frame.doc,current.doc))return s;
      // A continuous colour/typing edit is one undo. A fresh drag is always its own edit.
      const coalesce=action.group&&action.group===s.group&&action.stamp-(s.stamp??0)<700;
      return {current:action.frame,past:coalesce?past:[...past.slice(-79),current],future:[],group:action.group,stamp:action.stamp};
    }
    case 'undo':return past.length?{current:past[past.length-1],past:past.slice(0,-1),future:[current,...future]}:s;
    case 'redo':return future.length?{current:future[0],past:[...past,current],future:future.slice(1)}:s;
  }
}
export interface Draft {doc:Design;surface:Surface;revision:string;updated:number}
const prefix='dsc.studio.1.draft.',favorites='dsc.studio.1.parts';
export function loadDraft(id:string):Draft|null{
  try{
    const raw=localStorage.getItem(prefix+id);
    if(!raw||raw.length>150000)return null;
    const {doc,surface,revision,updated}=JSON.parse(raw) as Draft;
    if(doc.id!==id||!Number.isFinite(updated)||typeof revision!=='string'||!revision||!['preview','detail'].includes(surface))return null;
    return {doc:check(doc),surface,revision,updated};
  }catch{return null;}
}
export function allDrafts(){
  try{return Object.keys(localStorage).filter(k=>k.startsWith(prefix)).map(k=>loadDraft(k.slice(prefix.length))).filter((d):d is Draft=>!!d).sort((a,b)=>b.updated-a.updated);}
  catch{return [];}
}
export function writeDraft(doc:Design,surface:Surface,revision:string){
  localStorage.setItem(prefix+doc.id,JSON.stringify({doc:check(doc),surface,revision,updated:Date.now()}));
}
export function discard(id:string){try{localStorage.removeItem(prefix+id);}catch{ /* optional when storage is disabled */ }}
export function bookmarks():Part[]{
  try{
    const data=JSON.parse(localStorage.getItem(favorites)??'[]') as Part[];
    if(!Array.isArray(data)||data.length>24)return [];
    // Validate in the larger canvas without storing the original project or any live readings.
    return check({...design('blank'),detail:data}).detail;
  }catch{return [];}
}
export function saveParts(items:Part[]){
  if(items.length>24)throw Error('最多收藏 24 个组件，请先移除不再使用的组件。');
  localStorage.setItem(favorites,JSON.stringify(items));return items;
}
export const clonePart=(p:Part):Part=>({...p,id:uid(),locked:false,hidden:false});
