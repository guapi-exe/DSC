import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, Monitor, Plug, RefreshCw, ScanLine, Unplug } from 'lucide-react';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { errorText, Modal, Toggle } from '../ui';

type Candidate = { id: string; name: string; address: string; paired: boolean };
type KnownDevice = Omit<Candidate,'paired'> & { connected: boolean; lastSeenAt?: string | null };
type ConnectionWorkspace = { known: KnownDevice[]; autoReconnect: boolean; discoveryEnabled: boolean };
type Challenge = { challengeId: string };
type Step = { target: Pick<Candidate,'name'|'address'>; challenge: Challenge; deadline: number };

const deadlines = new Map<string, number>();
function deadlineFor(id: string, receivedAt: number) {
  const previous = deadlines.get(id);
  if (previous !== undefined) return previous;
  const deadline = receivedAt + 120_000;
  deadlines.set(id, deadline);
  if (deadlines.size > 32) deadlines.delete(deadlines.keys().next().value!);
  return deadline;
}

export default function DeviceConnect({onClose}: {onClose: () => void}) {
  const { app, update, notify } = useDesk();
  const nativeDevice = desktopRuntime && !app.demoMode;
  const [nearby, setNearby] = useState<Candidate[]>([]);
  const [workspace, setWorkspace] = useState<ConnectionWorkspace | null>(null);
  const saved = workspace?.known || [];
  const [searching, setSearching] = useState(false);
  const [changing, setChanging] = useState(!app.device.connected);
  const [step, setStep] = useState<Step | null>(null);
  const [address, setAddress] = useState(app.device.address || '');
  const [token, setToken] = useState('');
  const [code, setCode] = useState('');
  const [time, setTime] = useState(() => performance.now());
  const remaining = step ? Math.max(0, Math.ceil((step.deadline - time) / 1000)) : 0;
  useEffect(() => {
    if (!step) return;
    let timer = 0;
    const tick = () => {
      const now = performance.now();
      setTime(now);
      if (now < step.deadline) timer = window.setTimeout(tick, Math.min(1000, step.deadline - now));
    };
    tick();
    return () => window.clearTimeout(timer);
  }, [step]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [scanError, setScanError] = useState('');
  const [knownError, setKnownError] = useState('');
  const generation = useRef(0);
  const live = useRef(true);
  const lock = useRef(false);
  const scan = async () => {
    const key = ++generation.current;
    setSearching(true); setScanError('');
    try {
      const results = await command<Candidate[]>('discover_devices');
      if (live.current && generation.current === key) setNearby(results);
    } catch(e) { if (live.current && generation.current === key) setScanError(errorText(e)); }
    finally { if (live.current && generation.current === key) setSearching(false); }
  };
  useEffect(() => {
    live.current = true;
    if (nativeDevice) {
      command<ConnectionWorkspace>('get_connection_workspace').then(w => { if (live.current) setWorkspace(w); })
        .catch(e => { if (live.current) setKnownError(errorText(e)); });
    }
    return () => { live.current = false; generation.current++; };
  }, [nativeDevice]);
  useEffect(() => { if (nativeDevice && changing && workspace?.discoveryEnabled) void scan(); }, [nativeDevice, changing, workspace?.discoveryEnabled]);
  const run = async (work: () => Promise<void>) => {
    if (lock.current) return;
    lock.current = true; setBusy(true); setError('');
    try { await work(); } catch(e) { if (live.current) setError(errorText(e)); }
    finally { lock.current = false; if(live.current)setBusy(false); }
  };
  const complete = async (name: string, args: Record<string,unknown>) => {
    const connected = await update(name, args);
    if (connected?.device.connected) { notify('设备已连接。','success'); onClose(); }
    else setError('连接未完成，可核对地址或屏幕上的配对码后重试。');
  };
  const pair = (target: Step['target']) => void run(async () => {
    const challenge = await command<Challenge>('request_device_pairing', {address:target.address});
    const receivedAt = performance.now();
    if (step?.challenge.challengeId !== challenge.challengeId) setCode('');
    setTime(receivedAt);
    setStep({ target, challenge, deadline: deadlineFor(challenge.challengeId, receivedAt) });
  });
  const preference = (field: 'autoReconnect'|'discoveryEnabled', value: boolean) => void run(async () => {
    if (!workspace) return;
    const preferences = {autoReconnect:workspace.autoReconnect,discoveryEnabled:workspace.discoveryEnabled,[field]:value};
    const next = await command<ConnectionWorkspace>('save_connection_preferences',preferences);
    setWorkspace(next);
    if (field === 'discoveryEnabled' && !value) { generation.current++; setSearching(false); setNearby([]); }
  });
  const known = new Map(saved.map(d => [d.id, d]));
  const candidates = nearby.map(d => ({...d, paired:d.paired || known.has(d.id)}));
  const row = (device: Candidate, seen: boolean) => <div className="device-scan-row" key={device.id || device.address}>
    <Monitor size={18}/><div><strong>{device.name || 'DSC 设备'}</strong><small>{device.address}{device.paired && ' · 已配对'}</small></div>
    {app.device.connected && app.device.id===device.id ? <span className="tag">当前设备</span> :
      <button className="button" type="button" disabled={busy} onClick={() => device.paired ? void run(() => complete('reconnect_device',{id:device.id})) : pair(device)}>{device.paired ? (seen ? '连接' : '重新连接') : '配对'}</button>}
  </div>;
  return <Modal title={step ? '输入配对码' : '设备连接'} subtitle={step ? step.target.name + ' · ' + step.target.address : '让电脑和实体屏加入同一局域网。'} onClose={() => { if(!busy)onClose(); }}>
    <div className="form-body device-connect">
      {!nativeDevice ? <p className="device-tool-note">{desktopRuntime ? '退出演示模式后，可发现和配对真实设备。' : '设备发现与配对需要桌面应用。'}</p> : step ? <form className="device-pair" onSubmit={e => {e.preventDefault(); if (performance.now() < step.deadline && /^\d{6}$/.test(code)) void run(() => complete('pair_device',{address:step.target.address,challengeId:step.challenge.challengeId,code}));}}>
        <label className="field-label">实体屏上的六位配对码<input className="device-code" aria-label="六位配对码" autoFocus inputMode="numeric" autoComplete="one-time-code" maxLength={6} pattern="[0-9]{6}" required value={code}
          disabled={busy || remaining===0} onChange={e=>setCode(e.target.value.replace(/\D/g,'').slice(0,6))}/></label>
        {remaining > 0 ? <small>配对码剩余 {Math.floor(remaining/60)} 分 {String(remaining%60).padStart(2,'0')} 秒有效</small> :
          <small role="status">配对码已过期，请重新获取。</small>}
        <div className="modal-actions"><button className="text-button" type="button" disabled={busy} onClick={()=>{setStep(null);setError('');setCode('');}}><ArrowLeft size={14}/>返回选择</button>
          <button className="button" type="button" disabled={busy} onClick={()=>pair(step.target)}>重新获取</button><button className="button primary" disabled={busy || remaining===0 || code.length!==6}>配对并连接</button></div>
      </form> : <>
        {app.device.connected && <section><div className="device-connect-head"><h3>当前连接</h3><span className="tag">已连接</span></div>
          <div className="device-scan-row"><Monitor size={18}/><div><strong>{app.device.name}</strong><small>{app.device.address}</small></div><button className="text-button" disabled={busy}
            onClick={()=>void run(async()=>{if(await update('disconnect_device',{},'已断开设备连接。'))onClose();})}><Unplug size={14}/>断开</button></div>
          {!changing && <button className="button" disabled={busy} onClick={()=>setChanging(true)}><ScanLine size={15}/>查找其他设备</button>}
        </section>}
        {changing && <>
          <section><div className="device-connect-head"><h3>附近设备</h3><button className="text-button" disabled={busy||searching||workspace?.discoveryEnabled===false} onClick={()=>void scan()}><RefreshCw size={14} className={searching?'spin':''}/>{searching?'扫描中':'重新扫描'}</button></div>
            <div className="device-scan-list">{candidates.map(d=>row(d,true))}</div>
            {workspace?.discoveryEnabled && !searching && !candidates.length && !scanError && <p className="device-tool-note">未发现设备。确认实体屏已联网，或使用下方手动地址。</p>}
            {!workspace && !knownError && !searching && <small role="status">正在读取连接设置…</small>}
            {workspace?.discoveryEnabled===false && <p className="device-tool-note">局域网发现已关闭。可使用已配对设备或手动地址。</p>}
            {scanError && <p className="inline-error" role="alert">{scanError}</p>}
          </section>
          {saved.some(s=>!candidates.some(d=>d.id===s.id)) && <section><h3>已配对设备</h3><div className="device-scan-list">{saved.filter(s=>!candidates.some(d=>d.id===s.id)).map(s=>row({...s,paired:true},false))}</div></section>}
          {knownError && <small role="status">读取已配对设备失败 · {knownError}</small>}
          <details><summary>手动输入地址</summary><div className="device-advanced">
            <label className="field-label">设备地址<input autoComplete="off" value={address} onChange={e=>setAddress(e.target.value)} placeholder="192.168.1.128:17832"/></label>
            <button type="button" className="button" disabled={busy || !address.trim()} onClick={()=>pair({name:'DSC 设备',address:address.trim()})}>向此设备请求配对码</button>
            <details><summary>使用已有令牌</summary><form className="device-advanced" onSubmit={e=>{e.preventDefault();void run(()=>complete('connect_device',{address:address.trim(),token}));}}>
              <label className="field-label">连接令牌<input type="password" autoComplete="off" value={token} onChange={e=>setToken(e.target.value)}/></label>
              <button className="button" disabled={busy || !address.trim()}><Plug size={14}/>使用令牌连接</button>
            </form></details>
          </div></details>
        </>}
        {workspace && <details><summary>连接偏好</summary><div className="device-advanced">
          <div className="device-tool-row"><div><strong>局域网设备发现</strong><small>查找同一网络中的 DSC 屏幕。</small></div><Toggle label="局域网设备发现" disabled={busy} checked={workspace.discoveryEnabled} onChange={value=>preference('discoveryEnabled',value)}/></div>
          <div className="device-tool-row"><div><strong>自动重连已配对设备</strong><small>已配对的屏幕可用时恢复连接。</small></div><Toggle label="自动重连已配对设备" disabled={busy} checked={workspace.autoReconnect} onChange={value=>preference('autoReconnect',value)}/></div>
        </div></details>}
      </>}
      {error && <p role="alert" className="inline-error">{error}</p>}
    </div></Modal>;
}
