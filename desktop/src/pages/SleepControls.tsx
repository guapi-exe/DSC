import {useState} from 'react';
import {Moon, MonitorOff} from 'lucide-react';
import {idleTime, type IdlePolicy} from '../../../protocol/screensaver';
import {useDesk} from '../context';
import {zoneLabel} from '../zones';
import './sleep-controls.css';

type Range = Pick<IdlePolicy, 'startMinute'|'endMinute'>;
const presets = [22,23,0].map(hour => ({ startMinute:hour*60, endMinute:(hour+8)%24*60 }));
const modes = [['never','关闭'],['always','全天'],['window','指定时段']] as const;
function TimeField({label, minute, onChange, invalid}: {
  label:string; minute:number; onChange:(value:number)=>void; invalid:boolean;
}) {
  return <label className="idle-time-field"><span>{label}</span>
    <input type="time" required step={60} value={idleTime(minute)} aria-invalid={invalid} onChange={e=>{
      const ms=e.currentTarget.valueAsNumber;
      if(Number.isFinite(ms))onChange(Math.floor(ms/60000));
    }}/>
  </label>;
}

function DailyWindow({policy, onChange}: {policy:IdlePolicy; onChange:(range:Range)=>void}) {
  const {deviceSettings:{timeZone, idleClock}}=useDesk();
  // Keep an unfinished pair local. Never put an equal start/end in the synced draft.
  const [unfinished,setUnfinished]=useState<Range|null>(null);
  const {startMinute:start,endMinute:end}=unfinished??policy;
  const wrap=end<start, invalid=end===start;
  const windows=wrap?[[0,end],[start,1440]]:[[start,end]];
  const noTime=idleClock.idleSeconds>=((end-start+1440)%1440)*60;
  const change=(range:Range)=>{
    if(range.startMinute===range.endMinute){setUnfinished(range);return;}
    setUnfinished(null);onChange(range);
  };
  return <div className="idle-window">
    <div className="idle-time-pair">
      <TimeField label="开始计时" minute={start} invalid={invalid} onChange={m=>change({startMinute:m,endMinute:end})}/>
      <TimeField label={wrap?'自动唤醒 · 次日':'自动唤醒'} minute={end} invalid={invalid} onChange={m=>change({startMinute:start,endMinute:m})}/>
    </div>
    <div className="idle-ruler" aria-hidden="true">
      <div>{windows.map(([a,b])=><i key={a} style={{left:a/14.4+'%',width:(b-a)/14.4+'%'}}/>)}</div>
      <div>{['00','06','12','18','24'].map(h=><span key={h}>{h}</span>)}</div>
    </div>
    <div className="idle-presets" role="group" aria-label="常用时段">{presets.map(p=><button key={p.startMinute}
      type="button" aria-pressed={p.startMinute===start&&p.endMinute===end} onClick={()=>change(p)}>
      {idleTime(p.startMinute)}–{idleTime(p.endMinute)}</button>)}</div>
    {invalid?<p className="idle-invalid" role="alert">两个时间不能相同，暂时沿用原时段。</p>:
      noTime?<p className="idle-invalid" role="alert">等待时间超过可用时段，屏幕会一直亮着。请缩短等待时间。</p>:
      <p className="idle-local">按设备时间执行 · {zoneLabel(timeZone)}</p>}
  </div>;
}

export default function SleepControls(){
  const {app,deviceSettings:{idleClock:clock,idlePolicy:policy},editDeviceSettings:edit}=useDesk();
  const mode=!clock.enabled?'never':policy.scheduled?'window':'always';
  const unsupported=app.device.connected&&!app.device.capabilities.includes('display.idle-policy');
  const wait=(idleSeconds:number)=>edit({idleClock:{idleSeconds}});
  return <section className="panel idle-controls">
    <div className="panel-heading"><h2>自动屏保</h2></div>
    <div className="panel-body">
      <div className="segmented idle-modes" role="group" aria-label="自动屏保">{modes.map(([id,name])=>
        <button type="button" key={id} disabled={id==='window'&&unsupported}
          aria-pressed={mode===id} className={mode===id?'selected':''}
          onClick={()=>edit(id==='never'?{idleClock:{enabled:false}}:{idleClock:{enabled:true},idlePolicy:{scheduled:id==='window'}})}>{name}</button>
      )}</div>
      {unsupported&&<p className="idle-invalid">更新实体屏固件后可设置时段和关闭背光。</p>}
      <p className="idle-explain">{mode==='window'?'仅在时段内计算闲置时间，其他时间保持亮屏。':mode==='always'?'全天计算闲置时间，触摸或使用滚轮后重新计时。':'桌面保持亮屏，仍可手动进入屏保。'}</p>
      {mode==='window'&&<DailyWindow policy={policy} onChange={range=>edit({idlePolicy:range})}/>}
      {clock.enabled&&<>
        <div className="settings-form-row idle-wait"><label className="control-label" htmlFor="idle-seconds">闲置等待</label>
          <div className="number-unit"><input id="idle-seconds" type="number" min={15} max={86400} step={1} value={clock.idleSeconds} onChange={e=>wait(Number(e.target.value))}/><span>秒</span></div>
        </div>
        <div className="quick-choice" role="group" aria-label="闲置等待">{[60,180,300,600].map(value=><button type="button" key={value} aria-pressed={clock.idleSeconds===value} className={clock.idleSeconds===value?'selected':''} onClick={()=>wait(value)}>{value/60} 分钟</button>)}</div>
        <div className="settings-form-row idle-actions"><span className="control-label">闲置后</span>
          <div className="segmented" role="group" aria-label="闲置后">{([['clock','低亮时钟',Moon],['off','关闭背光',MonitorOff]] as const).map(([action,label,Icon])=>
            <button type="button" key={action} aria-pressed={policy.action===action} className={policy.action===action?'selected':''} disabled={action==='off'&&unsupported} onClick={()=>edit({idlePolicy:{action}})}><Icon size={14}/>{label}</button>
          )}</div>
        </div>
      </>}
    </div>
  </section>;
}
