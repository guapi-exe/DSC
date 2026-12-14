import { useEffect, useRef, useState } from 'react';
import type { ExtensionHistory as History, ExtensionWorkspace, InstalledExtension } from '../../../protocol/extensions';
import { command } from '../bridge';
import { useDesk } from '../context';
import { useExtensions } from '../extensions';
import { errorText, formatDate, Modal } from '../ui';

export default function ExtensionHistory({entry,onClose}:{entry:InstalledExtension;onClose:()=>void}) {
  const {accept,registry}=useExtensions(),{notify,holdNavigation}=useDesk();
  const [history,setHistory]=useState<History|null>(null),[error,setError]=useState(''),[attempt,setAttempt]=useState(0);
  const [selected,setSelected]=useState(''),[busy,setBusy]=useState(false),lock=useRef(false);
  useEffect(()=>{let live=true;setError('');setHistory(null);setSelected('');
    void command<History>('get_extension_history',{id:entry.package.id}).then(result=>{if(live)setHistory(result);},e=>{if(live)setError(errorText(e));});return()=>{live=false;};
  },[entry.package.id,attempt]);
  async function restore(){
    if(!history||!selected||lock.current)return;lock.current=true;const release=holdNavigation();setBusy(true);setError('');
    try{
      accept(await command<ExtensionWorkspace>('restore_extension',{id:entry.package.id,snapshotId:selected,expectedRevision:history.revision}));
      onClose();notify('已恢复历史版本。','success');
    }catch(e){setError(errorText(e));}finally{release();lock.current=false;setBusy(false);}
  }
  const stale=history&&history.revision!==registry.revision;
  return <Modal title="版本历史" subtitle={entry.package.name+' · 当前 v'+entry.package.version} onClose={()=>{if(!lock.current)onClose();}}>
    <div className="form-body"><p className="field-help">最多保留最近 8 次修改。空间不足时会清理较早记录。</p>
      {error&&<p role="alert" className="inline-error">{error}</p>}
      {(error||stale)&&<div><p>{stale?'扩展库已有更新，请刷新版本列表。':''}</p><button className="button" disabled={busy} onClick={()=>setAttempt(n=>n+1)}>刷新历史</button></div>}
      {!error&&!history&&<p role="status">正在读取历史版本…</p>}
      {history?.snapshots.length===0&&<p>暂无历史版本。保存下一次修改后，可在此恢复上一版。</p>}
      {history?.snapshots.map(s=><article className="extension-history-row" key={s.snapshotId}><div><strong>{s.name} · v{s.version}</strong><small>{formatDate(s.capturedAt)} · {s.origin==='mcp'?'MCP':'本机'}</small></div>
        <button className="button" disabled={busy||Boolean(stale)} onClick={()=>setSelected(s.snapshotId)}>恢复此版本</button>
        {selected===s.snapshotId&&<div className="extension-restore"><p>将当前内容替换为此快照。扩展的启用状态保持不变。</p><button className="button" disabled={busy} onClick={()=>setSelected('')}>取消</button><button className="button primary" disabled={busy||Boolean(stale)} onClick={()=>void restore()}>确认恢复</button></div>}
      </article>)}
    </div>
  </Modal>;
}
