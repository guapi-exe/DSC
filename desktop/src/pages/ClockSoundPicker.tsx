import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, Music2, Play, Square, Trash2, Upload } from 'lucide-react';
import { command } from '../bridge';
import { errorText, Modal } from '../ui';

export type SoundEntry = { id:string; name:string; durationMs:number; bytes:number; referenced:boolean; available:boolean };
export type SoundLibrary = { sounds:SoundEntry[]; usedBytes:number; availableBytes:number; limits:{maxFiles:number;maxBytes:number}; warnings:string[] };
const seconds = (ms:number) => (ms/1000).toLocaleString('zh-CN',{maximumFractionDigits:1})+' 秒';
const space = (bytes:number) => (bytes/1048576).toLocaleString('zh-CN',{maximumFractionDigits:1})+' MB';

export function ClockSoundPicker({current,volume,used,onClose,onSelect}:{
  current:string; volume:number; used:ReadonlySet<string>; onClose:()=>void; onSelect:(item:SoundEntry)=>void;
}) {
  const [library,setLibrary]=useState<SoundLibrary|null>(null);
  const [selected,setSelected]=useState(current);
  const [busy,setBusy]=useState('');
  const [error,setError]=useState('');
  const [message,setMessage]=useState('');
  const [playing,setPlaying]=useState('');
  const [confirmDelete,setConfirmDelete]=useState('');
  const live=useRef(true);
  const playingRef=useRef('');
  const timeout=useRef<number|undefined>(undefined);
  const lock=useRef(false);
  const stop=useCallback(async()=>{
    if(!playingRef.current)return;
    await command('device_clock_sound_preview_stop');
    window.clearTimeout(timeout.current);
    playingRef.current='';
    if(live.current)setPlaying('');
  },[]);
  const run=useCallback(async(label:string,action:()=>Promise<void>)=>{
    if(lock.current)return;
    lock.current=true;
    setBusy(label);setError('');setMessage('');
    try { await action(); }
    catch(e){if(live.current)setError(errorText(e));}
    finally {lock.current=false;if(live.current)setBusy('');}
  },[]);
  function reload(){
    return run('读取中',async()=>{
      const value=await command<SoundLibrary>('device_clock_sounds');
      if(live.current)setLibrary(value);
    });
  }
  useEffect(()=>{
    live.current=true;
    void reload();
    return ()=>{live.current=false;window.clearTimeout(timeout.current);if(playingRef.current)void stop().catch(()=>{});};
  },[]);

  function preview(item:SoundEntry){
    return run('试听',async()=>{
      const wasPlaying=playingRef.current===item.id;
      await stop();
      if(wasPlaying)return;
      const status=await command<{playing:boolean;remainingMs:number}>('device_clock_sound_preview',{sound:item.id,volume});
      if(!status.playing)return;
      playingRef.current=item.id;
      if(!live.current){await stop();return;}
      setPlaying(item.id);
      timeout.current=window.setTimeout(()=>{playingRef.current='';setPlaying('');},status.remainingMs);
    });
  }
  function importFile(){
    return run('正在导入…',async()=>{
      await stop();
      const response=await command<SoundLibrary|{sound:SoundEntry;library:SoundLibrary}|null>('clock_sound_import',{startSeconds:0});
      if(!live.current || !response)return;
      const next='library' in response?response.library:response;
      const imported='sound' in response?response.sound:next.sounds.find(item=>!library?.sounds.some(old=>old.id===item.id));
      setLibrary(next);
      if(imported){setSelected(imported.id);setMessage('已导入「'+imported.name+'」，音效时长 '+seconds(imported.durationMs)+'。');}
    });
  }
  function remove(item:SoundEntry){
    return run('删除中',async()=>{
      if(item.referenced||used.has(item.id)||current===item.id)return;
      await stop();
      const response=await command<SoundLibrary|{library:SoundLibrary}>('device_clock_sound_delete',{id:item.id});
      const next='library' in response?response.library:response;
      if(!live.current)return;
      setLibrary(next);setConfirmDelete('');
      if(selected===item.id)setSelected('');
      setMessage('音效已删除。');
    });
  }
  function finish(item?:SoundEntry){
    return run('关闭中',async()=>{await stop();if(item)onSelect(item);else onClose();});
  }
  const choice=library?.sounds.find(item=>item.id===selected);
  const deleting=library?.sounds.find(item=>item.id===confirmDelete);
  return <Modal title="自定义音效" className="clock-alarm-modal clock-sound-modal" onClose={()=>void finish()}>
    <div className="clock-library">
      <div className="clock-library-bar"><b>设备音效库</b><button type="button" className="button" disabled={!!busy||!library} onClick={()=>void importFile()}><Upload size={14}/>{busy==='正在导入…'?busy:'导入音频'}</button></div>
      <small>支持 WAV、MP3、FLAC、OGG 和 M4A，最多导入前 15 秒。</small>
      {library&&<div className="clock-sound-list">
        {!library.sounds.length&&<div className="clock-sound-empty"><Music2 size={22}/><span>尚未导入音效</span></div>}
        {library.sounds.map(item=>{
          const inUse=item.referenced||used.has(item.id)||current===item.id;
          return <div key={item.id} className="clock-sound-row">
            <button type="button" aria-pressed={selected===item.id} className="clock-sound-select" disabled={!!busy||!item.available} onClick={()=>{setSelected(item.id);setConfirmDelete('');}}>
              <span className="clock-sound-check">{selected===item.id&&<Check size={12}/>}</span>
              <span><b>{item.name}</b><small>{item.available?seconds(item.durationMs):'文件不可用'}{inUse?' · 使用中':''}</small></span></button>
            <button type="button" className="icon-button" disabled={!!busy||!item.available} aria-label={(playing===item.id?'停止试听':'试听')+item.name} onClick={()=>void preview(item)}>{playing===item.id?<Square size={15}/>:<Play size={15}/>}</button>
            <button type="button" className="icon-button" disabled={!!busy||inUse} title={inUse?'正在使用的音效无法删除':'删除音效'} aria-label={'删除'+item.name} onClick={()=>setConfirmDelete(item.id)}><Trash2 size={15}/></button>
          </div>;
        })}
      </div>}
      {!library&&!error&&<p role="status">正在读取设备音效库…</p>}
      {library&&<small>{library.sounds.length} / {library.limits.maxFiles} 个音效 · 可用 {space(library.availableBytes)}</small>}
      {library?.warnings.map(w=><p role="status" key={w}>{w}</p>)}
      {deleting&&<div className="clock-sound-confirm"><span>从设备删除「{deleting.name}」？</span><button type="button" className="button" disabled={!!busy} onClick={()=>setConfirmDelete('')}>取消</button><button type="button" className="button" disabled={!!busy} onClick={()=>void remove(deleting)}>删除</button></div>}
      {error&&<div className="clock-sound-error" role="alert">{error}{!library&&<button type="button" className="button" disabled={!!busy} onClick={()=>void reload()}>重试</button>}</div>}
      {message&&<p role="status">{message}</p>}
    </div>
    <footer className="clock-library-footer"><button type="button" className="button" disabled={!!busy} onClick={()=>void finish()}>返回</button><button type="button" className="button primary" disabled={!!busy||!choice?.available} onClick={()=>void finish(choice)}>使用音效</button></footer>
  </Modal>;
}
