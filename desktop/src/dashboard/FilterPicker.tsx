import { ChevronDown } from 'lucide-react';
export default function FilterPicker({label,options,value,onChange,display=(v:string)=>v}:{display?:(value:string)=>string;label:string;options:string[];value:string[];onChange:(values:string[])=>void}){
  const choices=[...new Set([...options,...value])];
  return <details className="filter-picker" onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null))e.currentTarget.open=false;}} onKeyDown={e=>{if(e.key==='Escape'){e.preventDefault();e.currentTarget.open=false;e.currentTarget.querySelector('summary')?.focus();}}}>
    <summary aria-label={`筛选${label}`}>{!value.length?`全部${label}`:value.length===1?display(value[0]):`${value.length} 个${label}`}<ChevronDown size={14}/></summary>
    <div role="group" aria-label={`选择${label}`}>
      <label><input type="checkbox" checked={!value.length} onChange={()=>onChange([])}/>全部{label}</label>
      {choices.map(v=><label key={v}><input type="checkbox" checked={value.includes(v)} onChange={e=>onChange(e.target.checked?[...value,v]:value.filter(k=>k!==v))}/>{display(v)}</label>)}
    </div></details>;
}
