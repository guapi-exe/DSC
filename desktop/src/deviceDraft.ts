import type {DeviceSettings} from './types';
import type {IdleClockSettings, IdlePolicy} from '../../protocol/screensaver';

export type DeviceSettingsPatch = Omit<Partial<DeviceSettings>,'idleClock'|'idlePolicy'> & {
  idleClock?:Partial<IdleClockSettings>;
  idlePolicy?:Partial<IdlePolicy>;
};

export function draftSettings(base:DeviceSettings,patch:DeviceSettingsPatch):DeviceSettings {
  return {...base,...patch,idleClock:{...base.idleClock,...patch.idleClock},idlePolicy:{...base.idlePolicy,...patch.idlePolicy}};
}
export function changedSettings(base:DeviceSettings,next:DeviceSettings):DeviceSettingsPatch {
  const result:DeviceSettingsPatch={};
  for(const key of Object.keys(next) as Array<keyof DeviceSettings>){
    if(key==='idleClock'){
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
