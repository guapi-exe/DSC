import {useEffect, useRef, useState} from 'react';
import {command} from '../bridge';
import {useDesk} from '../context';
import Scene from '../Scene';
import {errorText} from '../ui';
import type {CardScene} from '../types';
import './calendar.css';

// The same Lua scene, state and action IDs as the screen. Opening the panel
// doesn't change the device's active card, brightness or theme.
export default function CalendarPanel({onBack}:{onBack:()=>void}) {
  const {app}=useDesk();
  const card=app.cards.find(c=>c.manifest.id==='calendar');
  const [scene,setScene]=useState<CardScene>();
  const [error,setError]=useState('');
  const action=useRef<(id?:string)=>void>(()=>{});
  const settings=JSON.stringify(card?.settings);
  useEffect(()=>{
    let alive=true, busy=false, refresh=false;
    let pending:string|undefined;
    const root=document.documentElement;
    async function load(id?:string){
      if(!alive)return;
      if(busy){if(id)pending=id;else refresh=true;return;}
      busy=true;
      try{
        if(id)await command('dispatch_card_event',{id:'calendar',event:{type:'action',id}});
        if(!alive)return;
        const result=await command<CardScene>('render_card_preview',{id:'calendar',width:1024,height:768,
          surface:'detail',theme:root.dataset.theme==='dark'?'dark':'light'});
        if(alive){setScene(result);setError('');}
      }catch(e){if(alive)setError(errorText(e));}
      finally{
        busy=false;
        if(pending || refresh){const next=pending; pending=undefined; refresh=false; void load(next);}
      }
    }
    action.current=load;
    const update=()=>{if(!document.hidden)void load();};
    const observer=new MutationObserver(update);
    observer.observe(root,{attributes:true,attributeFilter:['data-theme']});
    document.addEventListener('visibilitychange',update);
    const timer=window.setInterval(update,15000);
    update();
    return ()=>{alive=false;observer.disconnect();document.removeEventListener('visibilitychange',update);clearInterval(timer);};
  },[app.device.id,app.settings.timeZone,settings]);
  return <section className="dc-calendar" aria-label="日历">
    {error&&<p role="alert">{error} <button className="button" onClick={()=>action.current()}>重试</button></p>}
    {scene&&<Scene card={card} scene={scene} label="日历" onAction={(id,nav)=>nav==='home'?onBack():action.current(id)}/>}
    {!scene&&!error&&<span role="status">正在读取日历…</span>}
  </section>;
}
