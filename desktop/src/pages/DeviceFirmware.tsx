import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, Download, FileUp, RefreshCw, Settings2 } from 'lucide-react';
import { open, save } from '@tauri-apps/plugin-dialog';
import type { DeviceFirmwareCapabilities as DeviceUpdate, FirmwareJob as Job, FirmwareCloudCheck, FirmwareExport, FirmwarePackage, FirmwareSourceConfig, FirmwareWorkspace } from '../../../protocol/firmware';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { errorText, formatDate, Modal } from '../ui';
import PageActions from '../PageActions';

const sizes = (n: number) => n >= 1048576 ? (n / 1048576).toFixed(1) + ' MiB' : n >= 1024 ? (n/1024).toFixed(1) + ' KiB' : n + ' B';
const cloudState = { unconfigured:'未配置更新源','not-checked':'尚未检查',verified:'目录签名已验证',stale:'上次验证的目录已过期',error:'检查失败' } as const;
const modeNames = { full:'完整包',delta:'增量包',legacy:'旧版包' } as const;
const jobLabels: Record<Job['state'],string> = {
  queued:'等待传输', verifying:'检查本机文件', staging:'准备设备目录', uploading:'正在传输文件',
  'verifying-device':'校验设备文件', ready:'已暂存，等待应用', activating:'正在应用运行包',
  complete:'已应用', 'rolled-back':'已回退到原运行包', failed:'更新失败', unknown:'应用结果尚未确认',
  interrupted:'传输已中断', superseded:'已由新任务替代',
};
const finishedJobs = new Set<Job['state']>(['complete','rolled-back','failed','interrupted','superseded']);
type Inspection = {archivePath:string;manifestPath:string | null;pkg:FirmwarePackage};

type Verification = {phase:'idle'|'checking'} | {phase:'verified';value:Inspection} | {phase:'mismatch'|'invalid';message:string;digests?:{actual:string;expected:string}};
function checkFailure(e:unknown):Extract<Verification,{message:string}>{
  const message=errorText(e);
  const mismatch=/(SHA[ -]?256|摘要|哈希|校验).*?(不一致|不匹配)/i.test(message);
  const hashes=message.match(/实测 SHA-256：([0-9a-f]{64})\s+清单 SHA-256：([0-9a-f]{64})/i);
  if(mismatch && hashes)return {phase:'mismatch',message,digests:{actual:hashes[1],expected:hashes[2]}};
  return {phase:mismatch?'mismatch':'invalid',message};
}

const disabledSource:FirmwareSourceConfig={url:null,publicKeyHex:null,channel:'stable'};
function officialSource(workspace:FirmwareWorkspace | null, source?:FirmwareSourceConfig|null) {
  return workspace?.officialSources.find(s=>s.url===source?.url && s.publicKeyHex===source.publicKeyHex && s.channel===source.channel);
}
const hostOf=(s:FirmwareSourceConfig)=>new URL(s.url!).hostname;
const channelName=(id:string)=>id==='stable'?'稳定版':id==='beta'?'内测版':id;

