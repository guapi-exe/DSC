import { RollingValue } from '../RollingValue';
import { useEffect, useState } from 'react';
import { Activity, Cpu, MemoryStick, Thermometer, Plug } from 'lucide-react';
import type { SystemInfo } from '../../../protocol/types';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { useWindowVisible } from '../visibility';
import PageActions from '../PageActions';
import { Sparkline } from '../Sparkline';
import { errorText } from '../ui';
import './device-clock.css';
import DeviceDiagnostics from './DeviceDiagnostics';

type Sample = { ageSeconds: number; value: number };
type Status = { system: SystemInfo; deviceId: string; version: string; mode: string; timeZone: string };
function value(n: number | null | undefined, unit: string) {
  return n != null && Number.isFinite(n) ? n.toLocaleString('zh-CN',{maximumFractionDigits:1}) + unit : '—';
}

function Trend({label, reading, samples, percent, Icon}: {label:string; reading:string; samples:Sample[]; percent?:boolean; Icon:typeof Cpu}) {
  const points = samples.filter(p => Number.isFinite(p.value) && p.ageSeconds >= 0 && p.ageSeconds <= 60).sort((a,b)=>b.ageSeconds-a.ageSeconds);
  const min = percent ? 0 : Math.min(20,...points.map(p=>p.value));
  const max = percent ? 100 : Math.max(80,...points.map(p=>p.value));
  const unit=percent?'%':' °C';
  const average=points.length?points.reduce((total,p)=>total+p.value,0)/points.length:null;
  const peak=points.length?Math.max(...points.map(p=>p.value)):null;
  const x = (age:number)=>300-age*5;
  const y = (n:number)=>55-Math.max(0, Math.min(1,(n-min)/(max-min)))*50;
  // Retain each continuous run independently. Do not draw a connection
  // across a telemetry gap when the newest sample arrives.
  const runs: {x:number; y:number}[][] = [];
  points.forEach((p,i) => {
    if (!i || points[i-1].ageSeconds-p.ageSeconds > 2.5) runs.push([]);
    runs[runs.length-1].push({x:x(p.ageSeconds), y:y(p.value)});
  });
  return <div className="device-trend"><div><span><Icon size={16}/>{label}</span><strong><RollingValue text={reading}/></strong></div>
    <div className="dc-chart"><div className="dc-chart-axis" aria-hidden="true"><small><RollingValue text={value(max,unit)}/></small><small><RollingValue text={value((max+min)/2,unit)}/></small><small><RollingValue text={value(min,unit)}/></small></div><svg viewBox="0 0 300 62" preserveAspectRatio="none" role="img" aria-label={label+'最近 60 秒趋势，'+points.length+' 个采样'}>
      {[5,30,55].map(h=><line key={h} x1="0" x2="300" y1={h} y2={h} className="trend-grid"/>)}
      {runs.map((run,i) => <Sparkline key={label+':'+(runs.length-i)} id={'trend-'+i} points={run}
        baseline={55} color="currentColor" opacity={1} stroke={1.8} shade={false} samples />)}
    </svg></div><small>{points.length?'60 秒前':'暂无历史采样'}<span>现在</span></small>
    <dl className="dc-chart-stats"><div><dt>样本均值</dt><dd><RollingValue text={value(average,unit)}/></dd></div><div><dt>样本峰值</dt><dd><RollingValue text={value(peak,unit)}/></dd></div></dl></div>;
}

