import {useEffect,useState} from 'react';
import {AlignLeft,AlignCenter,AlignRight,ArrowUp,ArrowDown,Copy,Trash2,Bookmark,LockKeyhole,LockKeyholeOpen,Eye,EyeOff,AlignHorizontalJustifyCenter,AlignVerticalJustifyCenter} from 'lucide-react';
import {bindings,fieldsFor,glyphs,kinds,palette,sizes,swatches,swatchNames,type Part,type Design,type Surface} from './model';

const captions=['时钟','太阳','月亮','网络','处理器','内存','活动','温度','图层','3D 打印机','通知','灯泡','音乐','GitHub','服务器','家庭','日历','仪表','连接','星号','计时','显示器','文档','风速','存储','向右','沙漏','标记'];
export const glyphNames=Object.fromEntries(glyphs.map((key,i)=>[key,captions[i]]));
function NumberBox({label,value,change}:{label:string;value:number;change:(v:number)=>void}){
  const [text,set]=useState(String(value));
  useEffect(()=>set(String(value)),[value]);
  function finish(){
    if(text.trim()&&Number.isFinite(Number(text)))change(Math.round(Number(text)));
    set(String(value));
  }
  return <label className="studio-number"><span>{label}</span><input type="number" aria-label={label} value={text} onChange={e=>set(e.target.value)} onBlur={finish} onKeyDown={e=>{
    if(e.key==='Enter')e.currentTarget.blur();if(e.key==='Escape')set(String(value));
  }}/></label>;
}
interface Props {
  doc:Design;surface:Surface;item?:Part;light:boolean;patch:(v:Partial<Part>)=>void;meta:(v:Partial<Design>)=>void;
  duplicate:()=>void;remove:()=>void;order:(delta:number)=>void;bookmark:()=>void;clear:()=>void;
}
export function Properties({doc,surface,item:p,light,patch,meta,duplicate,remove,order,bookmark,clear}:Props){
  const theme=palette(doc,light),box=sizes[surface];
  if(!p)return <div className="studio-properties">
    <h3>卡片属性</h3>
    <label>卡片名称<input aria-label="属性卡片名称" value={doc.name} maxLength={48} onChange={e=>meta({name:e.target.value})}/></label>
    <label>版本号<input value={doc.version} maxLength={17} onChange={e=>meta({version:e.target.value})} spellCheck={false}/></label>
    <label>外观<select value={doc.theme} onChange={e=>meta({theme:e.target.value as Design['theme']})}>
      <option value="system">跟随实体屏</option><option value="light">浅色</option><option value="dark">深色</option>
    </select></label>
    <label>强调色<span className="studio-color-input"><input type="color" value={doc.accent} onChange={e=>meta({accent:e.target.value})}/>{doc.accent.toUpperCase()}</span></label>
    <div className="studio-swatches">{['#428E80','#638CD9','#CF8056','#9A83D9','#CD6E81','#8A9460'].map(c=><button key={c} aria-label={'强调色 '+c} aria-pressed={doc.accent===c} style={{backgroundColor:c}} onClick={()=>meta({accent:c})}/>)}</div>
    <div className="studio-meta"><span>画布</span><b>{box.w} × {box.h}</b><span>组件</span><b>{doc[surface].filter(it=>!it.hidden).length} 个可见</b></div>
  </div>;
  const k=p.kind,index=doc[surface].indexOf(p),opts=fieldsFor(k),text=['metric','text','counter','clock','date'].includes(k);
  const number=(key:'x'|'y'|'w'|'h'|'font'|'radius'|'value',name:string)=><NumberBox label={name} value={p[key]} change={n=>patch({[key]:n})}/>;
  return <div className="studio-properties" key={p.id}>
    <div className="studio-line"><h3>{kinds[k]}</h3><button className="text-button" onClick={clear}>卡片属性</button></div>
    <div className="studio-inline-buttons">
      <button title="上移图层" aria-label="上移图层" disabled={index===doc[surface].length-1||p.locked} onClick={()=>order(1)}><ArrowUp/></button>
      <button title="下移图层" aria-label="下移图层" disabled={!index||p.locked} onClick={()=>order(-1)}><ArrowDown/></button>
      <button title={p.locked?'解除锁定':'锁定'} aria-label="锁定组件" aria-pressed={p.locked} onClick={()=>patch({locked:!p.locked})}>{p.locked?<LockKeyhole/>:<LockKeyholeOpen/>}</button>
      <button title={p.hidden?'显示':'隐藏'} aria-label="隐藏组件" aria-pressed={p.hidden} onClick={()=>patch({hidden:!p.hidden})}>{p.hidden?<EyeOff/>:<Eye/>}</button>
      <button title="复制组件" aria-label="复制组件" onClick={duplicate}><Copy/></button>
      <button title="删除组件" aria-label="删除组件" disabled={p.locked} onClick={remove}><Trash2/></button>
    </div>
    <fieldset disabled={p.locked}>
      <div className="studio-numbers">{number('x','X')}{number('y','Y')}{number('w','宽')}{number('h','高')}</div>
      <div className="studio-inline-buttons"><button title="水平居中" onClick={()=>patch({x:(box.w-p.w)/2})}><AlignHorizontalJustifyCenter/>水平</button>
        <button title="垂直居中" onClick={()=>patch({y:(box.h-p.h+(surface==='detail'?72:0))/2})}><AlignVerticalJustifyCenter/>垂直</button></div>

      {opts.length>0&&<label>数据源<select value={p.field} onChange={e=>patch({field:e.target.value as Part['field']})}>{opts.map(field=><option key={field} value={field}>{bindings[field]}</option>)}</select></label>}
      {opts.length>0&&p.field==='custom'&&number('value','数值')}
      {['text','metric','counter','tracker'].includes(k)&&<label>{k==='metric'?'数值后缀':k==='counter'||k==='tracker'?'按钮名称':'文本内容'}<input value={p.text} maxLength={120} onChange={e=>patch({text:e.target.value})}/></label>}
      {k==='clock'&&<label>时间格式<select value={p.text} onChange={e=>patch({text:e.target.value})}><option value="">时 : 分</option><option value="ss">时 : 分 : 秒</option><option value="seconds">秒</option></select></label>}
      {k==='date'&&<label>日期格式<select value={p.text} onChange={e=>patch({text:e.target.value})}><option value="">年-月-日</option><option value="long">年月日 · 星期</option><option value="monthDay">月日</option><option value="weekday">星期</option><option value="yearMonth">年月</option></select></label>}
      {k==='icon'&&<label>图标<select value={p.glyph} onChange={e=>patch({glyph:e.target.value as Part['glyph']})}>{glyphs.map(g=><option key={g} value={g}>{glyphNames[g]}</option>)}</select></label>}
      {text&&number('font','字号')}
      {text&&k!=='counter'&&<div className="studio-inline-buttons">{([['left',AlignLeft,'居左'],['center',AlignCenter,'居中'],['right',AlignRight,'居右']] as const).map(([dir,Icon,label])=><button key={dir} title={label} aria-label={label} aria-pressed={p.align===dir} onClick={()=>patch({align:dir})}><Icon/></button>)}</div>}
      {['rect','counter','progress','bars'].includes(k)&&number('radius','圆角')}
      {k==='monitor'||k==='mix'?<span className="muted">按数据类型配色，随深浅主题切换</span>:<>
      <div className="studio-line"><span>{k==='daily'?'单色图表':'颜色'}</span><span className="studio-color-input"><input type="color" aria-label="组件颜色" value={theme[p.color as keyof typeof theme]??p.color} onChange={e=>patch({color:e.target.value})}/>{(theme[p.color as keyof typeof theme]??p.color).toUpperCase()}</span></div>
      <div className="studio-swatches">{swatches.map((c,i)=><button key={c} title={swatchNames[i]} aria-label={'颜色 '+c} aria-pressed={p.color===c} style={{backgroundColor:theme[c as keyof typeof theme]}} onClick={()=>patch({color:c})}/>)}</div>
      </>}
    </fieldset>
    <button className="button full-width" onClick={bookmark}><Bookmark size={15}/>存入组件库</button>
  </div>;
}
