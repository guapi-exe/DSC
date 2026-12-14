import { useState } from 'react';
import type { DashboardBinding, DashboardMetric, DashboardWidget, DashboardWidgetKind } from '../../../protocol/workspace';
import { Modal, Toggle } from '../ui';
import { makeWidget, metricLabels, metricsBySource, providerLabel, sourceLabels, toolLabel, widgets } from './model';

type Props={initial:DashboardWidget|null;onClose:()=>void;onApply:(w:DashboardWidget)=>void;tools:string[];providers:string[];models:string[]};
export default function WidgetEditor({initial,onClose,onApply,tools,providers,models}:Props){
  const [w,set]=useState(()=>structuredClone(initial||makeWidget('metric')));
  const [error,setError]=useState('');
  const bind=(patch:Partial<DashboardBinding>)=>set(old=>({...old,binding:{...old.binding,...patch}}));
  const options=(patch:Partial<DashboardWidget['options']>)=>set(old=>({...old,options:{...old.options,...patch}}));
  const layout=(patch:Partial<DashboardWidget['layout']>)=>set(old=>({...old,layout:{...old.layout,...patch}}));
  const changeKind=(kind:DashboardWidgetKind)=>set(old=>({...makeWidget(kind),id:old.id,layout:{...old.layout,w:widgets[kind].w,h:widgets[kind].h}}));
  return <Modal title={initial?'组件设置':'添加组件'} onClose={onClose} wide>
    <form className="form-body" onSubmit={e=>{e.preventDefault();if(w.binding.from&&w.binding.to&&w.binding.from>w.binding.to){setError('开始日期应早于或等于结束日期。');return;}onApply({...w,title:w.title.trim()});}}>
      <div className="widget-editor-grid">
        <label className="field-label">组件类型<select value={w.kind} onChange={e=>changeKind(e.target.value as DashboardWidgetKind)}>{Object.entries(widgets).filter(([kind])=>kind!=='audio'||initial?.kind==='audio').map(([k,v])=><option key={k} value={k}>{v.name}</option>)}</select></label>
        <label className="field-label">标题<input maxLength={64} required pattern=".*\S.*" value={w.title} onChange={e=>set({...w,title:e.target.value})}/></label>
        <label className="field-label">数据来源<select value={w.binding.source} onChange={e=>{const source=e.target.value as DashboardBinding['source'];set({...w,binding:{source,metric:metricsBySource[source][0]}});}}>{widgets[w.kind].sources.filter(source=>source!=='audio'||initial?.binding.source==='audio').map(s=><option value={s} key={s}>{sourceLabels[s]}</option>)}</select></label>
        {['metric','trend','table'].includes(w.kind)&&<label className="field-label">指标<select value={w.binding.metric||'requests'} onChange={e=>bind({metric:e.target.value as DashboardMetric})}>{metricsBySource[w.binding.source].map(m=><option key={m} value={m}>{metricLabels[m]}</option>)}</select></label>}
        {w.binding.source==='usage'&&<>
          <label className="field-label">限定工具<select aria-label="限定工具" value={w.binding.tool||''} onChange={e=>bind({tool:e.target.value||null})}><option value="">沿用看板筛选</option>{[...new Set([...tools,...(w.binding.tool?[w.binding.tool]:[])])].map(v=><option value={v} key={v}>{toolLabel(v)}</option>)}</select></label>
          <label className="field-label">限定供应方<select aria-label="限定供应方" value={w.binding.provider||''} onChange={e=>bind({provider:e.target.value||null})}><option value="">沿用看板筛选</option>{[...new Set([...providers,...(w.binding.provider?[w.binding.provider]:[])])].map(v=><option key={v} value={v}>{providerLabel(v)}</option>)}</select></label>
          <label className="field-label">限定模型<input list="widget-models" placeholder="沿用看板筛选" value={w.binding.model||''} onChange={e=>bind({model:e.target.value||null})}/><datalist id="widget-models">{models.map(v=><option key={v}>{v}</option>)}</datalist></label>
          <label className="field-label">开始日期<input type="date" value={w.binding.from||''} onChange={e=>bind({from:e.target.value||null})}/></label>
          <label className="field-label">结束日期<input type="date" value={w.binding.to||''} onChange={e=>bind({to:e.target.value||null})}/></label>
        </>}
        {w.kind==='trend'&&<label className="field-label">图表样式<select value={w.options.style||'line'} onChange={e=>options({style:e.target.value as 'line'|'bar'})}><option value="line">折线图</option><option value="bar">柱状图</option></select></label>}
        {w.kind==='table'&&<><label className="field-label">分组<select value={w.options.groupBy||'model'} onChange={e=>options({groupBy:e.target.value as 'model'|'provider'|'tool'})}><option value="model">按模型</option><option value="tool">按工具</option><option value="provider">按供应方</option></select></label><label className="field-label">显示行数<input type="number" min="1" max="30" required value={w.options.rows??8} onChange={e=>options({rows:Number(e.target.value)})}/></label></>}
        {w.kind==='metric'&&<label className="field-label">数值格式<select value={w.options.format||'auto'} onChange={e=>options({format:e.target.value as DashboardWidget['options']['format']})}>{Object.entries({auto:'跟随指标',number:'数字',tokens:'Token',usd:'美元',percent:'百分比'}).map(([v,t])=><option key={v} value={v}>{t}</option>)}</select></label>}
        {w.kind==='text'&&<label className="field-label full-field">文字内容<textarea maxLength={2000} rows={3} value={w.options.text||''} onChange={e=>options({text:e.target.value})}/></label>}
        {w.kind==='clock'&&<label className="field-label">显示秒数<Toggle label="时钟显示秒数" checked={Boolean(w.options.showSeconds)} onChange={showSeconds=>options({showSeconds})}/></label>}
        <div className="widget-geometry">{(['x','y','w','h'] as const).map(k=><label className="field-label" key={k}>{({x:'起始列',y:'起始行',w:'宽度（列）',h:'高度（行）'})[k]}<input type="number" min={1} max={{x:12,y:200,w:12,h:12}[k]} required value={w.layout[k]+(k==='x'||k==='y'?1:0)} onChange={e=>layout({[k]:Number(e.target.value)-(k==='x'||k==='y'?1:0)})}/></label>)}</div>
      </div>{error&&<p role="alert">{error}</p>}
      <div className="modal-actions"><button type="button" className="button" onClick={onClose}>取消</button><button className="button primary" type="submit">应用到布局</button></div>
    </form></Modal>;
}
