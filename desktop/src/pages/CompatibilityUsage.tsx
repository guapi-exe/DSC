import { useState } from 'react';
import type { ConversationSummary, UsageSummary } from '../types';
import { command, desktopRuntime } from '../bridge';
import { errorText, formatDate, Modal } from '../ui';

export default function CompatibilityUsage({ savedPath, unsaved }: {savedPath:string;unsaved:boolean}) {
  const [open,setOpen]=useState(false),[error,setError]=useState(''),[busy,setBusy]=useState(false);
  const [data,setData]=useState<{usage:UsageSummary;conversations:ConversationSummary[]}|null>(null);
  const read=async()=>{setOpen(true);setBusy(true);setData(null);setError('');try{
    if(!desktopRuntime)throw new Error('本地 SQLite 文件需要在桌面版读取。');
    setData(await command('read_ccswitch_usage'));
  }catch(e){setError(errorText(e));}finally{setBusy(false);}};
  return <div className="compat-usage"><button className="button" disabled={!savedPath.trim()||unsaved||busy} onClick={()=>void read()}>查看 CC Switch 兼容记录</button>
    <p className="field-help">{unsaved?'先保存数据库路径，再查看兼容记录。':'独立查看数据库中的记录，与工具原生用量分别统计。'}</p>
    {open&&<Modal title="CC Switch 兼容记录" onClose={()=>setOpen(false)} wide><div className="form-body">
      {busy&&<p role="status">正在读取本机数据库…</p>}{error&&<p role="alert" className="inline-error">{error}</p>}
      {data&&<><p>{data.usage.period} · {data.usage.timeZone} · {data.usage.scope}</p>
        <dl className="info-list">{[['请求次数',data.usage.requests],['Token 总数',data.usage.totalTokens],['费用（USD）',data.usage.costUsd??'未记录'],['最近事件',formatDate(data.usage.sourceLastEventAt)]].map(([name,value])=><div key={name}><dt>{name}</dt><dd>{value.toLocaleString()}</dd></div>)}</dl>
        {data.usage.warnings.map((v,i)=><p key={i} className="controls-note">{v}</p>)}
        <div className="panel-heading"><h2>模型明细</h2></div><table className="widget-table"><thead><tr><th>模型</th><th>请求</th><th>Token</th><th>费用（USD）</th></tr></thead><tbody>{data.usage.models.map(row=><tr key={row.model}><td>{row.model}</td><td>{row.requests}</td><td>{row.totalTokens}</td><td>{row.costUsd??'未记录'}</td></tr>)}</tbody></table>
        <div className="panel-heading"><h2>最近会话</h2></div>{data.conversations.length?<ul>{data.conversations.map(c=><li key={c.id}>{c.title||'未命名会话'} · {formatDate(c.updatedAt)}</li>)}</ul>:<p className="field-help">没有可显示的会话记录。</p>}
      </>}
    </div></Modal>}
  </div>;
}
