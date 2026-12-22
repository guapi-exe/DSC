import { WeatherCity } from './WeatherCity';
import { isDeviceZone } from './zones';
import { useDesktopUpdate } from './desktopUpdate';
import { Printer3D } from './Printer3D';
import { useWindowVisible } from './visibility';
import { lazy, Suspense, useCallback, useMemo, useEffect, useRef, useState } from 'react';
import { StickyNote, Activity, Timer, Blocks, BookOpen, ChartColumn, ChartNoAxesCombined, Check, ChevronRight, CircleHelp, Clock3, Code2, FolderOpen, Grid2X2, Info, LayoutDashboard, LoaderCircle, Monitor, MonitorSmartphone, Network, CircuitBoard, Terminal, Workflow, PanelLeftClose, PanelLeftOpen, Plug, RefreshCw, Settings, Settings2, ShieldCheck, X } from 'lucide-react';
import { chooseExportPath, chooseFile, command, desktopRuntime, canSendDesktop } from './bridge';
import { BoardView, extensionPage, RegistryContext, useRegistry } from './extensions';
import { ThemeChoice } from './appearance';
import {changedSettings,draftSettings} from './deviceDraft';
import type {DeviceSettingsPatch} from './deviceDraft';
import { DeskContext } from './context';
import type { Page, OrientationPatch, PanelOrientation } from './context';
import type { AppState, DeviceSettings, InstalledCard } from './types';
import { CardIcon, errorText, Modal, Toggle } from './ui';
const Overview = lazy(() => import('./pages/Overview'));
const CardLibrary = lazy(() => import('./pages/CardLibrary'));
const DataPage = lazy(() => import('./pages/DataPage'));
const SettingsPage = lazy(() => import('./pages/SettingsPage'));
const Workshop = lazy(() => import('./pages/Workshop'));
const PrintersPage = lazy(() => import('./pages/PrintersPage'));
const ClockPage = lazy(() => import('./pages/ClockPage'));
const NotesPage = lazy(() => import('./pages/NotesPage'));
const DeviceStatusPage = lazy(() => import('./pages/DeviceStatusPage'));
const ScreensaverPage = lazy(() => import('./pages/ScreensaverPage'));

const DashboardPage = lazy(() => import('./pages/DashboardPage'));
const UsagePage = lazy(() => import('./pages/UsagePage'));
const ApplicationPage = lazy(() => import('./pages/ApplicationPage'));

const DeviceConsole = lazy(() => import('./pages/DeviceConsole'));
const DeviceFirmware = lazy(() => import('./pages/DeviceFirmware'));
const AiIntegration = lazy(() => import('./pages/AiIntegration'));
import DeviceConnect from './pages/DeviceConnect';
import './device-tools.css';
const Extensions = lazy(() => import('./pages/Extensions'));
const StreamingPage = lazy(() => import('./pages/StreamingPage'));
const pages: Array<{ id: Page; label: string; icon: typeof Monitor; sub: string }> = [
  { id: 'console', label: '设备终端', icon: Terminal, sub: '当前设备的 tmux 终端。' },
  { id: 'firmware', label: '固件管理', icon: CircuitBoard, sub: '查看当前版本，管理设备更新。' },
  { id: 'ai-integration', label: 'MCP 与 Skill', icon: Workflow, sub: '配置 AI 客户端访问 DSC 的工具与使用说明。' },
  { id:'streaming',label:'副屏',icon:MonitorSmartphone,sub:'将扩展桌面显示到设备上。' },
  { id: 'extensions', label: '扩展中心', icon: Blocks, sub: '管理本机页面与设备卡片扩展。' },
  { id: 'overview', label: '我的屏幕', icon: LayoutDashboard, sub: '查看屏幕、运行状态和当前配置。' },
  { id: 'cards', label: '卡片管理', icon: Grid2X2, sub: '启用、排序和配置设备上的卡片。' },
  { id: 'printers', label: '打印机', icon: Printer3D, sub: '管理局域网打印机，查看状态与打印任务。' },
  { id: 'device-status', label: '设备状态', icon: Activity, sub: '查看设备负载、连接状态与硬件信息。' },
  { id:'notes',label:'桌面便签',icon:StickyNote,sub:'记录想法、管理待办，保存在设备上。' },
  { id: 'clock', label: '时钟', icon: Timer, sub: '查看设备时间，使用计时器、秒表与闹钟。' },
  { id: 'screensaver', label: '屏保与唤醒', icon: Clock3, sub: '设置亮屏时段、闲置时间与唤醒方式。' },
  { id: 'dashboard', label: '分析看板', icon: ChartNoAxesCombined, sub: '在本机按来源、模型和时间分析用量，自定义组件与布局。' },
  { id: 'usage', label: 'AI 用量', icon: ChartColumn, sub: '查看输入、输出与缓存构成，以及各工具和模型的使用趋势。' },
  { id: 'application', label: '应用设置', icon: Settings, sub: '管理软件更新、启动方式与后台采集。' },
  { id: 'data', label: '数据接入', icon: Network, sub: '管理 AI 用量来源与兼容数据导入。' },
  { id: 'workshop', label: '卡片编辑器', icon: Code2, sub: '编辑卡片配置与 Lua 源码。' },
  { id: 'settings', label: '设备设置', icon: Settings2, sub: '配置显示方向、卡片布局和设备交互。' },
];

