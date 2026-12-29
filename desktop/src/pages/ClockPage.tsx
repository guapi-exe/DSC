import { RollingValue } from '../RollingValue';
import { TimeZonePicker } from '../TimeZonePicker';
import { zoneFormat, zoneLabel } from '../zones';
import { useEffect, useState } from 'react';
import CalendarPanel from './CalendarPanel';
import { CalendarDays, AlarmClock, Clock3, Timer, TimerReset, RefreshCw, Plus, Pencil, Trash2, Plug } from 'lucide-react';
import { useDesk, useDirtyGuard } from '../context';
import PageActions from '../PageActions';
import { Toggle } from '../ui';
import { useDeviceClock } from './useDeviceClock';
import type { ClockAction, ClockAlarmInput, ClockSound, ClockWeekday } from '../../../protocol/clock';
import { AlarmEditor, type AlarmForm } from './AlarmEditor';
import './device-clock.css';

const tabs=[{id:'clock',label:'时钟',Icon:Clock3},{id:'calendar',label:'日历',Icon:CalendarDays},{id:'timer',label:'计时器',Icon:Timer},{id:'stopwatch',label:'秒表',Icon:TimerReset},{id:'alarms',label:'闹钟',Icon:AlarmClock}] as const;
const presets=[5,15,25,30,60];
const days=['一','二','三','四','五','六','日'];
const pad=(n:number)=>String(n).padStart(2,'0');
function duration(ms:number,hundredths=false){
  const total=Math.max(0,Math.floor(ms/1000)),hours=Math.floor(total/3600);
  return (hours?pad(hours)+':':'')+pad(Math.floor(total/60)%60)+':'+pad(total%60)+(hundredths?'.'+pad(Math.floor(Math.max(ms,0)/10)%100):'');
}

function LiveNumber({at,ms,direction=0,hundredths=false}:{at:number;ms:number;direction?:number;hundredths?:boolean}){
  const [tick,setTick]=useState(()=>performance.now());
  useEffect(()=>{
    if(!direction)return;
    const timer=window.setInterval(()=>setTick(performance.now()),hundredths?50:200);
    return ()=>window.clearInterval(timer);
  },[direction,hundredths]);
  const text=duration(ms+direction*Math.max(0,tick-at),hundredths);
  return hundredths ? <><RollingValue text={text.slice(0,-3)}/>{text.slice(-3)}</> : <RollingValue text={text}/>;
}

