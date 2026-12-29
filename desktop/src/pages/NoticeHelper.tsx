import {useEffect, useState} from 'react';
import {Clipboard, Eye, EyeOff} from 'lucide-react';
import {command, hostPlatform} from '../bridge';
import {errorText} from '../ui';

export function NoticeHelper({deviceId, name}: {deviceId: string; name: string}) {
  const [line, setLine]=useState('');
  const [visible, setVisible]=useState(false);
  const [status, setStatus]=useState('');
  useEffect(()=>{
    let active=true;
    void command<string>('hub_helper_command',{deviceId}).then(value=>{
      if(active)setLine(value);
    }).catch(error=>{if(active)setStatus(errorText(error))});
    return ()=>{active=false};
  },[deviceId]);
  async function copy(){
    try {await navigator.clipboard.writeText(line);setStatus('已复制命令');}
    catch {setVisible(true);setStatus('请手动复制下方命令');}
  }
  const location=hostPlatform==='Windows'?'PowerShell':hostPlatform==='macOS'?'「快捷指令」的「运行 Shell 脚本」或终端':'终端或本机脚本';
  return <div className="hub-helper">
    <p>保持 DSC 运行并连接「{name}」。将命令粘贴到{location}，把「任务已完成」换成你想显示的单行文字。</p>
    <div className="hub-actions">
      <button type="button" className="button" disabled={!line} onClick={()=>void copy()}><Clipboard size={15}/>复制命令</button>
      <button type="button" className="text-button" disabled={!line} aria-expanded={visible} onClick={()=>setVisible(!visible)}>{visible?<><EyeOff size={15}/>隐藏命令</>:<><Eye size={15}/>查看命令</>}</button>
      <span role="status">{status}</span>
    </div>
    {visible&&<textarea aria-label="本机脚本提醒命令" readOnly rows={3} value={line} onFocus={e=>e.currentTarget.select()}/>}
    <p>命令含本机口令，请勿分享。关闭脚本提醒后旧命令失效。</p>
  </div>;
}