// The rail is task-oriented. All original routes remain addressable.
const sections: {label:string; tabs:Page[]; icon:typeof Monitor}[] = [
 {label:'我的屏幕',tabs:['overview'],icon:Monitor},
 {label:'卡片',tabs:['cards','workshop'],icon:Grid2X2},
 {label:'副屏',tabs:['streaming'],icon:MonitorSmartphone},
 {label:'AI 用量',tabs:['usage','dashboard','data'],icon:ChartColumn},
 {label:'时钟',tabs:['clock','screensaver'],icon:Clock3},
 {label:'便签',tabs:['notes'],icon:StickyNote},
 {label:'打印机',tabs:['printers'],icon:Printer3D},
 {label:'设备工具',tabs:['device-status','console','firmware'],icon:Terminal},
 {label:'设置',tabs:['settings','application','ai-integration','extensions'],icon:Settings},
];
const views={notes:NotesPage,clock:ClockPage,'device-status':DeviceStatusPage,overview:Overview,cards:CardLibrary,workshop:Workshop,screensaver:ScreensaverPage,console:DeviceConsole,firmware:DeviceFirmware,'ai-integration':AiIntegration,streaming:StreamingPage,dashboard:DashboardPage,usage:UsagePage,data:DataPage,printers:PrintersPage,application:ApplicationPage,settings:SettingsPage,extensions:Extensions};
type Toast = { id: number; message: string; kind: 'success' | 'error' | 'info' };

function mergeState(previous: AppState | null, next: AppState): AppState {
  if (!previous) return next;
  if (JSON.stringify(previous) === JSON.stringify(next)) return previous;
  return { ...next,
    settings: JSON.stringify(previous.settings) === JSON.stringify(next.settings) ? previous.settings : next.settings,
    integrations: JSON.stringify(previous.integrations) === JSON.stringify(next.integrations) ? previous.integrations : next.integrations,
    cards: JSON.stringify(previous.cards) === JSON.stringify(next.cards) ? previous.cards : next.cards,
    data: JSON.stringify(previous.data) === JSON.stringify(next.data) ? previous.data : next.data,
  };
}

