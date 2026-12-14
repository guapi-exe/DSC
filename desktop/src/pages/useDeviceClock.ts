import { useCallback, useEffect, useRef, useState } from 'react';
import type { ClockAction, ClockSnapshot } from '../../../protocol/clock';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { useWindowVisible } from '../visibility';
import { errorText } from '../ui';

export function useDeviceClock() {
  const { app } = useDesk();
  const online = desktopRuntime && app.device.connected && !app.demoMode;
  const visible = useWindowVisible();
  const [record, setRecord] = useState<{snapshot:ClockSnapshot;at:number} | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const pending = useRef<{key:string;action:ClockAction}|null>(null);
  const [actionError,setActionError] = useState('');
  const generation = useRef(0);
  const revision = useRef(0);
  const accept = useCallback((snapshot: ClockSnapshot) => {
    setRecord({snapshot,at:performance.now()});
    setError('');
  }, []);
  useEffect(() => {
    const current = ++generation.current;
    let timer:number|undefined;
    function valid(){return current===generation.current;}
    lock.current=false;
    setBusy(false);
    setRecord(null);
    setError('');
    async function read(){
      const started=revision.current;
      if (!lock.current) {
        try {
          const snapshot=await command<ClockSnapshot>('device_clock_state');
          if(valid() && started===revision.current)accept(snapshot);
        } catch(e) {
          if(valid() && started===revision.current){setRecord(null);setError(errorText(e));}
        }
      }
      if(valid())timer=window.setTimeout(read,2500);
    }
    if(visible && online)void read();
    return ()=>{generation.current++;window.clearTimeout(timer);};
  },[app.device.id,app.device.address,visible,online,accept]);
  async function perform(action?:ClockAction) {
    if(!online || !record || lock.current)return false;
    const current=generation.current;
    const key=JSON.stringify(action);
    if(action && pending.current?.key!==key){
      pending.current={key,action:{...action,id:crypto.randomUUID(),expectedRevision:record.snapshot.revision}};
    }
    lock.current=true;revision.current++;setBusy(true);setActionError('');
    try{
      const snapshot=action
        ? await command<ClockSnapshot>('device_clock_action',{action:pending.current!.action})
        : await command<ClockSnapshot>('device_clock_sync_time');
      if(current!==generation.current)return false;
      if(action)pending.current=null;
      accept(snapshot);
      return true;
    }catch(e){
      const message=errorText(e);
      if(current===generation.current){
        if(/409|revision conflict|stale revision|版本冲突/i.test(message))pending.current=null;
        setActionError(message);
        try{
          const latest=await command<ClockSnapshot>('device_clock_state');
          if(current===generation.current)accept(latest);
        }catch{
          if(current===generation.current)setRecord(null);
        }
      }
      return false;
    }finally{
      if(current===generation.current){lock.current=false;setBusy(false);}
    }
  }
  return {record,error:actionError||error,busy,online,act:(action:ClockAction)=>perform(action),syncTime:()=>perform()};
}
