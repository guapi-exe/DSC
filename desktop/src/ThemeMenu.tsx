import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronUp, Monitor, Moon, Sun } from 'lucide-react';
import type { Theme } from './appearance';
import './theme-menu.css';

const choices = [
  { value: 'system', name: '跟随系统', Icon: Monitor },
  { value: 'light', name: '浅色', Icon: Sun },
  { value: 'dark', name: '深色', Icon: Moon },
] as const;

export function ThemeMenu({ mode, disabled, onChange }: {mode:Theme; disabled:boolean; onChange:(theme:Theme)=>void}) {
  const trigger=useRef<HTMLButtonElement>(null);
  const menu=useRef<HTMLDivElement>(null);
  const id=useId();
  const [position,setPosition]=useState<{left:number;bottom:number}|null>(null);
  const choice=choices.find(c=>c.value===mode) || choices[0];
  const align=()=>{
    const box=trigger.current?.getBoundingClientRect();
    if(box)setPosition({left:Math.max(8,Math.min(box.left,window.innerWidth-164)),bottom:window.innerHeight-box.top+6});
  };
  const close=(restore:boolean)=>{setPosition(null);if(restore)trigger.current?.focus();};
  const expanded=!!position;
  useLayoutEffect(()=>{if(expanded)menu.current?.querySelector<HTMLButtonElement>('[aria-checked=true]')?.focus();},[expanded]);
  useEffect(()=>{
    if(!expanded)return;
    const outside=(e:Event)=>{const n=e.target;if(n instanceof Node && !trigger.current?.contains(n) && !menu.current?.contains(n))close(false);};
    document.addEventListener('pointerdown',outside,true);
    document.addEventListener('focusin',outside,true);
    window.addEventListener('resize',align);
    return ()=>{document.removeEventListener('pointerdown',outside,true);document.removeEventListener('focusin',outside,true);window.removeEventListener('resize',align);};
  },[expanded]);
  const pick=(next:Theme)=>{close(true);if(next!==mode)onChange(next);};
  return <><button className="theme-trigger" ref={trigger} type="button" aria-label="界面主题" title={'界面主题 · '+choice.name} aria-haspopup="menu" aria-expanded={expanded} aria-controls={expanded?id:undefined}
    aria-disabled={disabled} onClick={()=>{if(!disabled){if(expanded)close(false);else align();}}} onKeyDown={e=>{if(!disabled&&(e.key==='ArrowUp'||e.key==='ArrowDown')){e.preventDefault();align();}}}>
    <choice.Icon size={15}/><span>{choice.name}</span><ChevronUp size={13} aria-hidden="true"/></button>
    {position && createPortal(<div role="menu" aria-label="选择界面主题" id={id} ref={menu} className="theme-popover" style={position} onKeyDown={e=>{
      const items=Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>('button'));
      const index=items.indexOf(document.activeElement as HTMLButtonElement);
      if(e.key==='Escape'){e.preventDefault();close(true);return;}
      if(e.key==='Tab'){close(true);return;}
      const next=e.key==='Home'?0:e.key==='End'?items.length-1:e.key==='ArrowDown'?(index+1)%items.length:e.key==='ArrowUp'?(index+items.length-1)%items.length:null;
      if(next!==null){e.preventDefault();items[next]?.focus();}
    }}>{choices.map(({value,name,Icon})=><button key={value} type="button" role="menuitemradio" aria-checked={mode===value} tabIndex={-1} onClick={()=>pick(value)}>
      <Icon size={15}/><span>{name}</span>{mode===value&&<Check size={14} aria-hidden="true"/>}</button>)}</div>,document.body)}
  </>;
}