export default function App() {
  const visible = useWindowVisible();
  const softwareUpdate = useDesktopUpdate();

  const [app, setApp] = useState<AppState | null>(null);
  const [loadError, setLoadError] = useState('');
  const [page, setPage] = useState<Page>('overview');
  const [compactNav, setCompactNav] = useState(false);
  const extensions=useRegistry(page==='extensions'||page.startsWith('extension:'));
  const dirty = useRef(new Set<symbol>());
  const navigationHolds=useRef(new Set<symbol>());
  const holdNavigation=useCallback(()=>{const key=Symbol();navigationHolds.current.add(key);return ()=>{navigationHolds.current.delete(key);};},[]);
  const [pending,setPending]=useState<null|(()=>void)>(null);
  const registerDirty = useCallback((key:symbol,value:boolean)=>{if(value)dirty.current.add(key);else dirty.current.delete(key);},[]);
  const transition = (go:()=>void) => {if(navigationHolds.current.size){notify('操作正在进行，请稍候。');return;}if(dirty.current.size)setPending(()=>go);else go();};
  const navigate=(target:Page)=>{if(target!==page)transition(()=>{setPage(target);window.scrollTo(0,0);});};
  const [busy, setBusy] = useState(false);
  const [orientation,setOrientation]=useState<PanelOrientation|null>(null);
  const [orientPatch,setOrientPatch]=useState<OrientationPatch>({});
  const [settingsPatch,setSettingsPatch]=useState<DeviceSettingsPatch>({});
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [connectOpen, setConnectOpen] = useState(false);
  const [guideOpen, setGuideOpen] = useState(false);
  const [cardSettings, setCardSettings] = useState<InstalledCard | null>(null);
  const [editor, setEditor] = useState<{ id?: string; revision: number }>({ revision: 0 });
  const mutating = useRef(false);
  const currentState = useRef<AppState | null>(null);
  currentState.current = app;
  const notify = useCallback((message: string, kind: Toast['kind'] = 'info') => {
    const id = Date.now() + Math.random();
    setToasts(old => [...old.slice(-2), { id, message, kind }]);
    window.setTimeout(() => setToasts(old => old.filter(t => t.id !== id)), kind === 'error' ? 9000 : 5000);
  }, []);
  const load = useCallback(async () => {
    setLoadError('');
    try { const next = await command<AppState>('get_app_state'); setApp(previous => mergeState(previous, next)); }
    catch (error) { setLoadError(errorText(error)); }
  }, []);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => {
    if (!desktopRuntime || !visible) return;
    let active = true, polling = false, reported = false;
    const timer = window.setInterval(async () => {
      if (document.hidden || mutating.current || polling) return;
      polling = true;
      try {
        const next = await command<AppState>('get_app_state');
        if (active && !mutating.current) setApp(previous => mergeState(previous, next));
        reported = false;
      } catch (error) {
        if (active && !reported) { notify(`无法读取应用状态：${errorText(error)}`, 'error'); reported = true; }
      } finally { polling = false; }
    }, 5000);
    return () => { active = false; window.clearInterval(timer); };
  }, [notify, visible]);
  const update = useCallback(async (name: string, args: Record<string, unknown>, message?: string) => {
    mutating.current = true;
    setBusy(true);
    try {
      const current = currentState.current;
      if (current && ((name === 'set_card_enabled' && args.enabled === false) || name === 'remove_custom_card')) {
        const card = current.cards.find(item => item.manifest.id === args.id);
        if (card?.enabled && current.cards.filter(item => item.enabled).length <= 1) throw new Error('请至少保留一张启用的卡片。先启用另一张卡片，再停用或删除这张卡片。');
      }
      if (name === 'save_settings') {
        const settings = args.settings as DeviceSettings;
        if (!Number.isInteger(settings.brightness) || settings.brightness < 5 || settings.brightness > 100) throw new Error('屏幕亮度应为 5～100。');
        if (!Number.isInteger(settings.carouselSeconds) || settings.carouselSeconds < 2 || settings.carouselSeconds > 86400) throw new Error('轮播间隔应为 2～86400 秒。');
        if (!Number.isInteger(settings.fpsLimit) || settings.fpsLimit < 1 || settings.fpsLimit > 60) throw new Error('刷新帧率上限应为 1～60 FPS。');
        if (!isDeviceZone(settings.timeZone)) throw new Error('请在设备设置中选择有效的时区。');
      }
      const next = await command<AppState>(name, args);
      currentState.current=next;
      setApp(previous => mergeState(previous, next));
      if (message) notify(message, 'success');
      return next;
    } catch (error) { notify(errorText(error), 'error'); return undefined; }
    finally { mutating.current = false; setBusy(false); }
  }, [notify]);

  const effectiveSettings=useMemo(()=>app?draftSettings(app.settings,settingsPatch):null,[app?.settings,settingsPatch]);
  const draftDevice=useRef('');
  const deviceId=app?.device.id;
  const supportsOrientation=!!(desktopRuntime&&!app?.demoMode&&app?.device.connected&&app.device.capabilities.includes('display.orientation'));
  useEffect(()=>{
    if(!supportsOrientation||!deviceId){setOrientation(null);return;}
    let active=true,inflight=false;
    const read=async()=>{if(inflight||document.hidden)return;inflight=true;try{
      const value=await command<PanelOrientation>('device_orientation',{deviceId});
      if(active)setOrientation(value);
    }catch{if(active)setOrientation(null);}finally{inflight=false;}};
    void read();const timer=page==='settings'||page==='overview'?window.setInterval(read,1800):undefined;
    return()=>{active=false;window.clearInterval(timer);};
  },[supportsOrientation,deviceId,page]);
  useEffect(()=>{
    if(deviceId===undefined)return;
    if(draftDevice.current!==deviceId){draftDevice.current=deviceId;setSettingsPatch({});setOrientPatch({});}
  },[deviceId]);
  useEffect(()=>{
    if(!desktopRuntime||busy||!Object.keys(settingsPatch).length||deviceId===undefined||app?.demoMode)return;
    const submitted=settingsPatch;
    const timer=window.setTimeout(async()=>{
      if(mutating.current||currentState.current?.device.id!==deviceId)return;
      try{
        const next=await command<AppState>('save_device_patch',{deviceId,patch:submitted});
        if(currentState.current?.device.id!==deviceId)return;
        currentState.current=next;
        setApp(previous=>mergeState(previous,next));
        setSettingsPatch(current=>current===submitted?{}:current);
      }catch(error){if(currentState.current?.device.id===deviceId)notify(errorText(error),'error');}
    },350);
    return ()=>window.clearTimeout(timer);
  },[deviceId,app?.demoMode,settingsPatch,notify,busy]);
  if (!app || !effectiveSettings) return <div className="startup"><img className="dsc-logo" alt="" width="48" height="48" src="/favicon.svg"/><h1>DSC</h1><p>{loadError || '正在载入你的桌面工作台…'}</p>{loadError ? <button className="button primary" onClick={() => void load()}><RefreshCw size={16} />重新加载</button> : <LoaderCircle className="spin" size={22} />}</div>;

  const saveSettings = (patch: Partial<DeviceSettings>, message?: string) => desktopRuntime&&!app.demoMode
    ? update('save_device_patch',{deviceId:app.device.id,patch},message)
    : update('save_settings',{settings:{...app.settings,...patch}},message);
  const pendingDeviceSync=!!app.pendingSettings||Object.keys(settingsPatch).length>0||Object.keys(orientPatch).length>0;
  const editOrientation=(patch:OrientationPatch)=>{if(!orientation||mutating.current)return;
    setOrientPatch(old=>{
      const next={...old,...patch};
      if(next.automatic)delete next.locked;
      if(next.automatic===false)delete next.landscapeOnly;
      // Without an explicit angle the device locks its live angle, which can differ from its saved lock.
      const choosingFixed=orientation.automatic&&next.automatic===false;
      for(const key of Object.keys(next) as (keyof OrientationPatch)[]){
        if(key==='locked'&&choosingFixed)continue;
        if(next[key]===orientation[key])delete next[key];
      }
      return next;
    });};
  const editDeviceSettings=(patch:DeviceSettingsPatch)=>{
    if(mutating.current)return;
    setSettingsPatch(old=>changedSettings(app.settings,draftSettings(draftSettings(app.settings,old),patch)));
  };
  const editCard = (card?: InstalledCard) => transition(()=> { setEditor(old => ({ id: card?.manifest.id, revision: old.revision + 1 })); setPage('workshop'); });
  const importCard = async () => {
    try { const path = await chooseFile('card'); if (path) await update('import_card_package', { path }, '卡片包已导入，可在卡片库启用。'); }
    catch (error) { notify(errorText(error), 'error'); }
  };
  const exportCard = async (id: string) => {
    try { const path = await chooseExportPath(id); if (!path) return; await command('export_card_package', { id, path }); notify(`卡片包已导出至 ${path}`, 'success'); }
    catch (error) { notify(errorText(error), 'error'); }
  };
  const sync = async () => {
    if(mutating.current)return;
    if(desktopRuntime&&!app.device.connected){setConnectOpen(true);return;}
    mutating.current=true;
    setBusy(true);
    try {
      const submitted=settingsPatch;
      const result=await command<{ok:boolean;message:string}>('sync_device',{settingsPatch:submitted});
      if(result.ok&&Object.keys(orientPatch).length){const value=await command<PanelOrientation>('device_orientation',{deviceId:app.device.id,patch:orientPatch});setOrientation(value);setOrientPatch({});}
      notify(result.message,result.ok?'success':'error');
      if(result.ok){setSettingsPatch(current=>current===submitted?{}:current);await load();}
    }
    catch (error) { notify(errorText(error), 'error'); }
    finally { mutating.current=false;setBusy(false); }
  };
  const extra=extensions.registry.extensions.flatMap(entry=>{const pkg=extensionPage(entry);return pkg?[{id:(`extension:${pkg.id}` as const),label:pkg.name,icon:LayoutDashboard,sub:pkg.description,board:pkg.page}]:[];});
  const routes=[...pages,...extra];
  const section=sections.find(s=>s.tabs.includes(page));
  const sectionLink=({label,tabs,icon:Icon}:typeof sections[number])=>{
    const update=tabs.includes('application') && softwareUpdate?.version;
    const title=update ? label+' · 发现新版本 '+update : label;
    return <button type="button" className="rail-link" key={tabs[0]} aria-label={label} title={title}
      aria-current={tabs.includes(page)?'page':undefined} onClick={()=>navigate(tabs[0])}>
      <Icon size={19} strokeWidth={1.75}/><span>{label}</span>
      {update&&<i className="update-dot" aria-label="有软件更新"/>}
    </button>;
  };
  const currentPage=routes.find(p=>p.id===page);
  const custom=extra.find(p=>p.id===page);
  const View=views[page as keyof typeof views];
  const heading=currentPage||{label:'扩展页面不可用',icon:LayoutDashboard,sub:'扩展已停用或移除。'};
  return <RegistryContext.Provider value={extensions}><DeskContext.Provider value={{ app, softwareUpdate, busy, update, saveSettings, deviceSettings:effectiveSettings,orientation:orientation?{...orientation,...orientPatch}:null,editOrientation,editDeviceSettings,pendingDeviceSync,syncDevice:sync,notify, navigate, registerDirty, holdNavigation, guardNavigation:transition, configureCard: setCardSettings, editCard, importCard, exportCard, connect: () => setConnectOpen(true) }}>
    <div className={`dsc-shell${compactNav ? ' compact-nav' : ''}`}>
      <aside className="app-rail">
        <div className="rail-head">
          <button type="button" className="rail-home" aria-label="DSC 工作台" title="DSC 工作台" onClick={() => navigate('overview')}>
            <img className="dsc-logo" alt="" width="34" height="34" src="/favicon.svg"/><strong>DSC</strong>
          </button>
          <button type="button" className="icon-button rail-resize" aria-label={compactNav ? '展开导航' : '收起导航'} title={compactNav ? '展开导航' : '收起导航'} onClick={() => setCompactNav(value => !value)}>
            {compactNav ? <PanelLeftOpen size={16}/> : <PanelLeftClose size={16}/>}
          </button>
        </div>
        <nav className="rail-nav" aria-label="主导航">
          <div className="rail-section">{sections.slice(0,canSendDesktop?3:2).map(sectionLink)}</div>
          <div className="rail-section">{sections.slice(3,7).map(sectionLink)}</div>
          {!!extra.length&&<div className="rail-section">{extra.map(r=>sectionLink({label:r.label,icon:r.icon,tabs:[r.id]}))}</div>}
          <div className="rail-section rail-secondary">{sections.slice(7).map(sectionLink)}</div>
        </nav>
        <div className="rail-foot">
          <button className="rail-device" title="管理设备连接" aria-label="管理设备连接" onClick={() => setConnectOpen(true)}>
            <span className="rail-device-icon"><Plug size={17}/><i className={app.device.connected ? 'status-dot connected' : 'status-dot'}/></span>
            <span><strong>{app.device.name || 'DSC 设备'}</strong><small>{app.device.connected ? '已连接' : '未连接'}</small></span><ChevronRight size={14}/>
          </button>
          <div className="rail-utilities"><div className="rail-theme"><ThemeChoice/></div>
            <button className="icon-button" title="使用说明" aria-label="使用说明" onClick={() => setGuideOpen(true)}><CircleHelp size={16}/></button>
          </div>
        </div>
      </aside>
      <div className="main-column">
        <main data-page={page}>
          <header className="page-heading">
            <div className="page-title">{page==='overview'?<><button className="screen-picker" onClick={()=>setConnectOpen(true)} title="切换或管理设备"><strong>{app.device.name||'我的屏幕'}</strong><ChevronRight size={17}/></button><span className="desk-connection" data-online={app.device.connected}>{app.device.connected?'已连接':'未连接'}</span></>:<h1>{section?.label||heading.label}</h1>}</div>
            <div className="heading-actions"><div id="workspace-actions"/>
              {page==='overview'&&!app.device.connected&&desktopRuntime&&<button className="button" onClick={()=>setConnectOpen(true)}><Plug size={15}/>连接设备</button>}
              {(['overview','cards','workshop','screensaver','settings','data'].includes(page)||(pendingDeviceSync&&!['clock','notes','streaming','usage'].includes(page))) && <button className={`button sync-device${pendingDeviceSync?' primary has-changes':''}`} data-pending={pendingDeviceSync} title={pendingDeviceSync?'应用待同步修改':'同步当前卡片与配置'} onClick={() => void sync()} disabled={busy}>{busy ? <LoaderCircle size={15} className="spin"/> : <RefreshCw size={15}/>}同步到设备{pendingDeviceSync&&<span className="sync-pending-dot" aria-label="有待同步修改"/>}</button>}
            </div>
          </header>
          {section&&section.tabs.length>1&&<nav className="page-routes" aria-label={section.label+'页面'}>{section.tabs.map(id=><button key={id} type="button" aria-current={id===page?'page':undefined} onClick={()=>navigate(id)}>{pages.find(r=>r.id===id)?.label}{id==='application'&&softwareUpdate?.version&&<i className="update-dot" aria-label="有软件更新"/>}</button>)}</nav>}
          {(app.demoMode || !desktopRuntime) && <div className="demo-banner"><Info size={16} /><span>{desktopRuntime ? '演示模式：样例数据已标识。' : '浏览器演示 · 示例数据，修改仅保存在本机。'}</span>{desktopRuntime && <button onClick={() => void update('set_demo_mode', { enabled: false }, '已退出演示模式。')}>退出演示</button>}</div>}
          {desktopRuntime&&!app.demoMode&&app.device.connected&&app.syncWarning&&<div role="status" className="inline-error">自动同步暂缓 · {app.syncWarning}</div>}
          <Suspense fallback={<p role="status" className="page-note">正在载入页面…</p>}>
          {custom?<BoardView key={custom.id} board={custom.board} extensionId={custom.id.slice("extension:".length)}/>:!View?<button className="button" onClick={()=>navigate('extensions')}>返回扩展中心</button>:page==='workshop'?<Workshop key={editor.revision} cardId={editor.id}/>:<View key={page==='printers'?app.device.id:page}/>}
          </Suspense>
        </main>

      </div>
    </div>
    <div className="toast-stack" aria-live="polite">{toasts.map(toast => <div className={`toast ${toast.kind}`} key={toast.id}>{toast.kind === 'success' ? <Check size={18} /> : <Info size={18} />}<span>{toast.message}</span><button className="icon-button" aria-label="关闭消息" onClick={() => setToasts(old => old.filter(t => t.id !== toast.id))}><X size={15} /></button></div>)}</div>
    {pending&&<Modal title="放弃未保存的修改？" onClose={()=>setPending(null)}><div className="form-body"><p>离开当前页会丢弃尚未保存的编辑。</p><div className="modal-actions"><button className="button" onClick={()=>setPending(null)}>继续编辑</button><button className="button primary" onClick={()=>{dirty.current.clear();pending();setPending(null);}}>放弃并离开</button></div></div></Modal>}
    {connectOpen && <DeviceConnect onClose={() => setConnectOpen(false)} />}
    {cardSettings && <CardSettingsDialog card={cardSettings} onClose={() => setCardSettings(null)} />}
    {guideOpen && <Modal title="使用说明" subtitle="配置保存在本机，同步后在设备上生效" onClose={() => setGuideOpen(false)} wide><div className="guide-content"><div className="guide-steps"><article><span><Plug size={22} /></span><h3>连接设备</h3><p>让电脑与设备加入同一局域网。在“连接设备”中选择屏幕，输入实体屏显示的六位配对码。</p></article><article><span><Grid2X2 size={22} /></span><h3>布置卡片</h3><p>启用喜欢的卡片，调整顺序和屏幕参数。点“同步到设备”后，配置和卡片会写入设备存储。</p></article><article><span><Monitor size={22} /></span><h3>独立运行</h3><p>卡片由板端 Lua 原生绘制。时钟、便签和设备状态可脱离电脑运行；待办可在实体屏上直接勾选。</p></article></div><div className="notice"><Info size={17} /><p>AI 用量来自已启用的本机工具。电脑离线时，设备继续显示上次同步的数据和更新时间。切到副屏时，保持 DSC 在电脑后台运行即可自动连接。</p></div><div className="guide-details"><h3><BookOpen size={17} />自定义卡片</h3><p>一个卡片包包含 <code>manifest.json</code> 与 <code>card.lua</code>。Lua 的 <code>render(ctx)</code> 返回场景；<code>on_event(ctx, event)</code> 返回新状态。可使用文字、标准图标、图形、进度和图表节点；小卡概览与详情页共用数据。</p><h3><ShieldCheck size={17} />本地数据与隐私</h3><p>配对凭据保存在系统凭据库。AI 用量同步统计数据；便签同步用户编辑的内容。应用只管理已配对设备，便签保存在设备上。</p></div></div></Modal>}
  </DeskContext.Provider></RegistryContext.Provider>;
}

