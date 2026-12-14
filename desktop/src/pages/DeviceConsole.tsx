import { useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { Plug, RefreshCw } from 'lucide-react';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { errorText } from '../ui';
import PageActions from '../PageActions';
import '@xterm/xterm/css/xterm.css';

const sessionNames=['main','session2'] as const;
const retryDelays=[250,600,1200,2200];
type Status={available:boolean; tmuxAvailable:boolean; reason:string|null};
type Session={sessionId:string; name:string};
type Output={data:string; encoding:'base64'; cursor:number; closed:boolean; truncated?:boolean};
type Phase='offline'|'opening'|'live'|'retrying'|'closed'|'error';
const phaseNames:Record<Phase,string>={offline:'未连接',opening:'正在连接',live:'已连接',retrying:'恢复连接中',closed:'已断开',error:'连接中断'};

export default function DeviceConsole(){
  const {app,connect}=useDesk();
  const [selected,setSelected]=useState<typeof sessionNames[number]>('main');
  const [revision,setRevision]=useState(0);
  const [phase,setPhase]=useState<Phase>('offline');
  const [message,setMessage]=useState('');
  const [hasScreen,setHasScreen]=useState(false);
  const host=useRef<HTMLDivElement>(null);
  const sequence=useRef<Promise<void>>(Promise.resolve());
  const canConnect=desktopRuntime&&!app.demoMode&&app.device.connected;
  const identity=app.device.id+'\n'+app.device.address;
  useEffect(()=>{
    if(!host.current)return;
    let active=true, sessionId='', cursor=0, failures=0, readTimer=0, fitTimer=0;
    let writes=Promise.resolve();
    setHasScreen(false);setMessage('');setPhase(canConnect?'opening':'offline');
    const term=new Terminal({fontFamily:'Consolas, monospace',fontSize:14,scrollback:2000,disableStdin:true,cursorBlink:false,theme:{background:'#1c1c1e',foreground:'#e9e9e8',cursor:'#e6e6e5',selectionBackground:'#57595e'}});
    const fit=new FitAddon();term.loadAddon(fit);term.open(host.current);
    const fitSize=()=>{
      const size=fit.proposeDimensions();
      if(size && Number.isInteger(size.cols) && Number.isInteger(size.rows))
        term.resize(Math.min(300,Math.max(20,size.cols)),Math.min(120,Math.max(5,size.rows)));
    };
    fitSize();
    const observer=new ResizeObserver(()=>{clearTimeout(fitTimer);fitTimer=window.setTimeout(()=>{if(active)fitSize();},65);});observer.observe(host.current);
    const setInput=(on:boolean)=>{term.options.disableStdin=!on;term.options.cursorBlink=on;};
    const onInput=term.onData(data=>{
      if(!active||!sessionId||term.options.disableStdin)return;
      writes=writes.then(async()=>{if(active && sessionId)await command('write_device_terminal',{sessionId,data});})
        .catch(e=>{if(active)setMessage('输入未确认 · '+errorText(e));});
    });
    const resize=term.onResize(({cols,rows})=>{if(active && sessionId)void command('resize_device_terminal',{sessionId,cols,rows}).catch(e=>{if(active)setMessage(errorText(e));});});
    const read=async()=>{
      try{
        const next=await command<Output>('read_device_terminal',{sessionId,cursor});
        if(!active)return;
        if(next.encoding!=='base64')throw new Error('终端输出编码不受支持');
        if(next.truncated){term.clear();setMessage('较早的输出已超出设备缓冲区。');}
        if(next.data){
          const bytes=Uint8Array.from(atob(next.data),ch=>ch.charCodeAt(0));
          await new Promise<void>(resolve=>term.write(bytes,resolve));
        }
        if(!active)return;
        cursor=next.cursor;
        if(next.closed){setInput(false);setPhase('closed');setMessage('当前终端连接已结束。');return;}
        if(failures){failures=0;setInput(true);setMessage('');setPhase('live');}
        readTimer=window.setTimeout(()=>void read(),next.data?18:100);
      }catch(e){
        if(!active)return;
        setInput(false);
        if(failures<retryDelays.length){
          setPhase('retrying');
          readTimer=window.setTimeout(()=>void read(),retryDelays[failures++]);
        }else{setPhase('error');setMessage('暂时无法读取终端，可重新连接此会话。'+errorText(e));}
      }
    };
    const detach=async(id:string)=>{if(id)await command('close_device_terminal',{sessionId:id}).catch(()=>{});};
    const attach=async()=>{
      if(!active || !canConnect)return;
      try{
        const status=await command<Status>('get_device_console_status');
        if(!active)return;
        if(!status.available || !status.tmuxAvailable)throw new Error(status.reason || '设备未提供可用的 tmux 终端。');
        const cols=term.cols,rows=term.rows;
        const remote=await command<Session>('open_device_terminal',{cols,rows,session:selected});
        if(!active){await detach(remote.sessionId);return;}
        sessionId=remote.sessionId;
        setHasScreen(true);setPhase('live');setInput(true);
        if(term.cols!==cols || term.rows!==rows)void command('resize_device_terminal',{sessionId,cols:term.cols,rows:term.rows}).catch(()=>{});
        term.focus();void read();
      }catch(e){if(active){setPhase('error');setMessage(errorText(e));}}
    };
    // Defer the open beyond StrictMode's setup/cleanup probe and serialize changes of attachment.
    const openTimer=window.setTimeout(()=>{sequence.current=sequence.current.then(attach);},0);
    return ()=>{
      active=false;clearTimeout(openTimer);clearTimeout(readTimer);clearTimeout(fitTimer);
      observer.disconnect();onInput.dispose();resize.dispose();term.dispose();
      const id=sessionId;sessionId='';if(id)sequence.current=sequence.current.then(()=>detach(id));
    };
  },[identity,canConnect,selected,revision]);

  const idle=!desktopRuntime?'设备终端需要桌面应用。':app.demoMode?'退出演示模式后可打开设备终端。':!app.device.connected?'连接设备后即可进入终端。':phase==='opening'?'正在连接 '+selected+'…':message;
  return <div className="console-page"><PageActions>
    <div className="console-sessions" role="group" aria-label="终端会话">{sessionNames.map(name=><button key={name} type="button" disabled={!canConnect} aria-pressed={name===selected} onClick={()=>setSelected(name)}>{name}</button>)}</div>
    {canConnect ? <button className="button" disabled={phase==='opening'} onClick={()=>setRevision(v=>v+1)}><RefreshCw size={14}/>重新连接</button>
      : desktopRuntime && !app.demoMode && <button className="button" onClick={connect}><Plug size={14}/>连接设备</button>}
    </PageActions>
    <div className="device-terminal-frame console-workspace" aria-label="设备终端输出">
      <div className="device-terminal-emulator" ref={host}/>
      {!hasScreen && <div className="device-terminal-idle" role="status">{idle}</div>}
    </div>
    <div className="console-footer"><span role="status"><i data-live={phase==='live'}/>{phaseNames[phase]}</span>
      {hasScreen && message && <small role="status">{message}</small>}</div>
  </div>;
}
