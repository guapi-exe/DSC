import {useState} from 'react';
import {BookmarkPlus,AlignHorizontalJustifyStart,AlignHorizontalJustifyCenter,AlignHorizontalJustifyEnd,
  AlignVerticalJustifyStart,AlignVerticalJustifyCenter,AlignVerticalJustifyEnd,
  AlignHorizontalSpaceBetween,AlignVerticalSpaceBetween,Copy,Trash2} from 'lucide-react';
import {alignParts,bounds,type Axis,type Alignment} from './geometry';
import {title,type Part} from './model';

const options=[
  ['x','start','左对齐',AlignHorizontalJustifyStart],['x','middle','水平居中',AlignHorizontalJustifyCenter],['x','end','右对齐',AlignHorizontalJustifyEnd],
  ['y','start','顶对齐',AlignVerticalJustifyStart],['y','middle','垂直居中',AlignVerticalJustifyCenter],['y','end','底对齐',AlignVerticalJustifyEnd],
] as const;
export function SelectionPanel({parts,commit,clear,duplicate,remove,only,canCopy,save}:{parts:Part[];commit:(items:Part[])=>void;
  clear:()=>void;duplicate:()=>void;remove:()=>void;only:(id:string)=>void;canCopy:boolean;save:(name:string)=>boolean}){
  const [name,rename]=useState<string|null>(null);
  const {w,h}=bounds(parts);
  const align=(axis:Axis,how:Alignment)=>commit(alignParts(parts,axis,how));
  const fits=(size:'w'|'h',space:number)=>parts.length>=3&&parts.reduce((a,p)=>a+p[size],0)<=space;
  return <div className="studio-properties studio-group">
    <div className="studio-line"><h3>已选 {parts.length} 项</h3><button onClick={clear}>取消选择</button></div>
    <div className="studio-inline-buttons">
      <button onClick={duplicate} disabled={!canCopy} title={canCopy?'复制所选组件':'超出画布组件上限'}><Copy/>复制</button>
      <button onClick={remove}><Trash2/>删除</button>
    </div>
    <fieldset><div className="studio-line"><strong>对齐</strong><span>{w} × {h}</span></div>
      <div className="studio-align">{options.map(([axis,how,label,Icon])=><button title={label} aria-label={label} key={label} onClick={()=>align(axis,how)}><Icon/></button>)}</div>
    </fieldset>
    <fieldset><strong>等距分布</strong>
      <div className="studio-inline-buttons">
        <button disabled={!fits('w',w)} onClick={()=>align('x','space')} title="横向等距"><AlignHorizontalSpaceBetween/>横向</button>
        <button disabled={!fits('h',h)} onClick={()=>align('y','space')} title="纵向等距"><AlignVerticalSpaceBetween/>纵向</button>
      </div>
      {(!fits('w',w)&&!fits('h',h))&&<span>{parts.length<3?'至少选择 3 个组件':'拉开组件，留出分布空间'}</span>}
    </fieldset>
    {name===null?<button className="button" onClick={()=>rename('')}><BookmarkPlus/>存为组合</button>:
      <form className="studio-block-name" onSubmit={e=>{e.preventDefault();if(name.trim()&&save(name))rename(null);}}>
        <input autoFocus aria-label="组合名称" value={name} onChange={e=>rename(e.target.value)} maxLength={26} placeholder="组合名称" onKeyDown={e=>{if(e.key==='Escape'&&!e.nativeEvent.isComposing)rename(null);}}/>
        <div className="studio-inline-buttons"><button type="button" onClick={()=>rename(null)}>取消</button><button type="submit" disabled={!name.trim()}>保存组合</button></div>
      </form>}
    <fieldset><strong>所选图层</strong><div className="studio-members">{parts.map(p=><button key={p.id} onClick={()=>only(p.id)}>{title(p)}</button>)}</div></fieldset>
  </div>;
}