import { useDesk as useContextValue } from './context';

function CardSettingsDialog({ card, onClose }: { card: InstalledCard; onClose: () => void }) {
  const { update, busy, navigate, editCard, exportCard } = useContextValue();
  const [settings, setSettings] = useState<Record<string, unknown>>(Object.fromEntries(card.manifest.settings.map(s => [s.key, card.settings[s.key] ?? s.default ?? (s.type === 'boolean' ? false : '')])));
  if(card.builtin && card.manifest.id==='weather')return <WeatherCity onClose={onClose}/>;
  return <Modal title={card.manifest.name} subtitle={card.manifest.description} onClose={onClose}><div className="form-body"><div className="card-details"><CardIcon card={card} size={24} /><div><strong>{card.builtin ? '官方内置卡片' : '自定义卡片'}</strong><small>{card.manifest.author} · v{card.manifest.version}</small></div><span className="tag">{card.manifest.entry}</span></div>{card.lastError && <div className="notice error-notice"><Info size={16} />{card.lastError}</div>}{card.manifest.settings.map(setting => <label className="field-label" key={setting.key}><span>{setting.label}</span>{setting.type === 'boolean' ? <Toggle label={setting.label} checked={Boolean(settings[setting.key])} onChange={value => setSettings(old => ({ ...old, [setting.key]: value }))} /> : setting.type === 'select' ? <select value={String(settings[setting.key] ?? '')} onChange={e => setSettings(old => ({ ...old, [setting.key]: e.target.value }))}>{setting.options?.map(option => <option key={option}>{option}</option>)}</select> : setting.type === 'number' ? <input type="number" min={setting.min} max={setting.max} value={Number(settings[setting.key] ?? 0)} onChange={e => setSettings(old => ({ ...old, [setting.key]: Number(e.target.value) }))} /> : <textarea rows={3} value={String(settings[setting.key] ?? '')} onChange={e => setSettings(old => ({ ...old, [setting.key]: e.target.value }))} />}</label>)}{!card.manifest.settings.length && <p className="field-help">这张卡片无需额外显示设置，数据会在同步后自动更新。</p>}{['ai', 'finance'].includes(card.manifest.category) && <button className="button full-width" onClick={() => { onClose(); navigate('data'); }}><FolderOpen size={16} />管理数据来源</button>}<div className="permission-list"><span>卡片权限</span>{card.manifest.permissions.map(p => <code key={p}>{p}</code>)}</div><div className="modal-actions"><button className="button" onClick={() => void exportCard(card.manifest.id)}>导出</button><button className="button" onClick={() => { onClose(); editCard(card); }}>查看代码</button><button className="button primary" disabled={busy} onClick={async () => { if (await update('save_card_settings', { id: card.manifest.id, settings }, '卡片设置已保存。同步后在设备上生效。')) onClose(); }}>保存设置</button></div></div></Modal>;
}
