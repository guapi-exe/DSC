import type {DeviceSettings,GridLayout} from './types';
import {sameObject} from './equal';
import type {IdleClockSettings, IdlePolicy} from '../../protocol/screensaver';

export type DeviceSettingsPatch = Omit<Partial<DeviceSettings>,'idleClock'|'idlePolicy'> & {
  idleClock?:Partial<IdleClockSettings>;
  idlePolicy?:Partial<IdlePolicy>;
};

const gridAxes=['landscape','portrait'] as const;

/** Each orientation is one placement map. Empty maps reset an axis; omitted axes stay live. */
export function resolveGrid(original:GridLayout,edited:GridLayout,live:GridLayout){
  const grid={...live},patch:GridLayout={},conflicts:(keyof GridLayout)[]=[];
  for(const axis of gridAxes){
    const before=original[axis]??{},local=edited[axis]??{},device=live[axis]??{};
    if(sameObject(local,before)||sameObject(local,device))continue;
    if(!sameObject(before,device))conflicts.push(axis);
    grid[axis]=patch[axis]=local;
  }
  return {grid,patch,conflicts};
}

/** Reorder just the visible cards. Disabled cards keep their slots. */
export function orderedCards(all:string[],active:string[]){
  const visible=new Set(active);let i=0;
  return all.map(id=>visible.has(id)?active[i++]:id);
}

export function draftSettings(base:DeviceSettings,patch:DeviceSettingsPatch):DeviceSettings {
  return {...base,...patch,...(patch.gridLayout?{gridLayout:{...base.gridLayout,...patch.gridLayout}}:{}),
    idleClock:{...base.idleClock,...patch.idleClock},idlePolicy:{...base.idlePolicy,...patch.idlePolicy}};
}
export function changedSettings(base:DeviceSettings,next:DeviceSettings):DeviceSettingsPatch {
  const result:DeviceSettingsPatch={};
  for(const key of Object.keys(next) as Array<keyof DeviceSettings>){
    if(key==='gridLayout'){
      const {patch}=resolveGrid(base.gridLayout??{},next.gridLayout??{},base.gridLayout??{});
      if(Object.keys(patch).length)result.gridLayout=patch;
    }else if(key==='idleClock'){
      const idle:Partial<IdleClockSettings>={};
      for(const k of Object.keys(next.idleClock) as Array<keyof IdleClockSettings>){
        if(next.idleClock[k]!==base.idleClock[k])Object.assign(idle,{[k]:next.idleClock[k]});
      }
      if(Object.keys(idle).length)result.idleClock=idle;
    }else if(key==='idlePolicy'){
      const policy:Partial<IdlePolicy>={};
      for(const k of Object.keys(next.idlePolicy) as Array<keyof IdlePolicy>){
        if(next.idlePolicy[k]!==base.idlePolicy[k])Object.assign(policy,{[k]:next.idlePolicy[k]});
      }
      if(Object.keys(policy).length)result.idlePolicy=policy;
    }else if(JSON.stringify(next[key])!==JSON.stringify(base[key]))Object.assign(result,{[key]:next[key]});
  }
  return result;
}

/** Apply pending screen edits to a changed library without resurrecting removed positions. */
export function reconcileLibrary(base:DeviceSettings,patch:DeviceSettingsPatch,enabled:Set<string>){
  if(!Object.keys(patch).length)return patch;
  const next=draftSettings(base,patch),installed=new Set(base.cardOrder);
  if(patch.activeCardId&&!enabled.has(patch.activeCardId))next.activeCardId=base.activeCardId;
  if(patch.cardOrder){const order=patch.cardOrder.filter(k=>installed.has(k));next.cardOrder=[...order,...base.cardOrder.filter(k=>!order.includes(k))];}
  if(patch.cardSpans)next.cardSpans=Object.fromEntries(Object.entries(patch.cardSpans).filter(([k])=>installed.has(k)));
  if(patch.gridLayout){
    next.gridLayout={...next.gridLayout};
    for(const axis of ['landscape','portrait'] as const){
      const grid=patch.gridLayout[axis];if(grid)next.gridLayout[axis]=Object.fromEntries(Object.entries(grid).filter(([k])=>installed.has(k)));
    }
  }
  return changedSettings(base,next);
}
