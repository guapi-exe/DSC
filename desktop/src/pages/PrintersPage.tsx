import { RollingValue } from '../RollingValue';
import { Printer3D } from '../Printer3D';
import './printer-discovery.css';
import {Cloud} from 'lucide-react';
import {CloudDialog,OfficialControls,useBambuCloud} from './BambuCloud';
const screenCloud=(item:PrinterRecord)=>item.profile.id.startsWith('screen/bc/');
const fromCloud=(item:PrinterRecord)=>screenCloud(item)||item.profile.id.startsWith('cloud/');
function printerSource(item:PrinterRecord) {
  if (screenCloud(item)) return '实体屏 · 拓竹云';
  if (fromCloud(item)) return '拓竹云';
  return (item.profile.id.startsWith('screen/') ? '实体屏 · ' : '') + kinds[item.profile.kind];
}
import ChoiceMenu from './ChoiceMenu';
import PageActions from '../PageActions';
import { useWindowVisible } from '../visibility';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowLeft, ArrowRight, Check, ChevronRight, FileText, Info, Lightbulb, LoaderCircle, Pause, Play, ScanLine, RefreshCw, Settings2, Square, Trash2 } from 'lucide-react';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import type { PrinterAction, PrinterCommandResult, PrinterDiscoveryCandidate, PrinterDiscoveryResult, PrinterFiles, PrinterKind, PrinterProfile, PrinterRecord, PrinterSnapshot, PrinterWorkspace } from '../../../protocol/printers';
import { errorText, formatDate, Modal, Toggle } from '../ui';

const kinds: Record<PrinterKind, string> = { bambu: 'Bambu Lab', moonraker: 'Klipper / Moonraker', octoprint: 'OctoPrint' };
const connections = { unconfigured: '未连接', connecting: '连接中', online: '在线', offline: '离线', error: '连接失败' };
const states = { unknown: '未知', idle: '空闲', printing: '打印中', paused: '已暂停', complete: '已完成', error: '异常', offline: '离线' };
const actionLabels: Record<PrinterAction, string> = { pause: '暂停打印', resume: '继续打印', cancel: '取消打印', lightOn: '打开照明', lightOff: '关闭照明' };
type PrinterFormProfile = Omit<PrinterProfile, 'certificateFingerprint'>;
const blankProfile = (): PrinterFormProfile => ({ id: '', name: '', kind: 'moonraker', address: '', serial: '', enabled: true, allowControl: false, developerMode: false, pollIntervalSeconds: 15 });
function duration(seconds:number|null){
  if(seconds==null||!Number.isFinite(seconds)||seconds<0)return '—';
  const hours=Math.floor(seconds/3600),minutes=Math.floor(seconds%3600/60);
  if(hours)return hours+' 小时 '+minutes+' 分';
  return seconds>0&&seconds<60?'不到 1 分钟':minutes+' 分钟';
}
const temperature=(v:number|null)=>v!=null&&Number.isFinite(v)?v.toFixed(1)+' °C':'—';
const live=(s:PrinterSnapshot)=>s.connection==='online'&&!s.stale;
function percent(value:number|null){
  return value==null||!Number.isFinite(value)?null:Math.max(0,Math.min(100,value));
}
function activity(item:PrinterRecord){
  const s=item.status;
  if(!item.profile.enabled)return '轮询已停用';
  if(live(s))return s.state==='unknown'?'在线':states[s.state];
  return s.connection==='online'?'数据已过期':connections[s.connection];
}
function attention(item:PrinterRecord){
  const s=item.status;
  return item.profile.enabled&&(s.connection==='error'||s.connection==='offline'||s.stale&&!!s.updatedAt||s.state==='error'||s.state==='paused');
}
function StatusLabel({item}:{item:PrinterRecord}){
  const tone=!item.profile.enabled?'muted':attention(item)?'warn':live(item.status)?'online':'muted';
  return <span className="printer-fleet-state" data-tone={tone}>{activity(item)}</span>;
}
function printerStatusNotice(item:PrinterRecord):{tone:'info'|'warning';message:string}|null{
  const {profile,status}=item;
  if(fromCloud(item))return live(status)?null:{tone:'info',message:status.message||'等待云端状态'};
  const lastRead=status.updatedAt?`最近一次成功读取于 ${formatDate(status.updatedAt)}。`:'';
  if(!profile.enabled)return{tone:'info',message:`自动查询已关闭。${lastRead}`};
  if(!live(status)){
    if(status.connection==='connecting')return{tone:'info',message:`正在重新连接打印机。${lastRead}DSC 会在后台自动重试。`};
    if(status.connection==='offline'||status.connection==='error'){
      const reason=status.message&&status.message!=='Bambu LAN status'?status.message:'暂时没有收到打印机的实时响应。';
      return{tone:'warning',message:`${reason} ${lastRead}DSC 会在后台自动重试。`};
    }
    if(status.stale)return{tone:'info',message:`打印机状态已过期。${lastRead}DSC 正在后台刷新。`};
    if(status.connection==='unconfigured')return{tone:'warning',message:status.message||'尚未配置打印机访问凭据。'};
    return{tone:'info',message:status.message||'正在等待打印机状态。'};
  }
  if(status.controlAccess==='restricted')return{tone:'warning',message:'打印机明确拒绝了直连控制。支持的机型可在设备的 LAN Only 设置中查看 Developer Mode。'};
  if(profile.kind==='bambu'&&profile.allowControl&&status.controlAccess==='unknown')return{tone:'info',message:'正在等待打印机上报控制权限。'};
  return null;
}
function ProgressReadout({value}:{value:number|null}){
  const n=percent(value);
  if(n==null)return <span className="printer-missing">—</span>;
  const text=Number(n.toFixed(1))+'%';
  return <span className="printer-meter"><span><RollingValue text={text}/></span><progress aria-label="打印进度" max={100} value={n}/></span>;
}

