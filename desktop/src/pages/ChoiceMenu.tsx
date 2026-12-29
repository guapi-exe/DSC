import {useId,useLayoutEffect,useRef,useState} from 'react';
import {Check,ChevronDown} from 'lucide-react';

type Option={value:string;label:string};
export default function ChoiceMenu({label,value,options,onChange,disabled=false,id}:{
  label:string;value:string;options:readonly Option[];onChange:(value:string)=>void;disabled?:boolean;id?:string;
}){
  const menuId=useId(),trigger=useRef<HTMLButtonElement>(null),menu=useRef<HTMLDivElement>(null);
  const [open,setOpen]=useState(false);
  const selected=options.find(option=>option.value===value);
  function close(){menu.current?.hidePopover();trigger.current?.focus();}
  useLayoutEffect(()=>{
    if(!open||!trigger.current||!menu.current)return;
    const popup=menu.current,button=trigger.current;
    function position(){
      const box=button.getBoundingClientRect();
      const right=Math.max(8,Math.min(innerWidth-popup.offsetWidth-8,box.left));
      const below=innerHeight-box.bottom-8,above=box.top-8;
      popup.style.maxHeight=Math.max(70,Math.max(below,above)-5)+'px';
      popup.style.left=right+'px';
      popup.style.top=(below>=popup.offsetHeight||below>=above?box.bottom+4:box.top-popup.offsetHeight-4)+'px';
    }
    position();
    (popup.querySelector<HTMLButtonElement>('[aria-checked=true]')||popup.querySelector('button'))?.focus({preventScroll:true});
    window.addEventListener('resize',position);
    document.addEventListener('scroll',position,true);
    return ()=>{window.removeEventListener('resize',position);document.removeEventListener('scroll',position,true);};
  },[open]);
  // Older WebKit exposes neither the popover API nor its CSS selector.
  if(typeof HTMLElement.prototype.showPopover!=='function'||typeof HTMLElement.prototype.hidePopover!=='function')return <span className="desk-choice-menu">
    <select id={id} className="desk-choice-trigger" disabled={disabled||!options.length} aria-label={label} value={selected?value:''} onChange={e=>onChange(e.currentTarget.value)}>
      {!selected&&<option disabled value="">未选择</option>}
      {options.map(option=><option key={option.value} value={option.value}>{option.label}</option>)}
    </select>
  </span>;
  return <span className="desk-choice-menu">
    <button id={id} ref={trigger} type="button" className="desk-choice-trigger" disabled={disabled||!options.length} aria-label={label+' · '+(selected?.label||'未选择')} aria-haspopup="menu" aria-expanded={open} aria-controls={menuId}
      popoverTarget={menuId} onKeyDown={e=>{if(e.key==='Escape'&&menu.current?.matches(':popover-open')){e.preventDefault();e.stopPropagation();close();return;}if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();menu.current?.showPopover();}}}>
      <span>{selected?.label||'未选择'}</span><ChevronDown size={14}/>
    </button>
    <div ref={menu} id={menuId} popover="auto" role="menu" aria-label={label} className="desk-choice-popup" onToggle={e=>setOpen(e.currentTarget.matches(':popover-open'))}
      onBlur={e=>{if(e.relatedTarget&&!e.currentTarget.contains(e.relatedTarget)&&e.relatedTarget!==trigger.current)menu.current?.hidePopover();}}
      onKeyDown={e=>{
        if(e.key==='Escape'){e.preventDefault();e.stopPropagation();close();return;}
        if(e.key==='Tab'){close();return;}
        const buttons=Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>('button')),n=buttons.indexOf(document.activeElement as HTMLButtonElement);
        const i=e.key==='Home'?0:e.key==='End'?buttons.length-1:e.key==='ArrowDown'?(n+1)%buttons.length:e.key==='ArrowUp'?(n+buttons.length-1)%buttons.length:null;
        if(i!==null){e.preventDefault();buttons[i]?.focus();}
      }}>
      {options.map(option=><button type="button" tabIndex={-1} role="menuitemradio" aria-checked={value===option.value} key={option.value} onClick={()=>{close();if(value!==option.value)onChange(option.value);}}><span>{option.label}</span>{option.value===value&&<Check size={14}/>}</button>)}
    </div>
  </span>;
}