function TimeReadout({at,epoch,zone}:{at:number;epoch:number;zone?:string}){
  const [tick,setTick]=useState(()=>performance.now());
  useEffect(()=>{const timer=window.setInterval(()=>setTick(performance.now()),250);return()=>window.clearInterval(timer);},[]);
  const now=new Date(epoch+Math.max(0,tick-at));
  try {
    if(!zone || !Number.isFinite(now.getTime()))return <strong>—</strong>;
    const time=zoneFormat(zone,now,{timeStyle:'medium',hourCycle:'h23'});
    const date=zoneFormat(zone,now,{dateStyle:'full'});
    return <><strong><RollingValue clock text={time}/></strong><span>{date} · {zoneLabel(zone,+now)}</span></>;
  }catch{return <><strong>—</strong><span>设备时区无法解析</span></>;}
}
function alarmInput({id,hour,minute,weekdays,label,enabled,sound,volume,snoozeMinutes}:ClockAlarmInput):ClockAlarmInput{
  return {id,hour,minute,weekdays,label,enabled,sound,volume,snoozeMinutes};
}
function toForm(alarm:ClockAlarmInput):AlarmForm{
  return {name:alarm.label,time:pad(alarm.hour)+':'+pad(alarm.minute),days:alarm.weekdays.map(d=>(d+6)%7).sort(),tone:alarm.sound,volume:alarm.volume,snooze:alarm.snoozeMinutes};
}
const tones=[['chime','钟声'],['beep','提示音'],['silent','静音']] as const;
function repeatLabel(values:ClockWeekday[]) {
  const sorted=values.map(d=>(d+6)%7).sort();
  if(!sorted.length)return '仅一次';
  if(sorted.length===7)return '每天';
  if(sorted.join()==='0,1,2,3,4')return '工作日';
  return '周'+sorted.map(d=>days[d]).join('、');
}
const stateNames={idle:'未开始',running:'运行中',paused:'已暂停',finished:'已结束'};
export default function ClockPage(){
  const {app}=useDesk();
  return <DeviceClock key={app.device.id+'|'+app.device.address}/>;
}
function DeviceClock(){
  const {app,configureCard,connect,notify,deviceSettings,editDeviceSettings,pendingDeviceSync,syncDevice,busy:syncing}=useDesk();
  const {record,error,busy,online,act:send,syncTime}=useDeviceClock();
  const snapshot=record?.snapshot, at=record?.at??0;
  const timer=snapshot?.timer, watch=snapshot?.stopwatch;
  const [tab,setTab]=useState<typeof tabs[number]['id']>('clock');
  const calendar=app.cards.find(card=>card.manifest.id==='calendar');
  const [minutes,setMinutes]=useState('25');
  const [extraSeconds,setExtraSeconds]=useState('0');
  const [draft,setDraft]=useState<{base:string;items:ClockAlarmInput[]}|null>(null);
  const [editing,setEditing]=useState<{alarm:ClockAlarmInput;base:string}|null>(null);
  const current=(snapshot?.alarms??[]).map(alarmInput);
  const currentKey=JSON.stringify(current);
  const alarms=draft?.items??current;
  const conflict=Boolean(draft && snapshot && draft.base!==currentKey);
  const dirty=Boolean(draft);
  useDirtyGuard(dirty);
  function editAlarms(next:ClockAlarmInput[],base=draft?.base??currentKey){
    setDraft(JSON.stringify(next)===base?null:{base,items:next});
  }
  const ready=!!record && online && !busy;
  async function sync(){
    if(!draft || !ready || conflict)return;
    if(await send({type:'alarms.replace',alarms:draft.items})){setDraft(null);notify('闹钟已同步到设备。','success');}
  }
  const syncClockButton=<button className="button" disabled={!ready} onClick={async()=>{if(await syncTime())notify('设备已按电脑时间校准。','success');}}>与电脑校时</button>;
  const nextAlarm=snapshot?.alarms.filter(a=>a.enabled && a.nextAt).sort((a,b)=>Date.parse(a.nextAt!)-Date.parse(b.nextAt!))[0];
  const status=!online?'设备离线':!snapshot?'等待读取设备':'设备已连接';
  const canStart=timer?.state==='idle'||timer?.state==='finished';
  const seconds=Number(minutes)*60+Number(extraSeconds);
  const validSeconds=Number.isInteger(Number(minutes)) && Number(minutes)>=0 && Number.isInteger(Number(extraSeconds)) && Number(extraSeconds)>=0 && Number(extraSeconds)<60 && Number.isInteger(seconds) && seconds>=1 && seconds<=(snapshot?.limits.timerSeconds??604800);
  function button(label:string,action:ClockAction,enabled=true,primary=false){
    return <button className={'button'+(primary?' primary':'')} disabled={!ready||!enabled} onClick={()=>void send(action)}>{label}</button>;
  }
  return <div className="device-clock-page clock-workspace">
    <PageActions>{(tab==='alarms'||draft)?<button title='同步闹钟到设备' aria-label='同步闹钟到设备' className={'button sync-device'+(dirty?' primary has-changes':'')} disabled={!ready||!dirty||conflict} onClick={()=>void sync()}><RefreshCw size={15}/>同步到设备</button>:!online?<button className="button" onClick={connect}><Plug size={15}/>连接设备</button>:tab==='clock'&&pendingDeviceSync?<button className="button sync-device primary has-changes" disabled={syncing} onClick={()=>void syncDevice()}><RefreshCw size={15}/>同步到设备</button>:null}</PageActions>
    <div className="dc-tabs" aria-label="时钟功能">{tabs.map(({id,label,Icon})=><button key={id} aria-pressed={tab===id} onClick={()=>setTab(id)}><Icon size={16}/>{label}</button>)}
      {tab==='calendar'&&calendar&&<button className="calendar-settings" onClick={()=>configureCard(calendar)}>日历设置</button>}
    </div>
    {tab==='calendar'&&<CalendarPanel onBack={()=>setTab('clock')}/>}
    {tab!=='calendar'&&error&&<p role="alert">{error}</p>}
    {snapshot?.warnings.map(w=><p className="dc-muted" key={w}>{w}</p>)}
    {snapshot?.ringing.map(r=><div className="dc-panel" key={r.id}><header><h2>{r.label||'设备提醒'}</h2><span>正在提醒</span></header><div className="dc-controls">{button('停止提醒',{type:'ring.dismiss',ringId:r.id})}{r.canSnooze&&button('稍后提醒',{type:'ring.snooze',ringId:r.id})}</div></div>)}
    {tab==='clock'&&<section key='clock' className="dc-panel"><header><h2><Clock3 size={18}/>设备时间</h2><small>{status}</small></header>
      <div className="dc-stage">{snapshot?.clockValid && snapshot.now?<TimeReadout at={at} epoch={Date.parse(snapshot.now)} zone={snapshot.timeZone}/>:<><strong>—</strong><span>{snapshot?'设备时间尚未校准':'连接后显示设备日期与时间'}{snapshot&&!snapshot.clockValid&&syncClockButton}</span></>}</div>
      <div className="clock-overview"><div className="dc-row"><span><AlarmClock size={15}/>下个闹钟</span><b>{nextAlarm?nextAlarm.label+' · '+zoneFormat(snapshot!.timeZone,new Date(nextAlarm.nextAt!),{weekday:'short',hour:'2-digit',minute:'2-digit'}):snapshot?'未设置':'—'}</b></div>
      <div className="dc-row"><span><Timer size={15}/>计时器</span><b>{timer?stateNames[timer.state]:'—'}{timer && timer.state!=='idle'&&<> · <LiveNumber at={at} ms={timer.remainingMs} direction={timer.state==='running'?-1:0}/></>}</b></div><div className="dc-row"><span><TimerReset size={15}/>秒表</span><b>{watch?stateNames[watch.state]:'—'}{watch && watch.state!=='idle'&&<> · <LiveNumber at={at} ms={watch.elapsedMs} direction={watch.state==='running'?1:0}/></>}</b></div>
      </div>{snapshot?.clockValid&&<div className="dc-row"><span>校准设备时间</span>{syncClockButton}</div>}<div className="dc-row"><span>设备时区</span><div className="dc-controls"><TimeZonePicker label="设备时区" value={deviceSettings.timeZone} onChange={timeZone=>editDeviceSettings({timeZone})}/></div></div></section>}
    {tab==='timer'&&<section key='timer' className="dc-panel"><header><h2><Timer size={18}/>倒计时</h2><small>{timer?stateNames[timer.state]:status}</small></header>
      <div className="dc-stage"><strong>{timer&&!canStart?<LiveNumber at={at} ms={timer.remainingMs} direction={timer.state==='running'?-1:0}/>:validSeconds?duration(seconds*1000):'—'}</strong><span>{timer?.recoveredPaused?'已恢复上次检查点，等待继续':!timer||canStart?'设定时长':'剩余时间'}</span></div>
      {(!timer||canStart)&&<><div className="dc-choice">{presets.map(n=><button key={n} aria-pressed={Number(minutes)===n && Number(extraSeconds)===0} onClick={()=>{setMinutes(String(n));setExtraSeconds('0');}}>{n} 分钟</button>)}</div>
      <div className="dc-row"><span>自定义时长</span><div className="dc-controls"><label><input aria-label="分钟" type="number" min="0" max="10080" step="1" value={minutes} onChange={e=>setMinutes(e.target.value)}/> 分</label><label><input aria-label="秒" type="number" min="0" max="59" step="1" value={extraSeconds} onChange={e=>setExtraSeconds(e.target.value)}/> 秒</label></div></div></>}
      <div className="dc-controls">{(!timer||canStart)&&button('开始计时',{type:'timer.start',durationSeconds:seconds},validSeconds,true)}{timer?.state==='running'&&button('暂停',{type:'timer.pause'},true,true)}{timer?.state==='paused'&&button('继续',{type:'timer.resume'},true,true)}{timer && timer.state!=='idle'&&button('取消计时',{type:'timer.cancel'})}{timer?.state==='finished'&&button('再计时一次',{type:'timer.start',durationSeconds:timer.durationSeconds,label:timer.label,sound:timer.sound,volume:timer.volume})}</div></section>}
    {tab==='stopwatch'&&<section key='stopwatch' className="dc-panel"><header><h2><TimerReset size={18}/>秒表</h2><small>{watch?stateNames[watch.state]:status}</small></header><div className="dc-stage"><strong>{watch?<LiveNumber at={at} ms={watch.elapsedMs} direction={watch.state==='running'?1:0} hundredths/>:'—'}</strong>{watch?.recoveredPaused&&<span>已恢复上次检查点，等待继续</span>}</div>
      <div className="dc-controls">{watch?.state==='running'?button('暂停',{type:'stopwatch.pause'},true,true):watch?.state==='paused'?button('继续',{type:'stopwatch.resume'},true,true):button('开始',{type:'stopwatch.start'},true,true)}
      {button('计圈',{type:'stopwatch.lap'},watch?.state==='running'&&watch.laps.length<(snapshot?.limits.laps??0))}{button('重置',{type:'stopwatch.reset'},watch?.state==='paused')}</div>
      <div className="clock-laps"><div className="lap-head"><span>圈次</span><span>单圈</span><span>累计</span></div>{watch?.laps.length?[...watch.laps].reverse().map(l=><div className="lap-item" key={l.index}><span>第 {l.index} 圈</span><b>{duration(l.splitMs,true)}</b><b>{duration(l.elapsedMs,true)}</b></div>):<small>{watch?'暂无计圈记录':'连接后读取计圈记录'}</small>}</div></section>}
    {tab==='alarms'&&<section key='alarms' className="dc-panel clock-alarms"><header><h2><AlarmClock size={18}/>闹钟计划</h2><button className="button" disabled={!ready||conflict||alarms.length>=(snapshot?.limits.alarms??16)} onClick={()=>setEditing({base:draft?.base??currentKey,alarm:{id:'alarm-'+crypto.randomUUID(),hour:7,minute:0,weekdays:[],label:'闹钟',enabled:true,sound:'chime',volume:65,snoozeMinutes:5}})}><Plus size={15}/>添加闹钟</button></header>
      {conflict&&<p role="alert">设备上的闹钟已更改。<button className="button" onClick={()=>setDraft(null)}>重新载入设备计划</button></p>}
      {!alarms.length&&<p className="clock-empty"><AlarmClock size={28} strokeWidth={1.4}/>{snapshot?'尚未设置闹钟':'连接设备后可查看和编辑闹钟。'}</p>}
      {alarms.map(a=><div className="dc-alarm-row" key={a.id} data-enabled={a.enabled}><div><strong>{pad(a.hour)}:{pad(a.minute)}</strong><div><b>{a.label}</b><small>{repeatLabel(a.weekdays)}</small></div></div>
      <Toggle label={'启用'+a.label} checked={a.enabled} disabled={!ready||conflict} onChange={enabled=>editAlarms(alarms.map(v=>v.id===a.id?{...v,enabled}:v))}/>
      <button className="icon-button" aria-label={'编辑'+a.label} disabled={!ready||conflict} onClick={()=>setEditing({alarm:a,base:draft?.base??currentKey})}><Pencil size={16}/></button>
      <button className="icon-button" aria-label={'删除'+a.label} disabled={!ready||conflict} onClick={()=>editAlarms(alarms.filter(v=>v.id!==a.id))}><Trash2 size={16}/></button></div>)}</section>}
    {editing&&<AlarmEditor usedSounds={new Set([...current,...alarms].map(a=>a.sound))} title={alarms.some(a=>a.id===editing.alarm.id)?'编辑闹钟':'添加闹钟'} initial={toForm(editing.alarm)} tones={tones} onClose={()=>setEditing(null)} onSave={f=>{
      const [hour,minute]=f.time.split(':').map(Number);
      const alarm={...editing.alarm,label:f.name,hour,minute,weekdays:f.days.map(d=>(d+1)%7 as ClockWeekday),sound:f.tone as ClockSound,volume:f.volume,snoozeMinutes:f.snooze};
      editAlarms(alarms.some(a=>a.id===alarm.id)?alarms.map(a=>a.id===alarm.id?alarm:a):[...alarms,alarm],editing.base);setEditing(null);
    }}/>}
  </div>;
}
