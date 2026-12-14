import { useEffect, useState } from 'react';
import { Bell, ChevronDown } from 'lucide-react';
import { Modal } from '../ui';
import { command } from '../bridge';
import { ClockSoundPicker, type SoundLibrary } from './ClockSoundPicker';

export type AlarmForm = {name:string;time:string;days:number[];tone:string;volume:number;snooze:number};
const weekdays = ['一','二','三','四','五','六','日'];
const presets = [
  { label: '仅一次', days: [] }, { label: '工作日', days: [0,1,2,3,4] },
  { label: '每天', days: [0,1,2,3,4,5,6] },
];
const pad = (n:number) => String(n).padStart(2,'0');

function TimePart({label,value,max,onChange}:{label:string;value:string;max:number;onChange:(value:string)=>void}) {
  return <input aria-label={label} role="spinbutton" aria-valuemin={0} aria-valuemax={max}
    aria-valuenow={value ? Number(value) : undefined} type="text" inputMode="numeric"
    required aria-invalid={!value} maxLength={2} value={value} onFocus={e=>e.target.select()}
    onChange={e=>{if (/^\d{0,2}$/.test(e.target.value) && Number(e.target.value)<=max) onChange(e.target.value);}}
    onBlur={()=>{if(value) onChange(pad(Number(value)));}}
    onKeyDown={e=>{
      if(e.key!=='ArrowUp' && e.key!=='ArrowDown') return;
      e.preventDefault();
      onChange(pad((Number(value)+(e.key==='ArrowUp'?1:-1)+max+1)%(max+1)));
    }}/>;
}

export function AlarmEditor({initial,tones,usedSounds,onClose,onSave,title='编辑闹钟'}:{initial:AlarmForm;usedSounds:ReadonlySet<string>;tones:ReadonlyArray<readonly [string,string]>;onClose:()=>void;onSave:(form:AlarmForm)=>void;title?:string}) {
  const [form,setForm]=useState(initial);
  const [hour,setHour]=useState(initial.time.split(':')[0]);
  const [minute,setMinute]=useState(initial.time.split(':')[1]);
  const [advanced,setAdvanced]=useState(false);
  const set=<K extends keyof AlarmForm>(key:K,value:AlarmForm[K])=>setForm(f=>({...f,[key]:value}));
  const validTime=/^\d{1,2}$/.test(hour) && Number(hour)<24 && /^\d{1,2}$/.test(minute) && Number(minute)<60;
  const validName=!!form.name.trim() && new TextEncoder().encode(form.name.trim()).length<=96;
  const validSnooze=Number.isInteger(form.snooze) && form.snooze>=1 && form.snooze<=30;
  const [picker,setPicker]=useState(false);
  const [customName,setCustomName]=useState('');
  useEffect(()=>{
    if(!initial.tone.startsWith('custom-'))return;
    let active=true;
    void command<SoundLibrary>('device_clock_sounds').then(lib=>{
      if(active)setCustomName(lib.sounds.find(item=>item.id===initial.tone)?.name??'');
    }).catch(()=>{});
    return ()=>{active=false;};
  },[initial.tone]);
  const custom=form.tone.startsWith('custom-');
  const toneLabel=custom?(customName||'自定义音效'):tones.find(([id])=>id===form.tone)?.[1];
  return <><Modal className="clock-alarm-modal" title={title} onClose={onClose}><form className="alarm-editor" onSubmit={e=>{
    e.preventDefault();
    if(validName && validTime && validSnooze) onSave({...form,time:pad(Number(hour))+':'+pad(Number(minute)),name:form.name.trim()});
  }}>
    <div className="alarm-editor-fields">
      <div className="alarm-time-caption"><b>响铃时间</b><span>24 小时制</span></div>
      <div className="alarm-time-parts">
        <TimePart label="小时" value={hour} max={23} onChange={setHour}/><span aria-hidden="true">:</span>
        <TimePart label="分钟" value={minute} max={59} onChange={setMinute}/>
      </div>
      {!validTime&&<small className="alarm-error" role="alert">请填写小时（0–23）和分钟（0–59）。</small>}
      <label className="alarm-name"><span>名称</span><input maxLength={32} value={form.name} onChange={e=>set('name',e.target.value)} required/></label>
      {!validName&&form.name.trim()&&<small role="alert">名称须在 96 个 UTF-8 字节以内。</small>}
      <div className="alarm-cycle"><b>重复</b><div aria-label="重复周期">{presets.map(p=><button type="button" key={p.label} aria-pressed={form.days.join()===p.days.join()} onClick={()=>set('days',p.days)}>{p.label}</button>)}</div></div>
      <div className="alarm-week" aria-label="自定义星期">{weekdays.map((day,i)=><button key={day} type="button" aria-label={'星期'+day} aria-pressed={form.days.includes(i)} onClick={()=>set('days',form.days.includes(i)?form.days.filter(d=>d!==i):[...form.days,i].sort())}>{day}</button>)}</div>
      <button type="button" className="alarm-disclosure" aria-expanded={advanced} onClick={()=>{if(!advanced || validSnooze) setAdvanced(!advanced);}}><Bell size={16}/><b>响铃设置</b><span>{toneLabel} · {form.tone==='silent'?'静音模式':form.volume+'%'}</span><ChevronDown size={15}/></button>
      <div className="alarm-options-fold" data-open={advanced} aria-hidden={!advanced} inert={!advanced}><div className="alarm-options-clip"><div className="alarm-options">
        <div><span>铃声</span><div className="dc-choice">{tones.map(([id,label])=><button key={id} type="button" aria-pressed={form.tone===id} onClick={()=>set('tone',id)}>{label}</button>)}<button type="button" aria-pressed={custom} aria-haspopup="dialog" onClick={()=>setPicker(true)}>自定义</button></div></div>
        <label><span>音量</span><input type="range" min="0" max="100" value={form.volume} onChange={e=>set('volume',Number(e.target.value))}/><output>{form.volume}%</output></label>
        <label><span>稍后提醒</span><input type="number" aria-label="稍后提醒（分钟）" min="1" max="30" required value={Number.isFinite(form.snooze)?form.snooze:''} onChange={e=>set('snooze',e.target.valueAsNumber)}/> 分钟</label>
        {!validSnooze&&<small className="alarm-error" role="alert">稍后提醒须为 1 至 30 分钟的整数。</small>}
      </div></div></div>
    </div>
    <footer><small>完成后同步到设备</small><button type="button" className="button" onClick={onClose}>取消</button><button type="submit" className="button primary" disabled={!validName||!validTime||!validSnooze}>完成</button></footer>
  </form></Modal>{picker&&<ClockSoundPicker current={form.tone} volume={form.volume} used={usedSounds} onClose={()=>setPicker(false)} onSelect={item=>{setCustomName(item.name);set('tone',item.id);setPicker(false);}}/>}</>;
}
