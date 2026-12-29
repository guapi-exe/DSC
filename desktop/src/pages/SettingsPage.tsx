import Appearance from './Appearance';
import DeviceHub from './DeviceHub';
import { WeatherSetting } from '../WeatherCity';
import { TimeZonePicker } from '../TimeZonePicker';
import {SettingsFinder,groups,type Group} from './SettingsFinder';
import './system-settings.css';
import {useState,useEffect,useRef,type ReactNode} from 'react';
import {ChevronRight,Monitor,PanelsTopLeft,SlidersHorizontal,Workflow,HardDrive} from 'lucide-react';
import {idleRange} from '../../../protocol/screensaver';
import {useDesk} from '../context';
import {useDeviceBrightness} from '../useDeviceBrightness';
import type {PanelDirection} from '../context';
import type {DeviceSettings} from '../types';
import {desktopRuntime,hostPlatform} from '../bridge';
import {useAutoExtend} from '../useAutoExtend';
import {Toggle} from '../ui';
import ChoiceMenu from './ChoiceMenu';

function Row({label,hint,children}:{label:string;hint?:string;children:ReactNode}){
  return <div className="desk-setting-row"><div><strong>{label}</strong>{hint&&<p>{hint}</p>}</div>{children}</div>;
}
function Segment<T extends string|number>({label,value,options,onChange}:{label:string;value:T;options:readonly (readonly [T,string])[];onChange:(value:T)=>void}){
  return <div className="desk-segments" role="group" aria-label={label}>{options.map(([v,text])=><button key={v} type="button" aria-pressed={v===value} onClick={()=>onChange(v)}>{text}</button>)}</div>;
}
const fixedDirections:PanelDirection[]=[0,90,180,270];
const icons=[Monitor,PanelsTopLeft,SlidersHorizontal,Workflow,HardDrive];
export default function SettingsPage(){
  const canSendDesktop=useAutoExtend();
  const {app,deviceSettings:draft,editDeviceSettings,orientation,editOrientation,update,busy,notify,connect,navigate}=useDesk();
  const [tab,setTab]=useState<Group>(groups[0]);
  const brightness=useDeviceBrightness(tab==='显示与声音');
  const [jump,setJump]=useState<{label:string}|null>(null);
  const root=useRef<HTMLDivElement>(null);
  function select(group:Group,label?:string){
    if(root.current?.querySelector('.hub-page[aria-busy=true]')){notify('操作正在进行，请稍候。','info');return;}
    setTab(group);setJump(label?{label}:null);
  }
  useEffect(()=>{
    if(!jump||!root.current)return;
    const heading=Array.from(root.current.querySelectorAll<HTMLElement>('.desk-setting-row strong,.hub-line h3,summary')).find(el=>(el.dataset.setting??el.textContent)===jump.label);
    const row=heading?.closest<HTMLElement>('.desk-setting-row,.hub-line,details');
    if(!row)return;
    if(row instanceof HTMLDetailsElement)row.open=true;
    row.dataset.found='';row.scrollIntoView({block:'nearest'});
    row.querySelector<HTMLElement>('button:not(:disabled),input:not(:disabled),summary')?.focus({preventScroll:true});
    const timer=window.setTimeout(()=>delete row.dataset.found,2000);
    return ()=>{window.clearTimeout(timer);delete row.dataset.found;};
  },[jump]);
  const set=<K extends keyof DeviceSettings>(key:K,value:DeviceSettings[K])=>editDeviceSettings({[key]:value});
  return <div className="desk-settings system-settings" ref={root}>
    <header className="settings-toolbar">
      <button type="button" className="settings-device" onClick={connect} aria-label="管理连接">
        <span className="settings-device-icon"><Monitor size={21}/><i data-connected={app.device.connected}/></span>
        <span><strong>{app.device.name}</strong><small>{app.demoMode?'演示设备':app.device.connected?'已连接':'未连接'} · {app.device.width} × {app.device.height}</small></span>
        <ChevronRight size={16}/>
      </button>
      <SettingsFinder select={select} weather={true} canExtend={canSendDesktop}/>
    </header>
    <div className="settings-categories" role="group" aria-label="设备设置分类">{groups.map((label,index)=>{
      const Icon=icons[index];return <button type="button" key={label} aria-pressed={tab===label} onClick={()=>select(label)}><Icon size={16}/>{label}</button>;
    })}</div>
    <div className="settings-content" key={tab}>
    {(tab==='场景联动'||tab==='系统维护')&&<DeviceHub key={app.device.id} maintenance={tab==='系统维护'}/>}
    {tab==='显示与声音'&&<section className="desk-settings-sheet" aria-label={tab}>
      <Row label="工作模式">{!canSendDesktop?(draft.mode==='cards'?<button className="button" onClick={()=>navigate('streaming')}>选择共享屏幕</button>:<button className="button" onClick={()=>set('mode','cards')}>返回桌面卡片</button>):<Segment label="工作模式" value={draft.mode} options={[['cards','桌面卡片'],['wired','有线显示'],['wireless','无线显示']]} onChange={mode=>{
        if(mode!=='cards'&&!app.device.capabilities.includes('mode.'+mode)){notify('此设备尚未提供对应的副屏能力。','info');return;}set('mode',mode);
      }}/> }</Row>
      <Row label="屏幕亮度" hint={brightness.hint||'卡片、有线和无线副屏共用。屏保亮度单独设置。'}>
        <div className="brightness-control"><input {...brightness.input}/><strong>{brightness.input.value}%</strong></div>
      </Row>
      {draft.speakerVolume!=null&&<Row label="播放音量"><div className="brightness-control"><input aria-label="播放音量" type="range" min={0} max={100} value={draft.speakerVolume} onChange={e=>set('speakerVolume',Number(e.target.value))} style={{'--range-value':draft.speakerVolume+'%'} as React.CSSProperties}/><strong>{draft.speakerVolume}%</strong></div></Row>}
      {app.device.capabilities.includes('display.orientation')?<>
        <Row label="屏幕方向" hint={orientation?(orientation.available?`当前 ${orientation.degrees}°`:'未收到重力数据'):'正在读取设备方向'}>{orientation&&<ChoiceMenu label="屏幕方向"
          value={orientation.automatic?(orientation.landscapeOnly?'horizontal':'all'):String(orientation.locked)}
          options={[...(orientation.landscapeOnly!==undefined?[{value:'horizontal',label:'仅上下翻转'}]:[]),{value:'all',label:'四向自动'},...fixedDirections.map(v=>({value:String(v),label:`锁定 ${v}°`}))]}
          onChange={v=>editOrientation(v==='horizontal'||v==='all'?{automatic:true,...(orientation.landscapeOnly!==undefined?{landscapeOnly:v==='horizontal'}:{})}:{automatic:false,locked:Number(v) as PanelDirection})}/>}</Row>
        {orientation&&<Row label="副屏跟随方向"><Toggle label="副屏跟随方向" checked={orientation.secondary} onChange={secondary=>editOrientation({secondary})}/></Row>}
      </>:<Row label="屏幕方向"><Segment label="屏幕方向" value={draft.rotation} options={[[0,'0°'],[90,'90°'],[180,'180°'],[270,'270°']]} onChange={v=>set('rotation',v)}/></Row>}
      <Row label="实体屏主题"><Segment label="实体屏主题" value={draft.theme} options={[['light','浅色'],['dark','深色']]} onChange={v=>set('theme',v)}/></Row>
      <Appearance key={app.device.id}/>
      <Row label="屏保与唤醒" hint={draft.idleClock.enabled?(draft.idlePolicy.action==='off'?'闲置后关闭背光':'闲置后显示低亮时钟'):'自动屏保已关闭'}>
        <button type="button" className="text-button" onClick={()=>navigate('screensaver')}>
          {!draft.idleClock.enabled?'设置时段':draft.idlePolicy.scheduled?idleRange(draft.idlePolicy):'全天'}<ChevronRight size={15}/>
        </button>
      </Row>
      <Row label="刷新帧率上限" hint="仅影响卡片桌面动画。"><ChoiceMenu label="刷新帧率上限" value={String(draft.fpsLimit)} options={[1,5,10,20,30,60].map(v=>({value:String(v),label:v+' FPS'}))} onChange={v=>set('fpsLimit',Number(v))}/></Row>
    </section>}
    {tab==='卡片桌面'&&<section className="desk-settings-sheet" aria-label={tab}>
      <Row label="显示布局"><Segment label="显示布局" value={draft.layout} options={[['single','单张卡片'],['grid','多卡布局']]} onChange={v=>set('layout',v)}/></Row>
      <Row label="当前卡片" hint={draft.layout==='grid'?'从这张卡所在的页面开始。':'单卡模式默认显示的卡片。'}><ChoiceMenu label="当前卡片" value={draft.activeCardId} options={app.cards.filter(c=>c.enabled).map(c=>({value:c.manifest.id,label:c.manifest.name}))} onChange={v=>set('activeCardId',v)}/></Row>
        <Row label="显示状态栏"><Toggle label="显示状态栏" checked={draft.showStatusBar} onChange={v=>set('showStatusBar',v)}/></Row>
      <Row label="自动轮播"><Toggle label="自动轮播" checked={draft.carouselEnabled} onChange={v=>set('carouselEnabled',v)}/></Row>
      <Row label="轮播间隔"><div className="number-unit"><input aria-label="轮播间隔" disabled={!draft.carouselEnabled} type="number" min={2} max={86400} value={draft.carouselSeconds} onChange={e=>set('carouselSeconds',Number(e.target.value))}/><span>秒</span></div></Row>
    </section>}
    {tab==='交互与地区'&&<>
      <section className="desk-settings-sheet" aria-label="交互与地区">
      <Row label="勿扰模式" hint="普通提醒仅保留在通知中心，闹钟和定时不受影响。"><Toggle label="勿扰模式" checked={!!draft.quietNotifications} onChange={v=>set('quietNotifications',v)}/></Row>
        <Row label="反转滚轮方向"><Toggle label="反转滚轮方向" checked={draft.encoderReversed} onChange={v=>set('encoderReversed',v)}/></Row>
        <Row label="设备时区"><TimeZonePicker label="设备时区" value={draft.timeZone} onChange={v=>set('timeZone',v)}/></Row>
        <WeatherSetting/>
        <Row label="演示模式" hint={desktopRuntime?'使用已标识的样例数据。':'浏览器预览使用演示模式。'}><Toggle label="演示模式" checked={app.demoMode||!desktopRuntime} disabled={!desktopRuntime||busy} onChange={enabled=>void update('set_demo_mode',{enabled},enabled?'已启用演示模式。':'已退出演示模式。')}/></Row>
      </section>
    </>}
    {tab==='系统维护'&&<details className="desk-disclosure"><summary>设备信息与能力</summary><dl className="info-list">
        {[['电脑平台',hostPlatform],['设备地址',app.device.address],['设备 ID',app.device.id],['固件版本',app.device.firmwareVersion],['卡片运行时',app.device.runtimeVersion],['上位机版本',app.appVersion]].map(([label,v])=><div key={label}><dt>{label}</dt><dd>{v||'—'}</dd></div>)}
      </dl><div className="capabilities">{app.device.capabilities.length?app.device.capabilities.map(c=><code key={c}>{c}</code>):'连接后读取设备能力'}</div></details>}
    </div>
  </div>;
}
