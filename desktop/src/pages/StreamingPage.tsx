import { createPortal } from 'react-dom';
import {useCallback,useEffect,useRef,useState} from 'react';
import {Cable,Cast,ChevronDown,Monitor,Play,Plug,RefreshCw,SlidersHorizontal,Square,Waypoints,Wifi} from 'lucide-react';
import type {StreamingConfig,StreamingWorkspace} from '../../../protocol/streaming';
import {canSendDesktop,command,desktopRuntime} from '../bridge';
import {useDesk,useDirtyGuard} from '../context';
import {errorText,Toggle} from '../ui';
import PageActions from '../PageActions';
import PhoneCast from './PhoneCast';
import '../stream-control.css';
const lanes=[{id:'auto',label:'自动',Icon:Waypoints},{id:'usb',label:'有线',Icon:Cable},{id:'wifi',label:'无线',Icon:Wifi}] as const;
const modes=[{id:'auto',label:'自动'},{id:'ultra',label:'极致画质'}] as const;
const profiles=[{id:'original',label:'原画',size:'2048 × 1536'},{id:'quality',label:'清晰',size:'1920 × 1080'},{id:'balanced',label:'均衡',size:'1280 × 960'},{id:'fast',label:'流畅',size:'1024 × 768'}] as const;
function explain(e:unknown){const text=errorText(e);return /python|\.py\b|ADB|依赖|发送脚本/i.test(text)?'副屏组件不可用，请检查软件安装。':text;}
export default function StreamingPage(){
 if(!canSendDesktop)return <p>扩展桌面发送目前仅支持 Windows。</p>;
 return <SenderSettings/>;
}
function SenderSettings(){
 const {app,connect,holdNavigation}=useDesk();const native=desktopRuntime&&!app.demoMode;
 const [ws,setWs]=useState<StreamingWorkspace|null>(null),[draft,setDraft]=useState<StreamingConfig|null>(null);
 const [phoneDevice,setPhoneDevice]=useState('');
 const [busy,setBusy]=useState(false),[loading,setLoading]=useState(true),[error,setError]=useState('');
 const lock=useRef(false),reading=useRef(false),version=useRef(0),changed=useRef(false);
 const dirty=!!ws&&!!draft&&JSON.stringify(ws.config)!==JSON.stringify(draft);changed.current=dirty;useDirtyGuard(dirty,app.device.id);
 const read=useCallback(async()=>{
  if(!native||lock.current||reading.current)return;reading.current=true;const v=++version.current;
  try{const next=await command<StreamingWorkspace>('get_streaming_workspace');if(v===version.current){setWs(next);if(!changed.current)setDraft(next.config);setError('');}}
  catch(e){if(v===version.current)setError(explain(e));}
  finally{if(v===version.current){reading.current=false;setLoading(false);}}
 },[native,app.device.id,app.device.connected]);
 useEffect(()=>{void read();const t=window.setInterval(()=>{if(!document.hidden)void read();},2000);return()=>{version.current++;reading.current=false;window.clearInterval(t);};},[read]);
 const active=ws?.senderProcess.state==='running'||!!ws?.senderProcess.cleanupPending;
 useEffect(()=>{if(phoneDevice&&(!native||active||!app.device.connected||phoneDevice!==app.device.id))setPhoneDevice('');},[phoneDevice,native,active,app.device.connected,app.device.id]);
 const choose=(patch:Partial<StreamingConfig>)=>{
  if(!draft||busy)return;
  setDraft({...draft,...patch});
 };
 async function act(name:'start_streaming'|'stop_streaming'|'setup_streaming_display'|'apply_streaming_config'){
  if(lock.current||!ws||!draft)return;lock.current=true;version.current++;reading.current=false;setBusy(true);setError('');
  const release=holdNavigation();
  try{const args=name==='start_streaming'||name==='apply_streaming_config'?{config:draft,expectedRevision:ws.revision}:{};
   const next=await command<StreamingWorkspace>(name,args);setWs(next);setDraft(next.config);changed.current=false;
  }catch(e){setError(explain(e));}finally{lock.current=false;setBusy(false);release();}
 }
 const status=ws?.connection.state;
 const waiting=native&&loading;
 const title=!native?'需要桌面应用':waiting?'正在检查连接':!app.device.connected?'尚未连接设备':status==='error'?'副屏连接异常':status==='receiving'?'副屏已连接':active?'正在连接副屏':ws?.config.autoStart?'等待设备切换到副屏':'副屏已停止';
 const action=ws?.readiness.action,setup=action==='install-display'||action==='enable-display';
 const message=error||(!native?'在 DSC 桌面应用中使用扩展显示。':!app.device.connected?'连接设备后可使用扩展显示。':status==='error'?explain(ws?.connection.message):active?ws?.connection.message:ws?.readiness.canStart===false?ws.readiness.message:ws?.config.autoStart?'在设备上选择副屏，电脑将自动发送画面。':'可以手动切换到副屏。');
 const transport=active?(ws?.connection.transport==='usb'?'USB 有线':ws?.connection.transport==='wifi'?'Wi-Fi 无线':null):null;
 const fps=active?ws?.connection.contentFps:null,ack=active?ws?.connection.ackP95Ms:null;
 const encoder=active?ws?.connection.encoder:null;
 const profile=profiles.find(p=>p.id===draft?.profile);
 const current=active&&!dirty&&ws?.connection.state==='receiving'?ws.connection:null;
 const actual=current?.videoWidth&&current.videoHeight?current.videoWidth+' × '+current.videoHeight:null;
 const modeHint=draft?.codec==='ultra' ? current?.ultraActive===false?'当前连接不支持极致画质，已使用兼容模式。':
   current?.rgb888Ready===false?'当前使用高码率视频，设备未启用全彩回填。':'2048 × 1536 高码率视频，停下后用全彩像素还原小字。':
  '根据画面变化切换视频和静态传输。';
 const qualityHint=actual&&profile&&actual!==profile.size?'当前使用 '+actual+'，静止后恢复原生分辨率。':
  profile?.id==='original'?'横屏 2048 × 1536，码率随连接质量调整。':
  profile?profile.size+'，静止后恢复原生分辨率。':'静止后恢复原生分辨率。';
 const videoRate=active?ws?.connection.videoMbps:null;
 const targetRate=active?ws?.connection.targetMbps:null;

 return <div className="stream-workspace">
  <PageActions><button className={'button'+(dirty?' primary has-changes':'')} disabled={!dirty||busy||!app.device.connected} onClick={()=>void act('apply_streaming_config')}><RefreshCw size={14}/>应用修改</button></PageActions>
  <section className="stream-session" aria-label="副屏连接状态">
   <header className="stream-session-header">
    <div className="stream-target"><Monitor size={20} strokeWidth={1.65}/><span>扩展显示器</span></div>
    {native&&app.device.connected&&!active&&<button type="button" className="text-button stream-route" disabled={busy||waiting} onClick={()=>setPhoneDevice(app.device.id)}><Cast size={15}/>手机投屏</button>}
    <span className="stream-native-size">{app.device.width && app.device.height ? app.device.width+' × '+app.device.height : '—'}</span>
   </header>
    {phoneDevice && native && app.device.connected && app.device.id===phoneDevice && !active && createPortal(<PhoneCast key={phoneDevice} deviceId={phoneDevice} onClose={()=>setPhoneDevice('')}/>,document.body)}
   <div className="stream-connection">
    <div><h2><i aria-hidden="true" data-state={status}/>{title}</h2><p role={error?'alert':'status'}>{message}</p></div>
    <div className="stream-actions">{active?
     <button className="button" disabled={busy} onClick={()=>void act('stop_streaming')}><Square size={14}/>停止副屏</button>:
     !app.device.connected?<button className="button" onClick={connect}><Plug size={14}/>连接设备</button>:
     setup?<button className="button" disabled={busy} onClick={()=>void act('setup_streaming_display')}>设置显示支持</button>:
     <button className="button" disabled={busy||waiting||!ws?.readiness.canStart} onClick={()=>void act('start_streaming')}><Play size={14}/>切换到副屏</button>}
     {error&&<button className="icon-button" aria-label="重新检查副屏" disabled={busy} onClick={()=>void read()}><RefreshCw size={15}/></button>}
    </div>
   </div>
   {active && <dl className="stream-metrics">
    <div><dt>传输方式</dt><dd>{transport??'—'}</dd></div>
    <div><dt>内容帧率</dt><dd>{fps!=null?<>{fps.toFixed(0)} <small>FPS</small></>:'—'}</dd></div>
    <div><dt>视频码率</dt><dd>{videoRate!=null?<>{videoRate.toFixed(1)} <small>Mbps</small></>:encoder==='RGB888'?'全彩回填':encoder==='RGB565'?'像素传输':'—'}</dd></div>
    <div><dt>当前编码</dt><dd>{encoder||'—'}</dd></div>
   </dl>}
  </section>
  <section className="stream-settings" aria-label="副屏设置">
   <div className="stream-group"><h2>连接设置</h2><div className="stream-group-fields">
    <div className="stream-field"><div><h3>随设备自动连接</h3><p>离开副屏时自动停止发送。</p></div><Toggle label="随设备自动连接" checked={draft?.autoStart??false} disabled={!draft||busy} onChange={autoStart=>choose({autoStart})}/></div>
    <div className="stream-field"><div><h3>传输方式</h3><p>自动模式优先使用 USB 数据线。</p></div><div className="stream-segment" role="group" aria-label="副屏连接方式">{lanes.map(({id,label,Icon})=><button key={id} aria-pressed={draft?.transport===id} disabled={!draft||busy} onClick={()=>choose({transport:id})}><Icon size={14}/>{label}</button>)}</div></div>
   </div></div>
   <div className="stream-group"><h2>显示设置</h2><div className="stream-group-fields">
    <div className="stream-field"><div><h3>画质模式</h3><p>{modeHint}</p></div>
     <div className="stream-segment" role="group" aria-label="副屏画质模式">{modes.map(({id,label})=><button key={id} aria-pressed={draft?.codec===id} disabled={!draft||busy}
      onClick={()=>choose(id==='ultra'?{codec:id,profile:'original'}:{codec:id})}>{label}</button>)}</div>
    </div>
    {draft?.codec==='auto'&&<div className="stream-field"><div><h3>动态画质</h3><p>{qualityHint}</p></div><div className="stream-segment" role="group" aria-label="副屏画质">{profiles.map(({id,label})=><button key={id} aria-pressed={draft?.profile===id} disabled={!draft||busy} onClick={()=>choose({profile:id})}>{label}</button>)}</div></div>}
    <div className="stream-field"><div><h3>帧率上限</h3></div><div className="stream-segment" role="group" aria-label="副屏帧率">{[30,45,60].map(value=><button key={value} aria-pressed={draft?.fps===value} disabled={!draft||busy} onClick={()=>choose({fps:value})}>{value} FPS</button>)}</div></div>
   </div></div>
  </section>
  <details className="stream-advanced"><summary><SlidersHorizontal size={15}/><span>连接详情</span><ChevronDown size={15}/></summary>
   <dl className="stream-diagnostics"><div><dt>帧确认 P95</dt><dd>{ack!=null?<>{ack.toFixed(0)} <small>ms</small></>:"—"}</dd></div><div><dt>目标码率</dt><dd>{targetRate!=null?targetRate+' Mbps':'—'}</dd></div><div><dt>采集方式</dt><dd>{ws?.connection.captureBackend??'—'}</dd></div><div><dt>已确认帧数</dt><dd>{ws?.connection.framesAcknowledged?.toLocaleString()??'—'}</dd></div></dl>
  </details>
 </div>;
}
