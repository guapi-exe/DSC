import { useEffect, useState } from 'react';
import { Mic } from 'lucide-react';
import type { BoardAudioConfig, BoardAudioStatus } from '../../../protocol/workspace';
import { command, desktopRuntime } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import { Empty, errorText, formatDate, Toggle } from '../ui';
import { useBoardAudio } from '../dashboard/useBoardAudio';
import { AudioMeter } from '../dashboard/WidgetContent';

export default function BoardAudio() {
  const {app,connect,notify}=useDesk();
  const [draft,setDraft]=useState<BoardAudioConfig|null>(null);
  const [saveError,setSaveError]=useState(''),[busy,setBusy]=useState(false),[attempt,setAttempt]=useState(0);
  const address=app.device.connected?(app.device.address||app.device.name):null;
  const {status,error:readError}=useBoardAudio(busy?null:address,attempt);
  const error=saveError||readError;
  useEffect(()=>{setDraft(null);setSaveError('');},[address]);
  useEffect(()=>{if(status)setDraft(current=>current||status.config);},[status]);
  useDirtyGuard(Boolean(status && draft && JSON.stringify(draft)!==JSON.stringify(status.config)));
  const save=async()=>{
    if(!draft)return;
    setBusy(true);setSaveError('');
    try{
      const next=await command<BoardAudioStatus>('save_board_audio',{config:draft});
      setDraft(next.config);notify('板载麦克风配置已保存。','success');
    }catch(cause){setSaveError(errorText(cause));}
    finally{setBusy(false);setAttempt(value=>value+1);}
  };
  return <div className="board-audio-grid"><section><div className="panel-heading"><h2>板载麦克风</h2><span className="tag">{!app.device.connected?'设备未连接':status?.capturing?'正在采集':status?.supported?'待机':'状态未知'}</span></div>
    <div className="panel-body"><AudioMeter audio={status}/><p className="field-help">设备采样时间 {status?.levels.updatedAt?formatDate(status.levels.updatedAt):'—'}</p></div>
    <p className="field-help">T113 通过板载麦克风计算电平。上位机只读取测量值。</p>
  </section><section className="board-audio-config"><div className="panel-heading"><h2>设备采集设置</h2></div>
    {!app.device.connected?<Empty icon={Mic} title="尚未连接麦克风" description={desktopRuntime?'连接设备后，可选择输入通道并调整增益。':'板载麦克风需要在桌面版连接设备后使用。'} action={<button className="button" onClick={connect}>连接设备</button>}/>:
    status?.supported&&draft?<form onSubmit={e=>{e.preventDefault();void save();}}>
      <div className="settings-form-row"><span>启用板载采集</span><Toggle label="启用板载采集" checked={draft.enabled} onChange={enabled=>setDraft({...draft,enabled})}/></div>
      <label className="field-label">输入设备<select value={draft.device} onChange={e=>setDraft({...draft,device:e.target.value})}>{Array.from(new Map([[draft.device,draft.device],...status.devices.map(d=>[d.id,d.name] as [string,string])])).map(([id,label])=><option value={id} key={id}>{label}</option>)}</select></label>
      <label className="field-label">采集通道<input type="number" min="0" max="1" required value={draft.channel} onChange={e=>setDraft({...draft,channel:Number(e.target.value)})}/></label>
      <label className="field-label">增益倍数<input type="number" min="0.1" max="8" step="0.1" required value={draft.gain} onChange={e=>setDraft({...draft,gain:Number(e.target.value)})}/></label>
      <button className="button primary" disabled={busy||JSON.stringify(draft)===JSON.stringify(status.config)}>保存到设备</button>
    </form>:<p className="field-help">{status?'当前设备未提供板载采集配置。':error?'未能读取设备状态。':'正在读取设备状态…'}</p>}
    {(error||status?.error)&&<p role="alert" className="inline-error">{error||status?.error}</p>}
    {error&&<button className="text-button" onClick={()=>setAttempt(v=>v+1)}>重新读取</button>}
  </section></div>;
}