function PrinterFleet({printers,onSelect}:{printers:PrinterRecord[];onSelect:(id:string)=>void}){
  const [filter,setFilter]=useState<'all'|'printing'|'attention'>('all');
  const printing=printers.filter(p=>p.profile.enabled&&live(p.status)&&p.status.state==='printing');
  const issues=printers.filter(attention);
  const shown=filter==='printing'?printing:filter==='attention'?issues:printers;
  return <section className="printer-fleet">
    <header><span><RollingValue text={printers.length}/> 台设备 · <RollingValue text={printers.filter(p=>p.profile.enabled&&live(p.status)).length}/> 台在线</span>
      <div className="desk-segments" role="group" aria-label="筛选打印机">{([['all','全部'],['printing','打印中'],['attention','需关注']] as const).map(([id,label])=><button key={id} aria-pressed={id===filter} onClick={()=>setFilter(id)}>{label}</button>)}</div>
    </header>
    <div className="printer-fleet-columns" aria-hidden="true"><span>设备</span><span>状态 / 任务</span><span>进度 / 剩余时间</span><span/></div>
    <ul>{shown.map(item=>{
      const s=item.status;const fresh=item.profile.enabled&&live(s);
      return <li key={item.profile.id}><button className="printer-fleet-row" aria-label={'查看打印机 '+item.profile.name} onClick={()=>onSelect(item.profile.id)}>
        <span className="printer-fleet-device"><Printer3D size={20}/><span><strong title={item.profile.name}>{item.profile.name}</strong><small>{printerSource(item)}</small></span></span>
        <span className="printer-fleet-task">
          <StatusLabel item={item}/>
          {fresh&&<span className="printer-fleet-job" title={s.jobName||undefined}>{s.jobName||(s.state==='idle'?'暂无打印任务':'暂无任务信息')}</span>}
          {!fresh&&s.updatedAt&&<small>上次读取 {formatDate(s.updatedAt)}</small>}
        </span>
        <span className="printer-fleet-progress"><ProgressReadout value={fresh?s.progress:null}/>
          {fresh&&s.remainingSeconds!=null&&<small><RollingValue text={duration(s.remainingSeconds)}/></small>}
        </span>
        <ChevronRight size={15}/>
      </button></li>;
    })}</ul>
    {!shown.length&&<p className="printer-fleet-empty">{filter==='printing'?'当前没有正在打印的设备。':'当前没有需要关注的设备。'}</p>}
  </section>;
}

