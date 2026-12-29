import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, Monitor, Plug, RefreshCw, ScanLine, Unplug, Wifi, Cable, KeyRound, Radio, Network, LoaderCircle } from 'lucide-react';
import { canSendDesktop, command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { errorText, Modal, Toggle } from '../ui';

type Candidate = { id: string; name: string; address: string; paired: boolean };
type KnownDevice = Omit<Candidate,'paired'> & { connected: boolean; lastSeenAt?: string | null };
type ConnectionWorkspace = { known: KnownDevice[]; autoReconnect: boolean; discoveryEnabled: boolean };
type Challenge = { challengeId: string; expiresAt?: string };
type Step = { target: Pick<Candidate,'name'|'address'> & {direct?:boolean; id?:string}; challenge: Challenge; deadline: number };

const deadlines = new Map<string, number>();
function deadlineFor({challengeId: id, expiresAt}: Challenge, receivedAt: number) {
  // The board can reuse a challenge, or have no wall clock until it joins Wi-Fi.
  const ttl = expiresAt ? Date.parse(expiresAt) - Date.now() : NaN;
  const proposed = receivedAt + (ttl > 0 && ttl <= 120_000 ? ttl : 120_000);
  const deadline = Math.min(deadlines.get(id) ?? proposed, proposed);
  deadlines.set(id, deadline);
  if (deadlines.size > 32) deadlines.delete(deadlines.keys().next().value!);
  return deadline;
}

export default function DeviceConnect({onClose,direct=false}: {onClose: () => void; direct?:boolean}) {
  const { app, update, notify } = useDesk();
  const nativeDevice = desktopRuntime && !app.demoMode;
  const [nearby, setNearby] = useState<Candidate[]>([]);
  const [workspace, setWorkspace] = useState<ConnectionWorkspace | null>(null);
  const saved = workspace?.known || [];
  const [searching, setSearching] = useState(false);
  const [changing, setChanging] = useState(direct || !app.device.connected);
  const [useDirect, setUseDirect] = useState(direct);
  const [retryTarget, setRetryTarget] = useState<Candidate | null>(null);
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
  const pinInput = useRef<HTMLInputElement>(null);
  const canEnterCode = !!step && !busy && remaining > 0;
  useEffect(() => {
    if (!canEnterCode) return;
    pinInput.current?.focus();
    pinInput.current?.select();
  }, [canEnterCode, step?.challenge.challengeId]);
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
  useEffect(() => { if (nativeDevice && changing && !useDirect && workspace?.discoveryEnabled) void scan(); }, [nativeDevice, changing, useDirect, workspace?.discoveryEnabled]);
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
  const requestCode = async (target: Step['target']) => {
    const challenge = await command<Challenge>('request_device_pairing', {address:target.address,direct:target.direct??false,expectedId:target.direct?target.id:undefined});
    const receivedAt = performance.now();
    if (step?.challenge.challengeId !== challenge.challengeId) setCode('');
    setTime(receivedAt);
    setStep({ target, challenge, deadline: deadlineFor(challenge, receivedAt) });
  };
  const pair = (target: Step['target']) => void run(() => requestCode(target));
  const checkDirect = () => void run(async () => {
    setRetryTarget(null);
    const target = await command<Candidate>('inspect_direct_device');
    if (!target.paired) return requestCode({...target, direct:true});
    const linked = await update('reconnect_device', {id:target.id, direct:true});
    if (linked?.device.connected && linked.device.id === target.id) {
      notify('已通过 P2P 直连。','success');
      onClose();
    } else {
      setRetryTarget(target);
      setError('未能恢复配对。可重新检测，或改用屏幕上的六位码。');
    }
  });
  const switchPath = (value:boolean) => {
    if (busy || value === useDirect) return;
    generation.current++;
    setSearching(false); setScanError(''); setError(''); setRetryTarget(null);
    setUseDirect(value);
  };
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
  return <Modal title={step ? '输入配对码' : '设备连接'} className="device-link-modal" subtitle={step ? step.target.name + ' · ' + (step.target.direct ? 'P2P 直连' : step.target.address) : undefined} onClose={() => { if(!busy)onClose(); }}>
    <div className="form-body device-connect">
      {!nativeDevice ? <p className="device-tool-note">{desktopRuntime ? '退出演示模式后，可发现和配对真实设备。' : '设备发现与配对需要桌面应用。'}</p> : step ? <form className="device-pair" onSubmit={e => {e.preventDefault(); if (performance.now() < step.deadline && /^\d{6}$/.test(code)) void run(() => complete('pair_device',{address:step.target.address,challengeId:step.challenge.challengeId,code}));}}>
        <label className="field-label">实体屏上的六位配对码<input className="device-code" aria-label="六位配对码" ref={pinInput} inputMode="numeric" autoComplete="one-time-code" maxLength={6} pattern="[0-9]{6}" required value={code}
          disabled={!canEnterCode} onChange={e=>setCode(e.target.value.replace(/\D/g,'').slice(0,6))}/></label>
        {remaining > 0 ? <small>配对码剩余 {Math.floor(remaining/60)} 分 {String(remaining%60).padStart(2,'0')} 秒有效</small> :
          <small role="status">配对码已过期，请重新获取。</small>}
        <div className="modal-actions"><button className="text-button" type="button" disabled={busy} onClick={()=>{setStep(null);setError('');setCode('');}}><ArrowLeft size={14}/>返回选择</button>
          {remaining===0 ? <button className="button primary" type="button" disabled={busy} onClick={()=>pair(step.target)}>重新获取配对码</button> :
            <button className="button primary" disabled={busy || code.length!==6}>{busy?'正在配对…':'配对并连接'}</button>}</div>
      </form> : <>
        {app.device.connected && !changing && <section><div className="device-connect-head"><h3>当前连接</h3><span className="tag">已连接</span></div>
          <div className="device-scan-row"><Monitor size={18}/><div><strong>{app.device.name}</strong><small>{app.device.address}</small></div><button className="text-button" disabled={busy}
            onClick={()=>void run(async()=>{if(await update('disconnect_device',{},'已断开设备连接。'))onClose();})}><Unplug size={14}/>断开</button></div>
          <button className="button" disabled={busy} onClick={()=>setChanging(true)}><ScanLine size={15}/>查找其他设备</button>
        </section>}
        {changing && <>
          <div className="device-paths" role="group" aria-label="连接方式">
            <button type="button" disabled={busy} aria-pressed={!useDirect} onClick={()=>switchPath(false)}><Network size={16}/>局域网</button>
            <button type="button" disabled={busy} aria-pressed={useDirect} onClick={()=>switchPath(true)}><Radio size={16}/>P2P 直连</button>
          </div>
          {useDirect ? <section className="device-direct-guide" aria-label="直连步骤" aria-busy={busy}>
            <ol>
              <li><Monitor/><div><strong>在桌面屏开启直连</strong><p>打开「无线网络 → P2P 直连」，停留在该页。</p></div></li>
              <li><Wifi/><div><strong>电脑加入 DIRECT 网络</strong><p>输入屏上的网络密码。提示无互联网时，选择保持连接。</p></div></li>
              <li><KeyRound/><div><strong>回到这里连接</strong><p>首次连接输入屏上的六位码。再次连接可使用已保存的配对。</p></div></li>
            </ol>
            {canSendDesktop && <div className="device-path-note"><Cable size={16}/>首次设置无线副屏，需要用 USB 数据线连接一次。</div>}
            <button type="button" className="button primary" disabled={busy} onClick={checkDirect}>
              {busy?<LoaderCircle className="spin" size={16}/>:<Radio size={16}/>}
              {busy?'正在检测…':error?'重新检测':'检测并连接'}
            </button>
            {retryTarget && <button type="button" className="text-button" disabled={busy} onClick={()=>pair({...retryTarget,direct:true})}>使用新的配对码</button>}
          </section> : <div className="device-lan-list">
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
          </div>}
        </>}
        {workspace && (!changing || !useDirect) && <details><summary>连接偏好</summary><div className="device-advanced">
          <div className="device-tool-row"><div><strong>局域网设备发现</strong><small>查找同一网络中的 DSC 屏幕。</small></div><Toggle label="局域网设备发现" disabled={busy} checked={workspace.discoveryEnabled} onChange={value=>preference('discoveryEnabled',value)}/></div>
          <div className="device-tool-row"><div><strong>自动重连已配对设备</strong><small>仅重连上次选择的屏幕。手动断开后暂停重连。</small></div><Toggle label="自动重连已配对设备" disabled={busy} checked={workspace.autoReconnect} onChange={value=>preference('autoReconnect',value)}/></div>
        </div></details>}
      </>}
      {error && <p role="alert" className="inline-error">{error}</p>}
    </div></Modal>;
}