export default function DeviceFirmware() {
  const {app,notify,holdNavigation,connect} = useDesk();
  const [workspace,setWorkspace]=useState<FirmwareWorkspace | null>(null);
  const [error,setError]=useState('');
  const [device,setDevice]=useState<DeviceUpdate | null>(null);
  const [deviceError,setDeviceError]=useState('');
  const [job,setJob]=useState<Job | null>(null);
  const [jobId,setJobId]=useState('');
  const [jobError,setJobError]=useState('');
  const [activating,setActivating]=useState(false);
  const [activationAttempt,setActivationAttempt]=useState('');
  const [deviceRevision,setDeviceRevision]=useState(0);
  const connected = desktopRuntime && !app.demoMode && app.device.connected;
  const deviceKey = app.device.id || app.device.address;
  const storageKey = 'dsc-firmware-job:' + deviceKey;
  useEffect(()=>{
    setJob(null); setJobError(''); setActivating(false);
    let stored='';try{stored=localStorage.getItem(storageKey)||'';}catch{/* storage may be unavailable */}
    setJobId(stored);
  },[storageKey]);
  useEffect(()=>{
    let active=true;
    setDevice(null);setDeviceError('');
    if(connected)command<DeviceUpdate>('get_device_firmware_status').then(result=>{if(active)setDevice(result);}).catch(e=>{if(active)setDeviceError(errorText(e));});
    return ()=>{active=false;};
  },[deviceKey,connected,deviceRevision]);
  useEffect(()=>{
    if(!jobId || !connected)return;
    let active=true, timer=0;
    const read=async()=>{
      try{
        const next=await command<Job>('get_device_firmware_job',{jobId});
        if(!active)return;
        setJob({...next,jobId});setJobError('');
        if(finishedJobs.has(next.state)){
          try{localStorage.removeItem(storageKey);}catch{/* session remains visible */}
          setDeviceRevision(n=>n+1); return;
        }
        timer=window.setTimeout(()=>void read(), next.state==='ready' || next.state==='unknown' ? 2500 : 700);
      }catch(e){if(active){setJobError(errorText(e));timer=window.setTimeout(()=>void read(),3500);}}
    };
    void read();return ()=>{active=false;window.clearTimeout(timer);};
  },[jobId,storageKey,connected]);
  const track=(next:Job)=>{
    try{localStorage.setItem(storageKey,next.jobId);}catch{/* track current job in memory */}
    setJob(next);setJobId(next.jobId);setJobError('');
  };
  const [busy,setBusy]=useState(false);
  const [downloading,setDownloading]=useState<string|null>(null);
  const [importing,setImporting]=useState(false);
  const [archive,setArchive]=useState('');
  const [manifest,setManifest]=useState('');
  const [verification,setVerification]=useState<Verification>({phase:'idle'});
  const inspection=verification.phase==='verified'?verification.value:null;
  const [draft,setDraft]=useState<FirmwareSourceConfig | null>(null);
  const [betaCode,setBetaCode]=useState('');
  const [custom,setCustom]=useState(false);
  const [checkedBeta,setCheckedBeta]=useState(false);
  const official=officialSource(workspace,workspace?.source);
  const beta=official?.channel==='beta';
  const draftOfficial=officialSource(workspace,draft);
  const canCheck=!!workspace?.source.url && !!workspace.source.publicKeyHex && (!official || !!workspace.updateId) && (!beta || !!betaCode.trim());
  const resetCode=()=>{setBetaCode('');setCheckedBeta(false);};
  const [detail,setDetail]=useState<FirmwarePackage | null>(null);
  const [eligibility,setEligibility]=useState<{id:string; caps:DeviceUpdate} | null>(null);
  const [eligibilityError,setEligibilityError]=useState('');
  useEffect(()=>{
    let active=true;
    setEligibility(null);setEligibilityError('');
    if(detail?.installMode==='staged-runtime' && connected){
      const id=detail.id;
      command<DeviceUpdate>('get_device_firmware_status',{packageId:id}).then(caps=>{
        if(active)setEligibility({id,caps});
      }).catch(e=>{if(active)setEligibilityError(errorText(e));});
    }
    return ()=>{active=false;};
  },[detail,deviceKey,connected,deviceRevision]);
  const requestId=useRef(0);
  const load=useCallback(async()=>{
    const id=++requestId.current;
    const next=await command<FirmwareWorkspace>('get_firmware_workspace');
    if(id===requestId.current)setWorkspace(next);
  },[]);
  useEffect(()=>{
    setWorkspace(null);resetCode();setDraft(null);
    if(desktopRuntime)void load().catch(e=>setError(errorText(e)));
    return ()=>{requestId.current++;};
  },[load,deviceKey,connected]);
  const run=async(action:()=>Promise<void>)=>{const release=holdNavigation();setBusy(true);setError('');try{await action();}catch(e){setError(errorText(e));}finally{setBusy(false);release();}};
  const checkCloud=()=>run(async()=>{
    const id=++requestId.current;
    setCheckedBeta(false);
    const cloud=await command<FirmwareCloudCheck>('check_firmware_cloud',{betaCode:beta?betaCode.trim():null});
    if(id!==requestId.current)return;
    setCheckedBeta(beta && cloud.status==='verified');
    setWorkspace(w=>w && {...w,cloud});
  });
  const selectFile=async(kind:'archive'|'manifest')=>{
    const path=await open({directory:false,multiple:false,title:kind==='archive'?'选择固件包或系统镜像':'选择固件清单',...(kind==='manifest'?{filters:[{name:'JSON 清单',extensions:['json']}]}:{})});
    if(!path)return;
    const archivePath=kind==='archive'?path:archive;
    const manifestPath=kind==='manifest'?path:manifest||null;
    if(kind==='archive')setArchive(path);else setManifest(path);
    if(!archivePath){setVerification({phase:'idle'});return;}
    setVerification({phase:'checking'});
    try{
      const pkg=await command<FirmwarePackage>('inspect_firmware_package',{archivePath,manifestPath});
      setVerification({phase:'verified',value:{archivePath,manifestPath,pkg}});
    }catch(e){setVerification(checkFailure(e));}
  };
  const importPackage=async()=>{
    if(!inspection)return;
    try{await command('import_firmware_package',{archivePath:inspection.archivePath,manifestPath:inspection.manifestPath});}
    catch(e){const failure=checkFailure(e);if(failure.phase==='mismatch'){setVerification(failure);return;}throw e;}
    await load();setImporting(false);notify('固件包已加入本机库。','success');
  };
  const exportPackage=async(pkg:FirmwarePackage)=>{
    const destination=await save({title:'导出固件与随附清单',defaultPath:pkg.archiveName});
    if(destination){const r=await command<FirmwareExport>('export_firmware_package',{packageId:pkg.id,destination});notify('固件包已导出至 '+r.archivePath,'success');}
  };
  const summarize=(p:FirmwarePackage)=>[p.encryptedCore?'加密核心':p.kind==='system-image'?'系统镜像':'设备运行时',modeNames[p.payloadMode],p.targetModel || '型号未声明',sizes(p.archiveBytes)].join(' · ');
  const stageReason = (pkg:FirmwarePackage) => {
    if(pkg.installMode==='export-only' || pkg.kind==='system-image')return '此包仅支持导出。';
    if(!connected)return app.demoMode && desktopRuntime ? '退出演示模式后可检查真实设备的更新能力。' : '连接设备后可检查传输条件。';
    if(!eligibility || eligibility.id!==pkg.id)return eligibilityError || '正在检查型号、基础版本、文件与更新卷空间…';
    const caps=eligibility.caps;
    if(!caps.available || !caps.rollbackSupported)return caps.reason || '设备未提供可回退的运行时更新能力。';
    if((jobId && !job) || (job && !finishedJobs.has(job.state) && job.state!=='unknown'))return '已有设备更新任务。';
    return '';
  };
  const installed=connected?(device?.installedVersion||app.device.runtimeVersion):null;
  const signed=workspace?.cloud.status==='verified'&&(!beta||checkedBeta)?workspace.cloud.releases:[];
  const selectedRelease=detail?signed.find(r=>r.archiveSha256===detail.id):undefined;
  const [rollbackOnly,setRollbackOnly]=useState(false);
  const versions=signed.filter(r=>!!r.rollback===rollbackOnly);
  const storageKnown = !!device && (device.available || !!device.storageKind || !!device.model);
  const temporary = device?.storageKind==='volatile' || (storageKnown && device?.persistent===false);
  const canActivate = job?.state==='ready' && !job.activationRequested && activationAttempt!==job.jobId && connected && job.targetDeviceId===app.device.id && job.targetAddress===app.device.address;
  const dialogError = error && <p className="inline-error" role="alert">{error}</p>;
  return <div className="device-tools"><PageActions><button className="button" disabled={!desktopRuntime||busy} onClick={()=>void run(async()=>{await load();setDeviceRevision(n=>n+1);})}><RefreshCw size={15}/>刷新</button></PageActions>
    {!draft && !importing && !detail && dialogError}
    <section className="device-tool-panel"><div className="device-tool-header"><div><h2>当前设备</h2><p>{connected ? app.device.name : desktopRuntime && app.demoMode ? '退出演示模式后可读取设备版本。' : '连接设备后读取当前版本。'}</p></div>{!app.device.connected && desktopRuntime && !app.demoMode && <button className="button" onClick={connect}>连接设备</button>}</div>
      <dl className="device-tool-metadata"><div><dt>固件版本</dt><dd>{connected ? app.device.firmwareVersion || '设备未提供' : '—'}</dd></div><div><dt>卡片运行时</dt><dd>{connected ? device?.installedVersion || app.device.runtimeVersion || '设备未提供' : '—'}</dd></div><div><dt>更新卷可用</dt><dd>{storageKnown && device ? sizes(device.availableBytes) : '—'}</dd></div></dl>{connected&&<p className="device-tool-help">{device?.protectedCore===true?(device.provisioned===false?'核心保护已启用 · 尚未配置设备密钥':'核心保护已启用 · 设备验签与解密'):device?.protectedCore===false?'开发版 · 未启用核心保护，无法安装加密核心':'尚未确认核心保护状态'}</p>}<details className="desk-disclosure"><summary>设备标识</summary><code>{connected ? app.device.id || '设备未提供' : '—'}</code>{workspace?.updateId && <p>更新编号　<code>{workspace.updateId}</code></p>}</details>{deviceError && <p className="device-tool-help" role="status">{deviceError}</p>}{device?.reason && <p className="device-tool-help">{device.reason}</p>}{temporary && <p className="device-tool-note device-update-storage">当前为临时运行目录，断电后不保留更新。</p>}</section>
    {(jobId || job) && <section className="device-tool-panel"><div className="device-tool-header"><div><h2>设备更新任务</h2><p>{job ? (job.state==='ready' && (job.activationRequested || activationAttempt===job.jobId) ? '已请求应用，等待设备状态' : jobLabels[job.state]) : connected ? '正在读取任务' : '连接原设备后可继续查看进度'}</p></div>
      {job?.state==='ready' && <button className="button primary" disabled={busy||!canActivate} onClick={()=>{setError('');setActivating(true);}}>应用运行包</button>}</div>
      {job?.state==='uploading' && <p className="device-tool-help">已发送 {sizes(job.bytesSent)} / {sizes(job.totalBytes)}</p>}
      {job?.message && <p className="device-tool-help">{job.message}</p>}{jobError && <p className="inline-error" role="alert">{jobError}</p>}
      {typeof job?.progress==='number' && Number.isFinite(job.progress) && <progress aria-label="设备更新进度" max={100} value={job.progress}/>}</section>}
    {!workspace ? <p className="device-tool-note">{!desktopRuntime?'通过桌面应用管理本机固件包和更新源。':error?'暂时无法读取固件库。':'正在读取固件库…'}</p> : <>
    <section className="device-tool-panel desk-firmware-source">
      <div className="device-tool-header"><div><h2>云端固件</h2>
        <p>{official?'DSC 官方 · '+channelName(official.channel):workspace.source.url?'自定义 · '+workspace.source.channel:'已关闭'}
          {workspace.source.url && '　'+(beta && !checkedBeta?'需内测授权':cloudState[workspace.cloud.status])}
          {workspace.cloud.checkedAt && (!beta || checkedBeta) && ' · '+formatDate(workspace.cloud.checkedAt)}</p>
      </div><div className="device-tool-actions">
        <button className="button" disabled={busy} onClick={()=>{setError('');setCustom(!!workspace.source.url&&!official);setDraft({...workspace.source});}}><Settings2 size={15}/>更新源</button>
        <button className="button primary" disabled={busy||!canCheck} onClick={()=>void checkCloud()}><RefreshCw size={15}/>检查更新</button>
      </div></div>
      {official && !workspace.updateId && <p className="device-tool-help">连接已配对的屏幕后，可检查这台设备的更新。</p>}
      {beta && workspace.updateId && <div className="device-tool-row"><div>
        <strong>内测授权</strong><small>更新编号　<code>{workspace.updateId}</code></small>
      </div><div className="device-tool-actions">
        <input type="password" aria-label="内测授权码" placeholder="粘贴授权码，仅本次使用" spellCheck={false} autoComplete="off" disabled={busy}
          value={betaCode} onChange={e=>{setBetaCode(e.target.value);setCheckedBeta(false);}} onKeyDown={e=>{if(e.key==='Enter' && canCheck && !busy)void checkCloud();}}/>
        {betaCode && <button type="button" disabled={busy} className="text-button" onClick={resetCode}>清除</button>}
      </div></div>}
      {workspace.cloud.warning && workspace.cloud.status!=='unconfigured' && (!beta || betaCode) && <p role="status" className="device-tool-note">{workspace.cloud.warning}</p>}
      {!!signed.length&&<div className="desk-tabs" role="group" aria-label="可用固件">
        <button aria-pressed={!rollbackOnly} onClick={()=>setRollbackOnly(false)}>版本与更新日志</button>
        <button aria-pressed={rollbackOnly} onClick={()=>setRollbackOnly(true)}>版本回退</button>
      </div>}
      {workspace.source.url && workspace.cloud.status==='verified' && (!beta || checkedBeta) && (!versions.length?
        <p className="device-tool-note">{rollbackOnly&&signed.length?'未发布适用的回退包。更新失败时仍会执行设备端自动回退。':official?'这台屏幕暂无已发布的'+channelName(official.channel)+'固件。':'当前目录暂无发布版本。'}</p>:
        versions.map(r=><div key={r.id} className="device-tool-row"><div><strong>{r.rollback?`回退到 ${r.version}`:r.version}</strong><small>{modeNames[r.payloadMode]} · {sizes(r.archiveBytes)}</small>
          {r.releaseNotes&&<p className="device-tool-help" style={{whiteSpace:'pre-wrap',overflowWrap:'anywhere'}}>{r.releaseNotes}</p>}</div>
          {installed===r.version?<span className="tag">当前版本</span>:r.rollback&&(!installed||r.baseVersion!==installed)?<span className="tag">仅适用于 {r.baseVersion}</span>:r.kind!=='device-runtime'||r.payloadMode!=='delta'||r.archiveBytes>8388608?<span className="tag">请使用离线安装包</span>:
          <div className="device-tool-actions">{r.baseVersion&&<small>需要 {r.baseVersion}</small>}
          <button type="button" className="button" disabled={busy||!canCheck||!workspace.cloud.catalogueSha256} onClick={()=>void run(async()=>{
            setDownloading(r.id);
            try{
              const pkg=await command<FirmwarePackage>('download_firmware',{releaseId:r.id,catalogueSha256:workspace.cloud.catalogueSha256,betaCode:beta?betaCode.trim():null});
              await load(); setDetail(pkg);
            }catch(e){setCheckedBeta(false);await load().catch(()=>undefined);throw e;}
            finally{setDownloading(null);}
          })}><Download size={15}/>{downloading===r.id?'下载并校验中…':r.rollback?'检查回退包':'下载并验证'}</button></div>}</div>))}
    </section>
    <section className="device-tool-panel"><div className="device-tool-header"><div><h2>本机固件库</h2><p>从磁盘选择固件，核对型号、版本和清单后导入。</p></div><button className="button primary" disabled={busy} onClick={()=>{setArchive('');setManifest('');setVerification({phase:'idle'});setError('');setImporting(true);}}><FileUp size={15}/>导入固件包</button></div>
      {workspace.packages.length ? workspace.packages.map(p=><div className="device-tool-row" key={p.id}><div><strong>{p.version || p.archiveName}</strong><small>{summarize(p)}</small></div><div className="device-tool-actions"><button className="button" disabled={busy} onClick={()=>{setError('');setDetail(p);}}>查看详情</button><button className="text-button" disabled={busy} onClick={()=>void run(()=>exportPackage(p))}>导出</button></div></div>) : <p className="device-tool-note">本机固件库为空。</p>}</section></>}
    {activating && job && <Modal title="应用已传输的运行包？" subtitle={app.device.name} onClose={()=>{if(!busy)setActivating(false);}}><div className="form-body"><p>设备将切换运行时。应用期间终端和卡片画面可能暂时中断。</p>{dialogError}<div className="modal-actions"><button className="button" disabled={busy} onClick={()=>setActivating(false)}>取消</button><button className="button primary" disabled={busy || !canActivate} onClick={()=>void run(async()=>{
      if(!canActivate)return;
      setActivationAttempt(job.jobId);setActivating(false);
      const next=await command<Job>('activate_device_firmware',{jobId:job.jobId});track(next);
    })}>确认应用</button></div></div></Modal>}
    {draft && workspace && <Modal title="固件更新源" onClose={()=>{if(!busy)setDraft(null);}}><form className="form-body" onSubmit={e=>{e.preventDefault();void run(async()=>{
      const config={url:draft.url?.trim()||null,publicKeyHex:draft.publicKeyHex?.trim()||null,channel:draft.channel.trim()};
      const id=++requestId.current;
      const saved=await command<FirmwareWorkspace>('save_firmware_source',{config});
      if(id===requestId.current){setWorkspace(saved);setDraft(null);resetCode();}
    });}}>
      <div className="segmented" role="group" aria-label="固件更新源">
        {['DSC 官方','自定义','关闭'].map((name,i)=>{
          const active=custom?i===1:draftOfficial?i===0:i===2;
          return <button type="button" key={name} aria-pressed={active} className={active?'selected':''} disabled={busy} onClick={()=>{
            if(active)return;
            setCustom(i===1);setDraft(i===0?official||workspace.officialSources[0]:i===1 && !official?workspace.source:disabledSource);
          }}>{name}</button>;
        })}
      </div>
      {!custom && draftOfficial && <>
        <div className="settings-form-row"><span className="control-label">版本渠道</span><div className="segmented" role="group" aria-label="版本渠道">
          {workspace.officialSources.filter(s=>hostOf(s)===hostOf(draftOfficial)).map(s=><button type="button" key={s.channel} className={s.channel===draft.channel?'selected':''} aria-pressed={s.channel===draft.channel} onClick={()=>setDraft(s)}>{channelName(s.channel)}</button>)}
        </div></div>
        <fieldset className="firmware-routes"><legend>下载地址</legend>
          {workspace.officialSources.filter(s=>s.channel===draft.channel).map(s=><label key={s.url}>
            <input type="radio" name="firmware-host" checked={s.url===draft.url} onChange={()=>setDraft(s)}/>{hostOf(s)}
          </label>)}
        </fieldset>
        <p className="device-tool-help">{draft.channel==='beta'?'保存后，在固件页输入这台屏幕的内测授权码。':'检查更新时仅发送更新编号。下载后可手动安装。'}</p>
      </>}
      {custom && <>
        <label className="field-label">目录地址<input type="url" required pattern="https://.+" value={draft.url || ''} placeholder="https://…" onChange={e=>setDraft({...draft,url:e.target.value})}/></label>
        <label className="field-label">签名公钥<input value={draft.publicKeyHex || ''} pattern="[0-9a-fA-F]{64}" required spellCheck={false} placeholder="64 个十六进制字符" onChange={e=>setDraft({...draft,publicKeyHex:e.target.value})}/></label>
        <label className="field-label">更新渠道<input required value={draft.channel} onChange={e=>setDraft({...draft,channel:e.target.value})}/></label>
      </>}
      {!custom && !draft.url && <p className="device-tool-help">关闭后仍可从本机导入固件包。</p>}
      {dialogError}<div className="modal-actions"><button className="button" type="button" disabled={busy} onClick={()=>setDraft(null)}>取消</button><button className="button primary" disabled={busy}>保存</button></div></form></Modal>}
    {importing && <Modal title="导入本机固件包" onClose={()=>{if(!busy)setImporting(false);}}><div className="form-body device-import">
      <div className="device-tool-row"><div><strong>固件文件</strong><small>{archive||'选择归档包或系统镜像'}</small></div><button className="button" disabled={busy} onClick={()=>void run(()=>selectFile('archive'))}>选择文件</button></div>
      <div className="device-tool-row"><div><strong>固件清单</strong><small>{manifest||'使用随包清单或选择 JSON 文件'}</small></div><button className="button" disabled={busy} onClick={()=>void run(()=>selectFile('manifest'))}>选择清单</button></div>
      {verification.phase==='checking' && <div className="firmware-digest" role="status"><strong>正在计算并比对 SHA-256…</strong><progress aria-label="正在校验固件文件"/></div>}
      {inspection && <section className="firmware-digest" aria-label="文件校验结果"><div><Check size={15}/><strong>SHA-256 与清单匹配</strong></div>
        <code>{inspection.pkg.id}</code><small>{summarize(inspection.pkg)}</small>
        {inspection.pkg.warnings.map((v,i)=><small key={i}>{v}</small>)}</section>}
      {(verification.phase==='mismatch'||verification.phase==='invalid') && <div className="firmware-digest failed" role="alert"><strong>{verification.phase==='mismatch'?'SHA-256 与清单不匹配':'检查未完成'}</strong>
        {verification.digests?<dl><dt>实测</dt><dd><code>{verification.digests.actual}</code></dd><dt>清单</dt><dd><code>{verification.digests.expected}</code></dd></dl>:<small>{verification.message}</small>}</div>}
      {dialogError}<div className="modal-actions"><button className="button" disabled={busy} onClick={()=>setImporting(false)}>取消</button>
        <button className="button primary" disabled={busy||!inspection} onClick={()=>void run(importPackage)}><Download size={15}/>导入本机库</button></div>
    </div></Modal>}
    {detail && <Modal title={selectedRelease?.rollback?`回退至 ${detail.version}`:detail.version || detail.archiveName} subtitle={summarize(detail)} onClose={()=>{if(!busy)setDetail(null);}}><div className="form-body">
      {selectedRelease?.releaseNotes&&<p className="device-tool-help" style={{whiteSpace:'pre-wrap',overflowWrap:'anywhere'}}>{selectedRelease.releaseNotes}</p>}
      {detail.installMode==='staged-runtime'&&<><strong>升级前检查</strong>
        {eligibility?.id===detail.id&&<dl className="device-tool-data">
          <div><dt>设备型号</dt><dd>{eligibility.caps.model||'未识别'}</dd></div>
          <div><dt>版本变化</dt><dd>{eligibility.caps.installedVersion||'未知'} → {detail.version}</dd></div>
          <div><dt>失败自动回退</dt><dd>{eligibility.caps.rollbackSupported?'支持':'不可用'}</dd></div>
          <div><dt>文件校验</dt><dd>{detail.integrity==='verified'?'已通过':'未验证'}</dd></div>
        </dl>}</>}
      <dl className="device-tool-data">{[['来源',detail.authenticity==='signed-catalog'?'签名目录':'本机导入'],['核心封装',detail.encryptedCore?'DSCENC01 · 设备端验签解密':'未识别加密核心'],['归档文件',detail.archiveName],['SHA-256',detail.id],['基础版本',detail.baseVersion||'—'],['解包大小',sizes(detail.unpackedBytes)],['文件数量',detail.fileCount],['导入时间',formatDate(detail.importedAt)],['可用方式',detail.installMode==='export-only'?'仅导出':'设备运行时更新包']].map(([k,v])=><div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      {eligibility?.id===detail.id && eligibility.caps.requiredBytes!=null && <p className="device-tool-help">所需空间 {sizes(eligibility.caps.requiredBytes)} · 当前可用 {sizes(eligibility.caps.availableBytes)}</p>}
      {temporary && detail.installMode==='staged-runtime' && <p className="device-tool-note">当前为临时运行目录，断电后不保留更新。</p>}
      {detail.warnings.map((v,i)=><p key={i} className="device-tool-note">{v}</p>)}{stageReason(detail) && <p className="device-tool-help">{stageReason(detail)}</p>}{dialogError}
      <div className="modal-actions"><button className="button" disabled={busy} onClick={()=>void run(()=>exportPackage(detail))}>导出固件包</button>{detail.installMode==='staged-runtime' && <button className="button primary" disabled={busy || !!stageReason(detail)} onClick={()=>void run(async()=>{
        const next=await command<Job>('stage_device_firmware',{packageId:detail.id});track(next);setDetail(null);
      })}>传输到设备</button>}<button className="button" disabled={busy} onClick={()=>setDetail(null)}>完成</button></div></div></Modal>}
  </div>;
}