export default function PrintersPage() {
  const { app, notify } = useDesk();
  const [local, setWorkspace] = useState<PrinterWorkspace>({ printers: [], events: [] });
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const visible = useWindowVisible();
  const [loadError, setLoadError] = useState('');
  const [selected, setSelected] = useState('');
  const [tab, setTab] = useState<'status' | 'job' | 'connection'>('status');
  const [editing, setEditing] = useState<PrinterRecord | 'new' | null>(null);
  const [discovering,setDiscovering]=useState(false);
  const [candidate,setCandidate]=useState<PrinterDiscoveryCandidate|null>(null);
  const native=desktopRuntime&&!app.demoMode;
  const cloud=useBambuCloud(native,visible);
  const remote=cloud.data.printers;
  // Keep the selected route stable. Never redirect a command to another connection.
  const combined:PrinterRecord[]=[];
  const rank=(p:PrinterRecord)=>(live(p.status)?8:0)+(fromCloud(p)?0:4)+(p.profile.allowControl?2:0)+(p.profile.id.startsWith('screen/')&&!screenCloud(p)?1:0);
  for (const device of [...local.printers,...remote]) {
    const i=combined.findIndex(p=>sameEndpoint(p.profile,device.profile));
    if (i<0) combined.push(device);
    else if (rank(device)>rank(combined[i])) combined[i]=device;
  }
  const workspace={...local,printers:combined};
  const newPrinter=(found:PrinterDiscoveryCandidate|null=null)=>{
    setDiscovering(false);setCandidate(found);setEditing('new');
  };
  const [removing, setRemoving] = useState<PrinterRecord | null>(null);
  const [cancel, setCancel] = useState<PrinterRecord | null>(null);
  const [fileResult,setFileResult]=useState<{printerId:string;data:PrinterFiles}|null>(null);
  const active = useRef(true);
  const mutating = useRef(false);
  const readVersion=useRef(0);
  const reading=useRef<number|null>(null);
  const load = useCallback(async () => {
    if (!active.current || mutating.current || reading.current===readVersion.current) return;
    const version=++readVersion.current;
    reading.current=version;
    try {
      const next = await command<PrinterWorkspace>('get_printer_workspace');
      if (active.current && version===readVersion.current && !mutating.current) { setWorkspace(next); setLoadError(''); }
    } catch (error) { if (active.current&&version===readVersion.current) setLoadError(errorText(error)); }
    finally {
      if (reading.current===version) reading.current=null;
      if (active.current&&version===readVersion.current) setLoading(false);
    }
  }, []);
  useEffect(() => {
    active.current=true;
    if (!visible) return;
    void load();
    const timer=window.setInterval(()=>{if (!document.hidden) void load();},5000);
    return ()=>{ active.current=false; readVersion.current++; window.clearInterval(timer); };
  },[load,visible,app.device.connected]);
  const record=[...local.printers,...remote].find(item=>item.profile.id===selected);
  const remoteSelected=record&&fromCloud(record);
  const files=fileResult?.printerId===selected?fileResult.data:null;
  useEffect(()=>setFileResult(null),[selected]);
  function openPrinter(id:string){setSelected(id);setTab('status');}
  const mutate = async (name: string, args: Record<string, unknown>, message?: string) => {
    readVersion.current++;setBusy(true); mutating.current = true;
    try { const next = await command<PrinterWorkspace>(name, {...args,deviceId:app.device.id}); if (active.current) { setWorkspace(next); setLoadError(''); if (message) notify(message, 'success'); } return next; }
    catch (error) { notify(errorText(error), 'error'); return null; }
    finally { setBusy(false); mutating.current = false; }
  };
  const control = async (item: PrinterRecord, action: PrinterAction, confirmed = false) => {
    readVersion.current++;setBusy(true); mutating.current = true;
    try {
      if(screenCloud(item)) return;
      if(fromCloud(item)){
        if(action!=='lightOn'&&action!=='lightOff')throw new Error('请通过拓竹官方应用控制任务');
        await command('bambu_light',{id:item.profile.id,on:action==='lightOn'});await cloud.run({action:'view'});notify('已确认照明状态','success');return;
      }
      const result = await command<PrinterCommandResult>('printer_command', { id: item.profile.id, action, confirmed,deviceId:app.device.id,jobName:item.status.jobName });
      setWorkspace(old => ({ ...old, printers: old.printers.map(printer => printer.profile.id === item.profile.id ? { ...printer, status: result.snapshot } : printer) }));
      notify(`${result.message}${result.accepted && !result.confirmed ? '（已发送，尚未确认完成）' : ''}`, result.confirmed ? 'success' : result.accepted ? 'info' : 'error');
      setCancel(null);
    } catch (error) { notify(errorText(error), 'error'); }
    finally { setBusy(false); mutating.current = false; void load(); }
  };
  const supports = (action: PrinterAction) => Boolean(record && record.profile.enabled && record.profile.allowControl && record.status.connection === 'online' && !record.status.stale && record.status.capabilities.includes(action));
  const status = record?.status;
  const statusNotice=record?printerStatusNotice(record):null;
  const events = workspace.events.filter(event=>!record||event.printerId===record.profile.id).slice(0,10);
  return <div className="printers-page">
    <PageActions>
      {native&&!remoteSelected&&!!local.printers.length&&<button className="button" disabled={busy||loading} onClick={()=>void mutate('refresh_printers',record?{id:record.profile.id}:{},'已查询打印机状态。')}><RefreshCw size={15} className={busy?'spin':''}/>刷新状态</button>}
      {native?<button className="button primary" disabled={busy||loading} onClick={()=>setDiscovering(true)}><ScanLine size={15}/>扫描打印机</button>:
        <button className="button primary" disabled={busy||loading} onClick={()=>newPrinter()}><Printer3D size={15}/>添加演示配置</button>}
    </PageActions>
    {loadError && <div className="inline-error">{loadError}<button className="text-button" onClick={() => void load()}>重新读取</button></div>}
    {loading&&!remote.length ? <section className="desk-printer-empty" role="status"><LoaderCircle className="spin" size={22}/><h2>正在读取打印机</h2></section> : !workspace.printers.length ? <section className="desk-printer-empty empty-fleet"><Printer3D size={40} strokeWidth={1.4}/><div><h2>还没有打印机</h2><p>{native?'扫描局域网或手动添加设备。':'使用演示配置预览打印机面板。'}</p></div></section> : !record||!status?<PrinterFleet printers={workspace.printers} onSelect={openPrinter}/>:<section className="printer-machine">
      <header className="printer-machine-header"><button className="text-button" onClick={()=>setSelected('')}><ArrowLeft size={15}/>打印机总览</button>
        <div className="printer-machine-heading"><div><h2>{record.profile.name}</h2><p>{printerSource(record)}</p></div><StatusLabel item={record}/></div>
      </header>
      <div className="desk-tabs" role="group" aria-label="打印机详情视图">{([{id:'status',label:'设备状态'},{id:'job',label:'设备文件'},{id:'connection',label:'连接设置'}] as const).filter(item=>!remoteSelected||item.id!=='job').map(item=><button key={item.id} aria-pressed={tab===item.id} onClick={()=>setTab(item.id)}>{item.label}</button>)}</div>
        <div className="detail-body">
          {tab==='status'&&statusNotice&&<div className={`notice ${statusNotice.tone==='warning'?'warning-notice':''}`} role="status"><Info size={16}/><span>{statusNotice.message}</span><button className="text-button" onClick={()=>setTab('connection')}>连接设置<ChevronRight size={14}/></button></div>}
          {tab==='status'&&<>
            <div className="printer-machine-grid">
              <section className="printer-job-panel"><header><h3>打印任务</h3><span>{!record.profile.enabled||!live(status)?'上次读取':'更新于'} {status.updatedAt?formatDate(status.updatedAt):'—'}</span></header>
                <strong className="printer-job-name">{status.jobName||(live(status)&&status.state==='idle'?'当前空闲':'暂无任务信息')}</strong><ProgressReadout value={status.progress}/>
                <dl className="printer-job-times"><div><dt>已用时间</dt><dd><RollingValue text={duration(status.elapsedSeconds)}/></dd></div><div><dt>预计剩余</dt><dd><RollingValue text={duration(status.remainingSeconds)}/></dd></div><div><dt>层数</dt><dd><RollingValue text={status.currentLayer??'—'}/> / <RollingValue text={status.totalLayers??'—'}/></dd></div></dl>
                {native&&(remoteSelected||status.controlAccess==='signed-required')&&<div className="printer-job-controls"><OfficialControls/></div>}
                {(['pause','resume','cancel'] as const).some(supports)&&<div className="printer-job-controls">
                  {supports('pause')&&<button className="button" disabled={busy} onClick={()=>void control(record,'pause')}><Pause size={14}/>暂停</button>}
                  {supports('resume')&&<button className="button" disabled={busy} onClick={()=>void control(record,'resume')}><Play size={14}/>继续</button>}
                  {supports('cancel')&&<button className="button danger-text" disabled={busy} onClick={()=>setCancel(record)}><Square size={13}/>取消打印</button>}
                </div>}
              </section>
              <section className="printer-sensors"><header><h3>温度与照明</h3></header>
                <table><thead><tr><th>部件</th><th>实际</th><th>目标</th></tr></thead><tbody>{([['喷嘴',status.nozzle],['热床',status.bed],['腔体',status.chamber]] as const).map(([name,t])=><tr key={name}><th scope="row">{name}</th><td><RollingValue text={temperature(t.actual)}/></td><td><RollingValue text={temperature(t.target)}/></td></tr>)}</tbody></table>
                <div className="printer-machine-light"><Lightbulb size={15}/><span>照明</span><strong>{status.lightOn==null?'—':status.lightOn?'已开启':'已关闭'}</strong>
                  {supports('lightOn')&&status.lightOn!==true&&<button className="text-button" disabled={busy} onClick={()=>void control(record,'lightOn')}>开灯</button>}
                  {supports('lightOff')&&status.lightOn!==false&&<button className="text-button" disabled={busy} onClick={()=>void control(record,'lightOff')}>关灯</button>}
                </div>
              </section>
            </div>
            {!remoteSelected&&live(status)&&!record.profile.allowControl&&
              <button className="text-button printer-readonly" onClick={()=>setTab('connection')}>DSC 仅查看 · 设置控制权限 <ChevronRight size={14}/></button>}
          </>}
          {tab==='job'&&<><div className="split-heading"><h3>设备文件</h3><button className="button button-small" disabled={busy} onClick={async () => { setBusy(true); try { const id=record.profile.id;setFileResult({printerId:id,data:await command<PrinterFiles>('get_printer_files',{id})}); } catch (error) { notify(errorText(error), 'error'); } finally { setBusy(false); } }}><FileText size={14} />读取文件列表</button></div>{files ? <><p className="controls-note">{files.message}</p>{files.supported && files.files.length > 0 && <div className="table-wrap"><table><thead><tr><th>文件名</th><th>大小</th><th>修改时间</th></tr></thead><tbody>{files.files.map(file => <tr key={file.path}><td>{file.name}</td><td>{file.sizeBytes === null ? '—' : `${(file.sizeBytes / 1024).toFixed(1)} KB`}</td><td>{formatDate(file.modifiedAt)}</td></tr>)}</tbody></table></div>}{files.supported && !files.files.length && <p className="controls-note">设备未返回文件。</p>}</> : <p className="controls-note">按需读取，当前不支持从此处上传或启动文件。</p>}</>}
          {tab==='connection'&&remoteSelected&&<><dl className="info-list"><div><dt>来源</dt><dd>{printerSource(record)} · {screenCloud(record)?record.profile.address:cloud.data.region==='cn'?'中国大陆':'国际区'}</dd></div><div><dt>设备序列号</dt><dd>{record.profile.serial}</dd></div><div><dt>最近状态</dt><dd>{status.updatedAt?formatDate(status.updatedAt):'等待实时报告'}</dd></div></dl><div className="printer-controls"><OfficialControls/></div></>}
          {tab === 'connection' && !remoteSelected&& <><dl className="info-list"><div><dt>协议</dt><dd>{kinds[record.profile.kind]}</dd></div><div><dt>地址</dt><dd>{record.profile.address}</dd></div>{record.profile.kind === 'bambu' && <div><dt>序列号</dt><dd>{record.profile.serial || '未配置'}</dd></div>}<div><dt>访问凭据</dt><dd>{record.secretConfigured ? (record.profile.id.startsWith('screen/')?'已保存在实体屏':'已保存在系统凭据中') : '未配置'}</dd></div><div><dt>轮询周期</dt><dd>{record.profile.pollIntervalSeconds} 秒</dd></div><div><dt>DSC 本机控制</dt><dd>{record.profile.allowControl ? '已允许' : '关闭，仅查看'}</dd></div>{record.profile.kind==='bambu'&&<><div><dt>设备端控制权限</dt><dd>{status.controlAccess==='available'?'已开放':status.controlAccess==='signed-required'||status.controlAccess==='restricted'?'任务仅可查看':'等待上报'}</dd></div></>}</dl><details className="printer-connection-diagnostics"><summary>连接诊断</summary><dl className="info-list"><div><dt>固件版本</dt><dd>{status.firmware||'未提供'}</dd></div><div><dt>最后成功读取</dt><dd>{status.updatedAt?formatDate(status.updatedAt):'—'}</dd></div><div><dt>最近尝试</dt><dd>{formatDate(status.lastAttemptAt)}</dd></div></dl>{record.profile.certificateFingerprint && <div className="certificate-box"><p>TLS 证书 SHA-256 指纹</p><code>{record.profile.certificateFingerprint}</code></div>}</details><div className="printer-controls"><button className="button" onClick={() => setEditing(record)}><Settings2 size={15} />编辑连接</button><button className="button danger-text" onClick={() => setRemoving(record)}><Trash2 size={15} />删除配置</button></div></>}
        </div>
    </section>}
    {!!events.length && <details className="printer-adapter-details"><summary>操作记录</summary><div className="table-wrap"><table><thead><tr><th>时间</th><th>打印机</th><th>操作</th><th>结果</th></tr></thead><tbody>{events.map(event => <tr key={event.id}><td>{formatDate(event.at)}</td><td>{workspace.printers.find(item => item.profile.id === event.printerId)?.profile.name || event.printerId}</td><td>{actionLabels[event.action as PrinterAction] || event.action}</td><td>{event.message}</td></tr>)}</tbody></table></div></details>}
    {!native&&<p className="page-note">演示模式 · 仅保存配置</p>}
    {discovering&&<PrinterDiscovery supported={native} printers={local.printers.filter(p=>!screenCloud(p))} onClose={()=>setDiscovering(false)} onManual={()=>newPrinter()} onPick={found=>newPrinter(found)} onView={id=>{openPrinter(id);setDiscovering(false);}}/>}
    {editing&&<PrinterEditor native={native} cloud={cloud} onCloudDone={()=>{setSelected('');setEditing(null);setCandidate(null);}} record={editing==='new'?undefined:editing} candidate={editing==='new'?candidate:null} onClose={()=>{setEditing(null);setCandidate(null);}} onSave={async(profile,secret)=>{
      const existing=candidate&&local.printers.find(item=>!screenCloud(item)&&sameEndpoint(item.profile,profile));
      if(existing){setSelected(existing.profile.id);setTab('connection');setEditing(null);setCandidate(null);notify('这台打印机已添加。','info');return true;}
      const saved=await mutate('save_printer',{profile,...(secret!==undefined?{secret}:{})});
      if(!saved)return false;
      const added=saved.printers.find(item=>item.profile.id===profile.id)||saved.printers.find(item=>!workspace.printers.some(old=>old.profile.id===item.profile.id)&&sameEndpoint(item.profile,profile));
      const id=added?.profile.id;
      setSelected(id||profile.id);setTab('status');setEditing(null);setCandidate(null);
      if(!profile.id&&native&&id&&profile.enabled){
        const refreshed=await mutate('refresh_printers',{id});
        const observed=refreshed?.printers.find(item=>item.profile.id===id)?.status;
        if(observed){
          const online=observed.connection==='online'&&!observed.stale;
          notify(online?'已连接到 '+profile.name:'已保存配置，等待设备连接。',online?'success':'info');
        }
      }else notify(desktopRuntime?'打印机配置已保存。':'演示配置已保存到本浏览器。','success');
      return true;
    }}/>}
    {removing && <Modal title={`删除“${removing.profile.name}”？`} subtitle="移除本机配置与保存的凭据，不会删除打印机中的文件。" onClose={() => setRemoving(null)}><div className="form-body"><div className="modal-actions"><button className="button" onClick={() => setRemoving(null)}>保留配置</button><button className="button danger-button" disabled={busy} onClick={async () => { if (await mutate('remove_printer', { id: removing.profile.id }, '打印机配置已删除。')) setRemoving(null); }}>删除配置</button></div></div></Modal>}
    {cancel && <Modal title="确认取消当前打印？" subtitle="这是对真实打印机的操作，当前打印任务将被终止。" onClose={() => setCancel(null)}><div className="form-body"><dl className="info-list"><div><dt>打印机</dt><dd>{cancel.profile.name}</dd></div><div><dt>任务</dt><dd>{cancel.status.jobName || '设备当前任务'}</dd></div></dl><p className="field-help">取消后通常无法从当前位置继续，已打印部分可能需要清理。</p><div className="modal-actions"><button className="button" onClick={() => setCancel(null)}>返回</button><button className="button danger-button" disabled={busy} onClick={() => void control(cancel, 'cancel', true)}>确认取消打印</button></div></div></Modal>}
  </div>;
}