export default function DeviceStatusPage(){
  const {app,connect}=useDesk();
  const visible=useWindowVisible();
  const [metric,setMetric]=useState(0);
  const online=desktopRuntime && app.device.connected && !app.demoMode;
  const [record,setRecord]=useState<{status:Status;at:Date}|null>(null);
  const [error,setError]=useState('');
  useEffect(()=>{
    let active=true;
    let timer:number|undefined;
    setRecord(null); setError('');
    async function poll(){
      try {
        const status=await command<Status>('device_system_state');
        if(active){setRecord({status,at:new Date()});setError('');}
      }catch(e){if(active)setError(errorText(e));}
      if(active)timer=window.setTimeout(poll,3000);
    }
    if(online && visible)void poll();
    return ()=>{active=false;window.clearTimeout(timer);};
  },[online,visible,app.device.id,app.device.address]);
  const data=record?.status.system;
  const memory=data?.memoryUsedMb!=null && data.memoryTotalMb ? 100*data.memoryUsedMb/data.memoryTotalMb:null;
  const metrics=[
    {label:'CPU 占用',Icon:Cpu,reading:value(data?.cpuPercent,'%'),percent:true,samples:(data?.cpuHistory??[]).map(p=>({...p,value:p.percent}))},
    {label:'内存占用',Icon:MemoryStick,reading:value(memory,'%'),percent:true,samples:(data?.memoryHistory??[]).map(p=>({...p,value:p.percent}))},
    {label:'芯片温度',Icon:Thermometer,reading:value(data?.temperatureC,' °C'),samples:(data?.temperatureHistory??[]).map(p=>({...p,value:p.temperatureC}))}
  ];
  const current=metrics[metric];
  const groups = [{name:'设备', rows:[
    ['设备名称', app.device.name],['设备 ID',record?.status.deviceId],['运行时版本',record?.status.version],['工作模式',record?.status.mode],['设备时区',record?.status.timeZone],
    ]}, {name:'网络连接',rows:[['网络类型',data?.connectionType==='wifi'?'Wi-Fi':data?.connectionType==='ethernet'?'以太网':null],['USB 物理连接',data?.usbConnected==null?null:data.usbConnected?'已连接':'未连接'],['网络地址',data?.ipAddress],['网络名称',data?.networkName],['主机连接',data?.hostConnected===false?'未连接':data?.hostTransport?.toUpperCase()],['无线信号',value(data?.wifiRssiDbm,' dBm')],
    ]}, {name:'硬件与显示',rows:[['数据分区',data?.dataUsedMiB!=null && data.dataTotalMiB!=null?value(data.dataUsedMiB,'')+' / '+value(data.dataTotalMiB,' MiB'):null],['处理器频率',value(data?.cpuFrequencyMhz,' MHz')],['已用 / 总内存',data?.memoryUsedMb!=null && data.memoryTotalMb!=null ? value(data.memoryUsedMb,'')+' / '+value(data.memoryTotalMb,' MB'):null],
    ['显示分辨率', data?.displayWidth && data.displayHeight ? data.displayWidth+' × '+data.displayHeight:null],['刷新率',value(data?.refreshHz,' Hz')],['屏幕亮度',value(data?.brightnessPercent,'%')],['运行时间',data?.uptimeSeconds!=null?Math.floor(data.uptimeSeconds/3600)+' 小时 '+Math.floor(data.uptimeSeconds/60)%60+' 分钟':null],
  ]}];
  return <div className="device-clock-page status-workspace"><PageActions><button className="button" onClick={connect}><Plug size={15}/>{online?'管理连接':'连接设备'}</button></PageActions>
    <DeviceDiagnostics key={JSON.stringify([app.device.id, app.device.address, online])} online={online}/>
    <section className="dc-panel"><header><h2><Activity size={18}/>运行趋势</h2><small>{error?(record?'采样中断 · 上次更新 '+record.at.toLocaleTimeString():'采样中断'):!online?'设备离线':record?'更新于 '+record.at.toLocaleTimeString():'正在读取设备'}</small></header>
    {error&&<p role="alert">{error}</p>}<div className="dc-metric-layout"><div className="dc-metric-list" aria-label="趋势指标">{metrics.map(({label,reading,Icon},i)=><button key={label} aria-pressed={metric===i} onClick={()=>setMetric(i)}><Icon size={17}/><span>{label}</span><b><RollingValue text={reading}/></b></button>)}</div>
      {current.samples.length?<Trend key={current.label} {...current}/>:<div className="desk-trend-empty" role="status"><current.Icon size={20}/><strong>{current.label}　<RollingValue text={current.reading}/></strong><span>{online?'等待最近的可用采样':'连接设备后显示最近 60 秒的趋势。'}</span></div>}</div></section>
    <section className="desk-facts" aria-label="设备详细信息">{groups.map(({name,rows})=><div key={name}><h2>{name}</h2><dl>{rows.map(([label,reading])=><div key={label}><dt>{label}</dt><dd>{name==='硬件与显示'||label==='无线信号'?<RollingValue text={reading||'—'}/>:reading||'—'}</dd></div>)}</dl></div>)}</section>
  </div>;
}
