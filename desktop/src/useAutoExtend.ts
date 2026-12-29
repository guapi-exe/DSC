import {useEffect, useState} from 'react';
import {canAutoExtend,command,desktopRuntime} from './bridge';

// Portable screen sharing starts manually until an independent display is
// explicitly selected for automatic connection. Never probe/capture from Home.
export function useAutoExtend() {
  const [ready,setReady]=useState(canAutoExtend);
  useEffect(()=>{
    if(canAutoExtend||!desktopRuntime)return;
    let alive=true, timer:number|undefined, request=0;
    const refresh=()=>{
      const id=++request;window.clearTimeout(timer);
      void command<boolean>('streaming_auto_ready').then(value=>{
        if(alive&&id===request)setReady(value);
      }).catch(()=>{if(alive&&id===request)timer=window.setTimeout(()=>{
        void command<boolean>('streaming_auto_ready').then(v=>{if(alive&&id===request)setReady(v);}).catch(()=>{});
      },800);});
    };
    refresh();window.addEventListener('focus',refresh);
    return ()=>{alive=false;window.clearTimeout(timer);window.removeEventListener('focus',refresh);};
  },[]);
  return ready;
}