type PrinterEndpoint=Pick<PrinterProfile,'kind'|'address'|'serial'>;
function addressKey(address:string){
  const trimmed=address.trim();
  try{
    const url=new URL(trimmed.includes('://')?trimmed:'http://'+trimmed);
    return url.host+url.pathname.replace(/\/+$/,'')+url.search;
  }catch{return trimmed;}
}
function sameEndpoint(left:PrinterEndpoint,right:PrinterEndpoint){
  if(left.kind!==right.kind)return false;
  if (left.kind==='bambu'&&left.serial.trim()&&right.serial.trim())
    return left.serial.trim().toUpperCase()===right.serial.trim().toUpperCase();
  return !!left.address.trim()&&addressKey(left.address)===addressKey(right.address);
}
type ScanPhase='searching'|'cancelling'|'complete'|'cancelled'|'error';
function PrinterDiscovery({supported,printers,onClose,onManual,onPick,onView}:{
  supported:boolean;printers:PrinterRecord[];onClose:()=>void;onManual:()=>void;
  onPick:(printer:PrinterDiscoveryCandidate)=>void;onView:(id:string)=>void;
}){
  const current=useRef<string|null>(null);
  const [phase,setPhase]=useState<ScanPhase>('searching');
  const [rows,setRows]=useState<PrinterDiscoveryCandidate[]>([]);
  const [warnings,setWarnings]=useState<string[]>([]);
  const [error,setError]=useState('');
  const scan=useCallback(async()=>{
    if(!supported||current.current)return;
    const scanId=crypto.randomUUID();
    current.current=scanId;setPhase('searching');setRows([]);setWarnings([]);setError('');
    try{
      const result=await command<PrinterDiscoveryResult>('discover_printers',{scanId});
      if(current.current!==scanId)return;
      if(result.scanId!==scanId)throw new Error('扫描结果与当前请求不匹配，请重新扫描。');
      setRows(result.candidates);setWarnings(result.warnings);setError('');
      setPhase(result.cancelled?'cancelled':'complete');
    }catch(e){if(current.current===scanId){setError(errorText(e));setPhase('error');}}
    finally{if(current.current===scanId)current.current=null;}
  },[supported]);
  useEffect(()=>{
    const timer=window.setTimeout(()=>void scan(),0);
    return ()=>{
      window.clearTimeout(timer);
      const id=current.current;current.current=null;
      if(id)void command('cancel_printer_discovery',{scanId:id}).catch(()=>{});
    };
  },[scan]);
  async function cancelScan(){
    const id=current.current;if(!id||phase==='cancelling')return;
    setPhase('cancelling');
    try{await command('cancel_printer_discovery',{scanId:id});}
    catch(e){if(current.current===id){setError(errorText(e));setPhase('searching');}}
  }
  const pending=supported&&(phase==='searching'||phase==='cancelling');
  const title=!supported?'演示模式无法扫描局域网':pending?(phase==='cancelling'?'正在取消扫描':'正在扫描局域网'):phase==='error'?'扫描失败':phase==='cancelled'?'扫描已取消':rows.length?'发现 '+rows.length+' 台打印机':'没有发现打印机';
  return <Modal title="扫描打印机" className="printer-discovery-modal" onClose={onClose}>
    <div className="printer-discovery-body">
      <div className="printer-scan-status" role="status" aria-live="polite">
        {pending?<LoaderCircle className="spin" size={19}/>:<ScanLine size={19}/>}
        <div><strong>{title}</strong>
          {supported&&phase==='complete'&&!rows.length&&<p>确认打印机已开机，并与电脑连接同一局域网。</p>}
        </div>
      </div>
      {error&&<p role="alert" className="inline-error">{error}</p>}
      {rows.length>0&&<ul className="printer-discovery-list" aria-label="扫描结果">{rows.map(found=>{
        const saved=printers.find(p=>sameEndpoint(p.profile,found));
        return <li key={found.id}><Printer3D size={18} aria-hidden="true"/><div className="printer-discovery-ident">
          <strong>{found.name}</strong><span>{found.model||kinds[found.kind]} · {found.address}</span>
        </div>{saved?<div className="printer-discovery-existing"><small>已添加</small><button className="text-button" aria-label={'查看 '+found.name} onClick={()=>onView(saved.profile.id)}>查看</button></div>:
          <button className="button" aria-label={'选择 '+found.name} onClick={()=>onPick(found)}>选择<ArrowRight size={13}/></button>}</li>;
      })}</ul>}
      {warnings.length>0&&<details className="printer-discovery-warnings" open={!rows.length}><summary>扫描提示</summary>{warnings.map((warning,index)=><p key={index}>{warning}</p>)}</details>}
    </div>
    <footer className="printer-discovery-footer"><button className="text-button" onClick={onManual}>手动添加</button>
      {pending?<button className="button" disabled={phase==='cancelling'} onClick={()=>void cancelScan()}>取消扫描</button>:
       supported?<button className="button" onClick={()=>void scan()}><RefreshCw size={14}/>重新扫描</button>:
       <button className="button" onClick={onClose}>关闭</button>}
    </footer>
  </Modal>;
}

