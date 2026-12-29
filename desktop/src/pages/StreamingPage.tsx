import { createPortal } from 'react-dom';
import { RollingValue } from '../RollingValue';
import {useCallback,useEffect,useRef,useState} from 'react';
import {Cable,Cast,ChevronDown,Monitor,Play,Plug,RefreshCw,SlidersHorizontal,Square,Waypoints,Wifi,Radio} from 'lucide-react';
import type {StreamingConfig,StreamingWorkspace} from '../../../protocol/streaming';
import {canSendDesktop,command,desktopRuntime,hostPlatform} from '../bridge';
import {useDesk,useDirtyGuard} from '../context';
import {errorText,Toggle} from '../ui';
import ChoiceMenu from './ChoiceMenu';
import type {PanelDirection} from '../context';
import PageActions from '../PageActions';
import PhoneCast from './PhoneCast';
import '../stream-control.css';
const lanes=[{id:'auto',label:'自动',Icon:Waypoints},{id:'usb',label:'有线',Icon:Cable},{id:'wifi',label:'无线',Icon:Wifi}] as const;
const modes=[{id:'auto',label:'自动'},{id:'ultra',label:'极致画质'}] as const;
const profiles=[{id:'original',label:'原画',size:'2048 × 1536'},{id:'quality',label:'清晰',size:'1920 × 1080'},{id:'balanced',label:'均衡',size:'1280 × 960'},{id:'fast',label:'流畅',size:'1024 × 768'}] as const;
function explain(e:unknown){const text=errorText(e);return /python|\.py\b|ADB|依赖|发送脚本/i.test(text)?'副屏组件不可用，请检查软件安装。':text;}
export default function StreamingPage(){
 if(!canSendDesktop)return <p>当前系统暂不支持副屏发送。</p>;
 return <SenderSettings/>;
}
function SenderSettings(){
 const {app,connect,connectDirect,holdNavigation,orientation,orientationDirty,editOrientation,applyOrientation}=useDesk();
 const direct=app.device.connected&&app.device.capabilities.includes('network.p2p.v1')&&/^(?:https?:\/\/)?192\.168\.49\.1(?::17832)?\/?$/.test(app.device.address);const native=desktopRuntime&&!app.demoMode;
 const [ws,setWs]=useState<StreamingWorkspace|null>(null),[draft,setDraft]=useState<StreamingConfig|null>(null);
 const [busy,setBusy]=useState(false),[loading,setLoading]=useState(true),[error,setError]=useState('');
 const [phoneDevice,setPhoneDevice]=useState('');
 const lock=useRef(false),reading=useRef(false),version=useRef(0),changed=useRef(false);
 const dirty=!!ws&&!!draft&&JSON.stringify(ws.config)!==JSON.stringify(draft);changed.current=dirty;
 const pending=dirty||orientationDirty;useDirtyGuard(dirty,app.device.id);
 const mirror=draft?.source==='mirror';
 const portable=ws?.capabilities?.mirror??(hostPlatform==='macOS'||hostPlatform==='Linux');
 const routeDraft=useRef<StreamingConfig|null>(null);
 const [checking,setChecking]=useState(false);
 const read=useCallback(async()=>{
  if(!native||lock.current||reading.current)return;reading.current=true;const v=++version.current;
  try{
   const config=routeDraft.current;
   const next=await command<StreamingWorkspace>('get_streaming_workspace',config?{config}:{});
   if(v!==version.current)return;
   // A route preview must not turn the unsaved selection into a saved one.
   const saved=next.savedConfig??next.config;
   setWs({...next,config:saved});
   if(!changed.current&&!config)setDraft(saved);
   setError('');
  }
  catch(e){if(v===version.current)setError(explain(e));}
  finally{if(v===version.current){reading.current=false;setLoading(false);setChecking(false);}}
 },[native,app.device.id,app.device.connected,app.device.address,direct]);
 const running=ws?.senderProcess.state==='running';
 const cleanup=!running&&!!ws?.senderProcess.cleanupPending;
 const active=running||cleanup;
 const auto=ws?.config.autoStart&&!ws.supervisor?.manuallyStopped;
 const retry=auto&&!active?ws?.supervisor?.retryInSeconds:null;
 const interval=active||retry!=null?2000:app.device.connected?6000:15000;
 useEffect(()=>{if(phoneDevice&&(!native||active||retry!=null||!app.device.connected||phoneDevice!==app.device.id))setPhoneDevice('');},[phoneDevice,native,active,retry,app.device.connected,app.device.id]);
 useEffect(()=>{
   setLoading(true);setError('');void read();
   const resume=()=>{if(!document.hidden)void read();};
   document.addEventListener('visibilitychange',resume);
   return()=>{version.current++;reading.current=false;document.removeEventListener('visibilitychange',resume);};
 },[read]);
 useEffect(()=>{
   const t=window.setInterval(()=>{if(!document.hidden)void read();},interval);
   return()=>window.clearInterval(t);
 },[read,interval]);
 const choose=(patch:Partial<StreamingConfig>)=>{
  if(!draft||busy)return;
  const next={...draft,...patch};
  setDraft(next);setError('');
  if((next.transport!==draft.transport||next.displayId!==draft.displayId||next.source!==draft.source||next.allowInput!==draft.allowInput||next.autoStart!==draft.autoStart) && !active && native && app.device.connected){
   routeDraft.current=JSON.stringify(next)===JSON.stringify(ws?.config)?null:next;
   version.current++;reading.current=false;setChecking(true);void read();
  }else if(routeDraft.current)routeDraft.current=next;
 };
 async function act(name:'start_streaming'|'stop_streaming'|'setup_streaming_display'|'apply_streaming_config'|'refresh_streaming_status'|'request_streaming_input_access'){
  if(lock.current||!ws||!draft)return;lock.current=true;version.current++;reading.current=false;setChecking(false);setBusy(true);setError('');
  const release=holdNavigation();
  try{
   if(orientationDirty&&(name==='start_streaming'||name==='apply_streaming_config')){
    await applyOrientation();
    if(!dirty&&name==='apply_streaming_config')return;
   }
   const args=name==='start_streaming'||name==='apply_streaming_config'?{config:draft,expectedRevision:ws.revision}:{};
   const next=await command<StreamingWorkspace>(name,args);
   if(name==='start_streaming'||name==='apply_streaming_config'||!changed.current){
    routeDraft.current=null;setDraft(next.config);changed.current=false;setWs(next);
   }else if(next.senderProcess.state!=='running' && JSON.stringify(next.config)!==JSON.stringify(draft)){
    routeDraft.current=draft;
    const preview=await command<StreamingWorkspace>('get_streaming_workspace',{config:draft});
    setWs({...preview,config:preview.savedConfig??next.config});
   }else setWs(next);
  }catch(e){setError(explain(e));}finally{lock.current=false;setBusy(false);release();}
 }
 const age=ws?.supervisor?.lastResponseSeconds;
 const waiting=native&&(loading||checking);
 const usbOnly=!app.device.connected&&running&&ws?.connection.transport==='usb';
 const connected=!!app.device.connected||usbOnly;
 const delayed=running&&age!=null&&age>=8;
 const live=!waiting&&connected&&running&&ws?.connection.state==='receiving'&&
   (ws.connection.framesAcknowledged??0)>0&&(age==null||age<8);
 const status=!connected?'idle':cleanup?'error':live?'receiving':ws?.connection.state==='receiving'?'connecting':ws?.connection.state;
 const idleFrame=live&&ws?.connection.contentFps===0&&(ws?.connection.lastFrameAgeMs??0)>2000;
 const action=ws?.readiness.action;
 const driver=ws?.dependencies.find(item=>item.id==='virtualDisplay');
 const setup=!portable&&(driver?.repairable===true||(driver?.repairable==null&&action==='enable-display'));
 const issueTitle=action==='check-usb'?'请检查 USB 连接':action==='check-display'?'请检查屏幕共享':action==='connect-usb'?(draft?.transport==='usb'?'等待 USB 数据线':'首次连接需要 USB'):
   action==='repair-installation'?'副屏组件不可用':action==='connect-device'?'需要重新连接设备':
   driver?.status==='missing'?portable?'需要屏幕采集支持':(setup?'需要安装显示驱动':'请检查显示驱动'):'当前线路不可用';
 const title=!native?'需要桌面应用':waiting?'正在检查连接':cleanup?'正在清理上次连接':!connected?'尚未连接设备':
   retry!=null?'正在恢复副屏':status==='error'?'副屏连接异常':delayed?'等待屏幕响应':live?'副屏已连接':running?'正在连接副屏':ws?.readiness.canStart===false?issueTitle:auto?'等待设备切换到副屏':'副屏已停止';
 const c=connected&&running?ws?.connection:null,board=live?ws?.board:null,panel=connected?ws?.panel:null;
 const deps=ws?.dependencies??[];
 const channel=deps.find(d=>d.id==='secureChannel');
 const sharingEnded=portable&&!active&&ws?.senderProcess.exitCode===23;
 const selected=ws?.readiness.selectedTransport;
 const readyLane=selected==='usb'?'USB 有线':selected==='wifi'?(direct?'P2P 直连':'Wi-Fi 无线'):null;
 const guide=action==='repair-installation'?'请使用附带本机副屏组件的 DSC 完整版。':
  action==='connect-usb'?'用数据线连接屏幕的 DATA 口，接好后重新检测。':
  !portable&&action==='install-display'&&driver?.driverState==='missing'?'请先安装 DSC 配套显示驱动，再重新检测。':ws?.readiness.message;
 const issue:Record<string,string>={TimeoutError:'确认超时',SSLEOFError:'连接中断',ConnectionResetError:'接收端断开',VideoSessionError:'视频同步异常',PermissionError:'授权失败'};
 const message=error||(!native?'在 DSC 桌面应用中使用扩展显示。':waiting?'正在检查设备和传输方式。':cleanup?'发送已结束。重新连接屏幕后可再次清理。':
   !connected?(mirror?'连接设备后可选择共享屏幕。':'连接设备后可使用扩展显示。'):retry!=null?(retry>0?`约 ${retry} 秒后重试，等待屏幕确认。`:'正在等待屏幕确认副屏模式。'):
   status==='error'?explain(ws?.connection.message):delayed?`已 ${age} 秒未收到画面或保活确认。`:
   usbOnly&&live?'USB 画面正常，网络管理连接已断开。':idleFrame?'静止画面按需更新，连接保持正常。':
   running&&!live&&ws?.connection.state==='receiving'?'等待桌面屏确认画面。':running?ws?.connection.message:ws?.readiness.canStart===false?guide:sharingEnded?'系统已结束共享。确认屏幕和权限后，可重新开始。':channel?.status==='unknown'?'开始时自动准备安全通道。':auto?'在设备上选择副屏，电脑将自动发送画面。':'可以手动切换到副屏。');
 const transport=active?(ws?.connection.transport==='usb'?'USB 有线':ws?.connection.transport==='wifi'?(direct?'P2P 直连':'Wi-Fi 无线'):null):null;
 const fps=live?ws?.connection.contentFps:null,ack=live?ws?.connection.ackP95Ms:null;
 const encoder=live?ws?.connection.encoder:null;
 const profile=profiles.find(p=>p.id===draft?.profile);
 const current=live&&!dirty?ws?.connection:null;
 const actual=current?.videoWidth&&current.videoHeight?current.videoWidth+' × '+current.videoHeight:null;
 const modeHint=portable?(draft?.codec==='ultra'?'优先高码率原画，保持屏幕比例。':'按所选分辨率发送，保留原始比例。'):draft?.codec==='ultra' ? current?.ultraActive===false?'当前连接不支持极致画质，已使用兼容模式。':
   current?.rgb888Ready===false?'当前使用高码率视频，设备未启用全彩回填。':'2048 × 1536 高码率视频，停下后用全彩像素还原小字。':
  '根据画面变化切换视频和静态传输。';
 const qualityHint=portable?(actual?'当前 '+actual:(profile?.size??'')):actual&&profile&&actual!==profile.size?'当前使用 '+actual+'，静止后恢复原生分辨率。':
  profile?.id==='original'?'横屏 2048 × 1536，码率随连接质量调整。':
  profile?profile.size+'，静止后恢复原生分辨率。':'静止后恢复原生分辨率。';
 const videoRate=live?ws?.connection.videoMbps:null;
 const targetRate=live?ws?.connection.targetMbps:null;

 const audioHint=!draft?.transmitAudio?'只传输画面。':!running||!ws?.config.transmitAudio?'共享电脑播放的声音，不采集麦克风。':
  c?.audioState==='sending'?'正在发送系统声音。':c?.audioState==='unsupported'?'屏幕固件暂不支持声音，画面继续传输。':
  c?.audioState==='unavailable'?'无法采集系统声音，请检查录制权限或输出设备。':c?.audioState==='starting'?'等待电脑播放声音。':'未收到音频发送状态。';
 const sources=ws?.capabilities?.sources??[];
 const extensions=sources.filter(s=>s.extended);
 const mirrors=sources.filter(s=>!s.virtual&&s.id!=='virtual');
 const displays=mirror?mirrors:extensions;
 const selectedSource=displays.find(s=>s.id===draft?.displayId);
 const needsChoice=portable&&!!draft&&!selectedSource;
 const automatic=!portable||(!mirror&&!!selectedSource?.autoStart);
 const sourceHint=needsChoice?(sources.length?'原显示器不可用，请重新选择。':driver?.message||'未找到可以共享的屏幕。'):
   mirror?'每次手动开始，断开后停止共享。':selectedSource?.virtual?'创建独立桌面，停止共享后释放。':'只发送选中的独立屏幕。';
 const needsMacAccess=native&&hostPlatform==='macOS'&&!active&&!!sources.length&&ws?.capabilities?.input===false;
 const inputHint=!draft?.allowInput?(ws?.capabilities?.input?'允许在 DSC 上操作这台电脑。':ws?.capabilities?.inputMessage||'当前系统不支持触控回传。'):
   current?.inputState==='active'?'可点击、拖动、双指滚动和使用软键盘。':current?.inputState==='unavailable'?
     (hostPlatform==='macOS'?'仅共享画面。请在系统设置中允许辅助功能后重新连接。':'仅共享画面。重新连接时请允许键盘和指针控制。'):!ws?.capabilities?.input?
     ws?.capabilities?.inputMessage||'无法回传触控，请检查系统授权。':current?.inputState==='connecting'?'正在连接触控通道。':
     hostPlatform==='macOS'?'开始共享后，可在 DSC 上操作这台 Mac。':'共享时请允许键盘和指针控制。';
 function selectSource(source:StreamingConfig['source'],displayId:string){
  const selected=sources.find(s=>s.id===displayId);
  if(!selected)return;
  choose({source,displayId,autoStart:source==='extended'&&!!selected.autoStart&&!!draft?.autoStart});
 }
 return <div className="stream-workspace">
  <PageActions><button className={'button'+(pending?' primary has-changes':'')} disabled={!pending||busy||waiting||!app.device.connected||(dirty&&needsChoice)} onClick={()=>void act('apply_streaming_config')}><RefreshCw size={14}/>应用修改</button></PageActions>
  <section className="stream-session" aria-label="副屏连接状态">
   <header className="stream-session-header">
    <div className="stream-target"><Monitor size={19} strokeWidth={1.7}/>
     <span>{app.device.connected ? app.device.name : '扩展显示器'}</span>
     {app.device.connected && !!app.device.width && !!app.device.height && <span className="stream-native-size">{app.device.width} × {app.device.height}</span>}
    </div>
    {native && !active && <div className="stream-actions">
     {app.device.connected && retry==null && <button type="button" className="text-button stream-route" disabled={busy} onClick={()=>setPhoneDevice(app.device.id)}><Cast size={15}/>手机投屏</button>}
     {direct
      ? <button type="button" className="text-button stream-route" disabled={busy} onClick={connect}><Radio size={15}/>管理直连</button>
      : <button type="button" className="text-button stream-route" disabled={busy} onClick={connectDirect??connect}><Radio size={15}/>P2P 直连</button>}
    </div>}
    {phoneDevice && native && app.device.connected && app.device.id===phoneDevice && !active && createPortal(<PhoneCast key={phoneDevice} deviceId={phoneDevice} onClose={()=>setPhoneDevice('')}/>,document.body)}
   </header>
   <div className="stream-connection">
    <div><h2><i aria-hidden="true" data-state={status}/>{title}</h2><p role={error?'alert':'status'}>{message}</p></div>
    <div className="stream-actions">{active||retry!=null?
     <button className="button" disabled={busy} onClick={()=>void act('stop_streaming')}><Square size={14}/>{cleanup?'重新清理':retry!=null?'停止重试':'停止副屏'}</button>:
     !app.device.connected||(!waiting&&action==='connect-device')?<button className="button" onClick={connect}><Plug size={14}/>连接设备</button>:
     !waiting&&action!=='connect-usb'&&setup?<button className="button" disabled={busy} onClick={()=>void act('setup_streaming_display')}>修复副屏驱动</button>:
     !waiting&&ws&&!ws.readiness.canStart?<button className="button" disabled={busy} onClick={()=>void act('refresh_streaming_status')}><RefreshCw size={14}/>重新检测</button>:
     <button className="button" disabled={busy||waiting||needsChoice||!ws?.readiness.canStart} onClick={()=>void act('start_streaming')}><Play size={14}/>{mirror?'开始共享':'切换到副屏'}</button>}
     {error&&(!ws||running||ws.readiness.canStart)&&<button className="icon-button" aria-label="重新检查副屏" disabled={busy} onClick={()=>void read()}><RefreshCw size={15}/></button>}
    </div>
   </div>
   {!waiting && running && connected && <dl className="stream-metrics">
    <div><dt>传输方式</dt><dd>{transport??'—'}</dd></div>
    <div><dt>内容帧率</dt><dd>{idleFrame?'静止':fps!=null?<><RollingValue text={fps.toFixed(0)}/> <small>FPS</small></>:'—'}</dd></div>
    <div><dt>视频码率</dt><dd>{videoRate!=null?<><RollingValue text={videoRate.toFixed(1)}/> <small>Mbps</small></>:encoder==='RGB888'?'全彩回填':encoder==='RGB565'?'像素传输':'—'}</dd></div>
    <div><dt>当前编码</dt><dd>{encoder||'—'}</dd></div>
   </dl>}
  </section>
  <section className="stream-settings" aria-label="副屏设置">
   <div className="stream-group"><h2>连接设置</h2><div className="stream-group-fields">
    {portable&&draft&&<>
     <div className="stream-field"><div><h3>显示方式</h3><p>{needsChoice?'选择要发送到桌面屏的画面。':!extensions.length&&mirror?'当前系统仅检测到可镜像的屏幕。':sourceHint}</p></div>
      <div className="stream-segment" role="group" aria-label="显示方式">
       <button type="button" aria-pressed={mirror} disabled={busy||!mirrors.length} onClick={()=>!mirror&&selectSource('mirror',(mirrors.find(s=>s.id==='primary')??mirrors[0]).id)}>镜像</button>
       <button type="button" aria-pressed={!mirror} disabled={busy||!extensions.length} onClick={()=>mirror&&selectSource('extended',(extensions.find(s=>s.virtual)??extensions[0]).id)}>扩展</button>
      </div></div>
     <div className="stream-field"><div><h3>{mirror?'共享屏幕':'扩展屏幕'}</h3>{needsChoice&&<p role="status">{sourceHint}</p>}</div>
       <ChoiceMenu label={mirror?'共享屏幕':'扩展屏幕'} disabled={busy} value={draft.displayId} options={displays.map(s=>({value:s.id,label:s.label}))} onChange={id=>selectSource(draft.source,id)}/></div>
     <div className="stream-field"><div><h3>触控回传</h3><p role="status">{inputHint}</p></div>
      {needsMacAccess&&<button type="button" className="button" disabled={busy||checking} onClick={()=>void act('request_streaming_input_access')}>授权触控</button>}
      {(!needsMacAccess||draft.allowInput)&&<Toggle label="触控回传" checked={!!draft.allowInput} disabled={busy||(!ws?.capabilities.input&&!draft.allowInput)} onChange={allowInput=>choose({allowInput})}/>}</div>
    </>}
    {(automatic||draft?.autoStart)&&<div className="stream-field"><div><h3>随设备自动连接</h3><p>{automatic?'离开副屏时自动停止发送。':'当前屏幕仅支持手动连接。'}</p></div><Toggle label="随设备自动连接" checked={draft?.autoStart??false} disabled={!draft||busy||(!automatic&&!draft.autoStart)} onChange={autoStart=>choose({autoStart})}/></div>}
    <div className="stream-field"><div><h3>传输系统声音</h3><p role="status">{audioHint}</p></div><Toggle label="传输系统声音" checked={draft?.transmitAudio??false} disabled={!draft||busy} onChange={transmitAudio=>choose({transmitAudio})}/></div>
    <div className="stream-field"><div><h3>传输方式</h3><p>{draft?.transport==='usb'?'仅使用 USB 数据线。':draft?.transport==='wifi'?(direct?'使用屏幕的直连网络。':'电脑和屏幕需接入同一网络。'):direct?'自动模式优先使用本次直连。':'自动模式优先 USB，断开后尝试 Wi-Fi。'}</p></div><div className="stream-segment" role="group" aria-label="副屏连接方式">{lanes.map(({id,label,Icon})=><button key={id} aria-pressed={draft?.transport===id} disabled={!draft||busy} onClick={()=>choose({transport:id})}><Icon size={14}/>{id==='wifi'&&direct?'直连':label}</button>)}</div></div>
   </div></div>
   <div className="stream-group"><h2>显示设置</h2><div className="stream-group-fields">
    {orientation&&<>
     <div className="stream-field"><div><h3>副屏跟随方向</h3><p>{orientation.secondary?`当前 ${orientation.degrees}°`:'固定为正横屏。'}</p></div>
      <Toggle label="副屏跟随方向" checked={orientation.secondary} disabled={busy} onChange={secondary=>editOrientation({secondary})}/></div>
     {orientation.secondary&&<div className="stream-field"><div><h3>屏幕方向</h3><p>{orientation.available?'与卡片桌面共用。':'未收到重力数据，可锁定角度。'}</p></div>
      <ChoiceMenu label="屏幕方向" disabled={busy} value={orientation.automatic?(orientation.landscapeOnly?'horizontal':'all'):String(orientation.locked)}
       options={[...(orientation.landscapeOnly!==undefined?[{value:'horizontal',label:'仅上下翻转'}]:[]),{value:'all',label:'四向自动'},...[0,90,180,270].map(v=>({value:String(v),label:`锁定 ${v}°`}))]}
       onChange={v=>{if(!busy)editOrientation(v==='horizontal'||v==='all'?{automatic:true,...(orientation.landscapeOnly!==undefined?{landscapeOnly:v==='horizontal'}:{})}:{automatic:false,locked:Number(v) as PanelDirection});}}/></div>}
    </>}
    <div className="stream-field"><div><h3>画质模式</h3><p>{modeHint}</p></div>
     <div className="stream-segment" role="group" aria-label="副屏画质模式">{modes.map(({id,label})=><button key={id} aria-pressed={draft?.codec===id} disabled={!draft||busy}
      onClick={()=>choose(id==='ultra'?{codec:id,profile:'original'}:{codec:id})}>{label}</button>)}</div>
    </div>
    {draft?.codec==='auto'&&<div className="stream-field"><div><h3>动态画质</h3><p>{qualityHint}</p></div><div className="stream-segment" role="group" aria-label="副屏画质">{profiles.map(({id,label})=><button key={id} aria-pressed={draft?.profile===id} disabled={!draft||busy} onClick={()=>choose({profile:id})}>{label}</button>)}</div></div>}
    <div className="stream-field"><div><h3>帧率上限</h3></div><div className="stream-segment" role="group" aria-label="副屏帧率">{[30,45,60].map(value=><button key={value} aria-pressed={draft?.fps===value} disabled={!draft||busy} onClick={()=>choose({fps:value})}>{value} FPS</button>)}</div></div>
   </div></div>
  </section>
  <details className="stream-advanced"><summary><SlidersHorizontal size={15}/><span>连接与诊断</span><ChevronDown size={15}/></summary>
   <div className="stream-field stream-driver">
    <div><h3>{portable?'屏幕采集':'虚拟显示驱动'}</h3><p role="status">{driver?.message??(waiting?'检测中…':portable?'未获取采集状态':'未获取驱动状态')}</p></div>
    <div className="stream-actions">
     {setup&&!active&&<button className="button" disabled={!native||busy} onClick={()=>void act('setup_streaming_display')}>修复驱动</button>}
     <button className="button" disabled={!native||busy||!ws} onClick={()=>void act('refresh_streaming_status')}><RefreshCw size={14}/>{busy?'请稍候…':'重新检测'}</button>
    </div>
   </div>
   <dl className="stream-diagnostics" aria-label="连接检查">
    <div><dt>配对设备</dt><dd>{app.device.connected?'已连接':usbOnly?'仅 USB 在线':'未连接'}</dd></div>
    <div><dt>发送组件</dt><dd>{deps.some(d=>d.id==='component'&&d.status==='ready')?'已就绪':action==='repair-installation'?'缺少组件':'—'}</dd></div>
    <div><dt>{running?'当前线路':'可用线路'}</dt><dd>{waiting?'检测中':transport??readyLane??'—'}</dd></div>
    <div><dt>安全通道</dt><dd>{live?'已验证':channel?.status==='ready'?'已就绪':channel?.status==='unknown'?'开始时准备':action==='connect-usb'?'等待 USB':'—'}</dd></div>
   </dl>
   {(running||retry!=null||cleanup||status==='error')&&<dl className="stream-diagnostics" aria-label="传输诊断">
    <div><dt>首帧确认</dt><dd><RollingValue text={c?.firstFrameMs!=null?`${c.firstFrameMs} ms`:'—'}/></dd></div>
    <div><dt>帧间隔 P95</dt><dd><RollingValue text={live&&c?.frameP95Ms!=null?`${c.frameP95Ms.toFixed(1)} ms`:'—'}/></dd></div>
    <div><dt>视频分辨率</dt><dd>{live&&c?.videoWidth&&c.videoHeight?`${c.videoWidth} × ${c.videoHeight}`:'—'}</dd></div>
    <div><dt>静态全彩</dt><dd>{!live?'—':c?.rgb888Displayed?'已显示':c?.rgb888Ready?'可用':c?.rgb888Ready===false?'未启用':'—'}</dd></div>
    <div><dt>帧确认 P95</dt><dd>{ack!=null?<><RollingValue text={ack.toFixed(0)}/> <small>ms</small></>:"—"}</dd></div><div><dt>目标码率</dt><dd><RollingValue text={targetRate!=null?targetRate+' Mbps':'—'}/></dd></div><div><dt>采集方式</dt><dd>{c?.captureBackend??'—'}</dd></div><div><dt>已确认帧数</dt><dd><RollingValue text={c?.framesAcknowledged?.toLocaleString()??'—'}/></dd></div>
    <div><dt>慢帧 &gt; 80 ms</dt><dd><RollingValue text={c?.slowFrames??'—'}/></dd></div>
    <div><dt>重复帧</dt><dd><RollingValue text={c?.duplicateFrames??'—'}/></dd></div>
    <div><dt>等待解码</dt><dd><RollingValue text={c?.decoderWaits??'—'}/></dd></div>
    <div><dt>重新连接</dt><dd><RollingValue text={c?.reconnects??'—'}/></dd></div>
    <div><dt>上次响应</dt><dd>{!running||waiting||error||age==null?'—':age<2?'刚刚':`${age} 秒前`}</dd></div>
    <div><dt>连续失败</dt><dd><RollingValue text={ws?.supervisor?.failures??'—'}/></dd></div>
    <div><dt>通道切换</dt><dd><RollingValue text={ws?.supervisor?.routeChanges??'—'}/></dd></div>
    <div><dt>发送器超时</dt><dd><RollingValue text={ws?.supervisor?.recoveries??'—'}/></dd></div>
    {ws?.config.transmitAudio&&<><div><dt>已发送音频包</dt><dd>{c?.audioPackets??'—'}</dd></div><div><dt>丢弃音频包</dt><dd>{c?.audioDropped??'—'}</dd></div></>}
    {c?.lastIssue&&<div><dt>上次异常</dt><dd>{issue[c.lastIssue]??'连接异常'}</dd></div>}
    {panel?.hz!=null&&<div><dt>面板刷新率</dt><dd><RollingValue text={panel.hz.toFixed(1)}/> Hz</dd></div>}
    {panel?.fault!=null&&<div><dt>屏幕输出</dt><dd>{panel.fault?'信号异常':'正常'}</dd></div>}
    {panel?.errors!=null&&panel.interrupts!=null&&<div><dt>错误 / 中断</dt><dd><RollingValue text={panel.errors}/> / <RollingValue text={panel.interrupts}/></dd></div>}
    {panel?.recovered!=null&&<div><dt>上次屏幕恢复</dt><dd>{panel.recovered?'成功':'失败'}</dd></div>}
    {board?.scanoutValid!=null&&<><div><dt>显示图层</dt><dd>{board.scanoutValid?'正常':'异常'}</dd></div>
     <div><dt>图层异常 / 恢复</dt><dd><RollingValue text={board.scanoutFailures??'—'}/> / <RollingValue text={board.scanoutRestores??'—'}/></dd></div>
     <div><dt>解码错误</dt><dd><RollingValue text={board.decoderErrors??'—'}/></dd></div><div><dt>全帧回填</dt><dd><RollingValue text={board.refineCommits??'—'}/></dd></div></>}
   </dl>}
   <p className="stream-gesture">双指滚动或缩放 · 从屏幕顶部三指下滑打开副屏设置</p>
  </details>
 </div>;
}
