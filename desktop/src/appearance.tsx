import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { command, desktopRuntime } from './bridge';
import { ThemeMenu } from './ThemeMenu';
import { errorText } from './ui';

export type Theme = 'system' | 'light' | 'dark';
type Appearance = {theme:Theme;resolvedTheme:'light'|'dark';error?:string|null};
declare global {interface Window {__DSC_APPEARANCE__?:Appearance}}
const names:Record<Theme,string>={system:'跟随系统',light:'浅色',dark:'深色'};
const media=window.matchMedia('(prefers-color-scheme: dark)');
function initial():Theme{
  if(window.__DSC_APPEARANCE__?.theme)return window.__DSC_APPEARANCE__.theme;
  try{const mode=localStorage.getItem('dsc.appearance');if(mode==='light'||mode==='dark')return mode;}catch{}
  return 'system';
}
let current=initial();
let warning=window.__DSC_APPEARANCE__?.error||'';
const changed=new EventTarget();
function apply(theme:Theme){
  current=theme;
  document.documentElement.dataset.theme=theme==='system'?(media.matches?'dark':'light'):theme;
  document.documentElement.style.colorScheme=document.documentElement.dataset.theme;
  changed.dispatchEvent(new Event('change'));
}
function accept(value:Appearance){warning=value.error||'';apply(value.theme);}
apply(current);
media.addEventListener('change',()=>{if(current==='system')apply('system');});
if(desktopRuntime){
  void listen<Appearance>('appearance-changed',({payload})=>accept(payload)).catch(()=>{});
  void command<Appearance>('get_appearance').then(accept).catch(()=>{});
  // WebView2 can suspend animation frames before the first native show.
  const ready=()=>{void getComputedStyle(document.documentElement).backgroundColor;setTimeout(()=>{void command('appearance_ready').catch(()=>{});},0);};
  if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',ready,{once:true});else ready();
}
export function ThemeChoice({expanded=false}:{expanded?:boolean}){
  const [mode,setMode]=useState(current),[error,setError]=useState(warning),[saving,setSaving]=useState(false);
  useEffect(()=>{const sync=()=>{setMode(current);setError(warning);};changed.addEventListener('change',sync);return()=>changed.removeEventListener('change',sync);},[]);
  async function save(theme:Theme){setSaving(true);try{
    if(desktopRuntime){const response=await command<Appearance>('save_appearance',{appearance:{theme}});accept(response);}
    else{localStorage.setItem('dsc.appearance',theme);apply(theme);}
    setError('');
  }catch(e){setError(errorText(e));}finally{setSaving(false);}}
  return <>{expanded?<section className="appearance-section"><div><h2>外观</h2><p>选择工作区主题</p></div><div className="appearance-options">{(Object.keys(names) as Theme[]).map(key=><button disabled={saving} className="appearance-option" key={key} type="button" aria-pressed={mode===key} onClick={()=>void save(key)}><span className={'appearance-swatch '+key} aria-hidden="true"><i/><i/></span>{names[key]}</button>)}</div></section>:<ThemeMenu mode={mode} disabled={saving} onChange={theme=>void save(theme)}/>}{error&&<span role="alert">{error}</span>}</>;
}