function PrinterEditor({ native, cloud, onCloudDone, record, candidate, onClose, onSave }: { native: boolean; cloud: ReturnType<typeof useBambuCloud>; onCloudDone: () => void; record?: PrinterRecord; candidate:PrinterDiscoveryCandidate|null; onClose: () => void; onSave: (profile: PrinterFormProfile, secret?: string) => Promise<boolean> }) {
  const { notify } = useDesk();
  const [profile, setProfile] = useState<PrinterFormProfile>(() => {
    if (!record) return candidate ? { ...blankProfile(), name: Array.from(candidate.name.trim()).slice(0, 64).join('') || candidate.address, kind: candidate.kind, address: candidate.address, serial: candidate.serial } : native ? { ...blankProfile(), kind: 'bambu' } : blankProfile();
    const { certificateFingerprint, ...editable } = record.profile;
    return editable;
  });
  const [secret, setSecret] = useState('');
  const [clearSecret, setClearSecret] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const set = <K extends keyof PrinterFormProfile>(key: K, value: PrinterFormProfile[K]) => { setProfile(old => ({ ...old, [key]: value })); setError(''); };
  const bambu = profile.kind === 'bambu';
  const [cloudOpen,setCloudOpen]=useState(false);
  const canOpenCloud=native&&!record&&bambu;
  const credentialRequired = native && !record && profile.kind !== 'moonraker';
  const submit = async (event: React.FormEvent) => {
    event.preventDefault(); setError('');
    if (!profile.name.trim() || !profile.address.trim()) { setError('请填写名称和局域网地址。'); return; }
    if (Array.from(profile.name.trim()).length > 64) { setError('打印机名称最多 64 个字符。'); return; }
    if (!Number.isInteger(profile.pollIntervalSeconds) || profile.pollIntervalSeconds < 5 || profile.pollIntervalSeconds > 300) { setError('轮询周期应为 5～300 秒。'); return; }
    if (profile.kind === 'bambu' && !profile.serial.trim()) { setError('Bambu Lab 连接需要设备序列号。'); return; }
    if (credentialRequired && !secret.trim()) { setError(bambu ? '请输入 LAN 访问码。' : '请输入 API 密钥。'); return; }
    setBusy(true);
    try {
      const saved = await onSave({ ...profile, name: profile.name.trim(), address: profile.address.trim(), serial: profile.serial.trim() }, clearSecret ? '' : secret || undefined);
      if (!saved) setError('连接配置保存失败，请检查连接后重试。');
    }
    catch (failure) { setError(errorText(failure)); notify(errorText(failure), 'error'); }
    finally { setBusy(false); }
  };
  const serialField=<label className="field-label">设备序列号<input required value={profile.serial} onChange={e=>set('serial',e.target.value)} autoComplete="off"/></label>;
  const nameField=<label className="field-label">名称<input required maxLength={64} value={profile.name} onChange={e=>set('name',e.target.value)} placeholder="例如 工作室打印机"/></label>;
  const pollingFields=<div className="form-grid">
    <label className="field-label">轮询周期（秒）<input type="number" min={5} max={300} required value={profile.pollIntervalSeconds} onChange={e=>set('pollIntervalSeconds',Number(e.target.value))}/></label>
    <div className="field-label"><span>定时查询</span><Toggle label="启用打印机定时查询" checked={profile.enabled} onChange={v=>set('enabled',v)}/></div>
  </div>;
  const permissions=<div className="settings-form-row"><span className="control-label">允许控制打印机</span><Toggle label="允许控制打印机" checked={profile.allowControl} onChange={v=>set('allowControl',v)}/></div>;
  const close=()=>{if(!busy)onClose();};
  if(cloudOpen&&canOpenCloud)return <CloudDialog cloud={cloud} close={()=>setCloudOpen(false)} onDone={onCloudDone}/>;
  return <Modal title={record?'编辑连接':candidate?'连接打印机':'手动添加打印机'} className="printer-editor-modal" onClose={close}>
    <form className="form-body printer-editor-form" onSubmit={submit}>
      <div className="printer-editor-content">
      {error&&<div className="inline-error" role="alert">{error}</div>}
      {canOpenCloud&&(cloud.error||cloud.data.message)&&<div className="inline-error" role="status">{cloud.error||cloud.data.message}</div>}
      {candidate?<div className="printer-connection-summary"><Printer3D size={22}/><div><strong>{profile.name}</strong><span>{kinds[profile.kind]} · {profile.address}</span></div></div>:
       <div className="form-grid">{nameField}<div className="field-label"><span>连接协议</span>
         <ChoiceMenu label="连接协议" value={profile.kind} options={Object.entries(kinds).map(([value,label])=>({value,label}))}
           onChange={v=>{setProfile(old=>({...old,kind:v as PrinterKind,serial:'',developerMode:false}));setSecret('');setError('');}}/></div>
         <label className="field-label field-span">{bambu?'打印机 IP / 主机名':'服务地址'}<input required autoComplete="off" value={profile.address} onChange={e=>set('address',e.target.value)} placeholder={bambu?'192.168.1.50':profile.kind==='moonraker'?'http://192.168.1.50:7125':'http://192.168.1.50'}/></label>
       </div>}
      <div className="form-grid">
        {bambu&&!candidate?.serial&&serialField}
        {native&&<label className="field-label field-span">{bambu?'LAN 访问码':profile.kind==='moonraker'?'API 密钥（选填）':'API 密钥'}<input type="password" autoComplete="new-password" autoFocus={!!candidate} required={credentialRequired} value={secret} disabled={clearSecret} onChange={e=>{setSecret(e.target.value);setError('');}} placeholder={record?.secretConfigured?'留空保留现有凭据':undefined}/></label>}
      </div>
      <details className="printer-discovery-options">
        <summary>其他设置</summary>
        {candidate&&nameField}
        {bambu&&candidate?.serial&&serialField}
        {pollingFields}
        {permissions}
        {record?.secretConfigured&&<label className="checkbox-label"><input type="checkbox" checked={clearSecret} onChange={e=>{setClearSecret(e.target.checked);if(e.target.checked)setSecret('');}}/>保存时清除凭据</label>}
      </details>
      </div>
      <div className="modal-actions">
        {canOpenCloud&&<button type="button" className="text-button printer-cloud-entry" disabled={busy||cloud.busy} onClick={()=>{cloud.clear();setSecret('');setCloudOpen(true);}}><Cloud size={16}/>拓竹云</button>}
        <button type="button" className="button" disabled={busy} onClick={close}>取消</button><button type="submit" className="button primary" disabled={busy}>{busy?<LoaderCircle size={15} className="spin"/>:<Check size={15}/>} {record||!native?'保存':busy?'正在连接':'连接'}</button></div>
    </form>
  </Modal>;
}
