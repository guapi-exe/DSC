import type {DataSnapshot,UsageDay,UsageSplit,UsageWindow} from '../types';

const shares=(n:number,i:number):UsageSplit=>{
  const inputTokens=Math.floor(n*(.21+.08*Math.sin(i*3.4)));
  const outputTokens=Math.floor(n*(.11+.04*Math.cos(i*1.7)));
  const cacheWriteTokens=Math.floor(n*(.055+.025*Math.sin(i*.75)));
  return {inputTokens,outputTokens,cacheReadTokens:n-inputTokens-outputTokens-cacheWriteTokens,cacheWriteTokens};
};
const counts=[8,18,53,29,30,19,42,49,36,16,30,10,5,9,13,45,58,78,69,29,40,21,49,91,73,14,21,29,36,54];
const daily:UsageDay[]=counts.map((n,i)=>({date:new Date(Date.UTC(2026,10,28+i)).toISOString().slice(0,10),requests:n*3,totalTokens:n*26374,split:shares(n*26374,i),costUsd:null}));
function windowOf(period:UsageWindow['period'],days:number):UsageWindow{
  const rows=daily.slice(-days),split:UsageSplit={inputTokens:0,outputTokens:0,cacheReadTokens:0,cacheWriteTokens:0};
  let totalTokens=0,requests=0;
  for(const row of rows){
    for(const k of Object.keys(split) as (keyof UsageSplit)[])split[k]+=row.split![k];
    totalTokens+=row.totalTokens;requests+=row.requests;
  }
  return {period,from:rows[0].date,to:rows[rows.length-1].date,daily:rows,totalTokens,requests,split,costUsd:null,tools:[],models:[]};
}
const month=windowOf('30d',30);
const year=Array.from({length:365},(_,i)=>i>=361?null:i>=331?daily[i-331].totalTokens:
  i%7===5||i%17===2?0:Math.floor(Math.pow(.1+.9*Math.abs(Math.cos(i*.31)*Math.sin(i*.53)),1.4)*2900000));
/** Synthetic, editor-only values. Never include user information in the template catalogue. */
export function example(d:DataSnapshot):DataSnapshot{
  const points=[8,12,10,11,15,14,27,15,13,12,18,22,20,27,52,47,24,17,20,18,24,19,14,36,29,22,23,18,20,12,10,24,25,12,10,13,16,50,59,77,51,39,42,32,27,20,17,16,22,23,11,19,23,32,29,22,19,23,28,36];
  const history=points.map((percent,i)=>({ageSeconds:59-i,percent}));
  return {...d,demo:true,system:{cpuPercent:36,memoryUsedMb:79.4,memoryTotalMb:128,temperatureC:48,uptimeSeconds:26824,ipAddress:'192.0.2.18',
    cpuFrequencyMhz:1008,displayWidth:2048,displayHeight:1536,refreshHz:60,wifiRssiDbm:-48,dataUsedMiB:36,dataTotalMiB:96,cpuHistory:history,
    memoryHistory:history.map(p=>({...p,percent:55+Math.floor(p.percent/5)})),temperatureHistory:history.map(p=>({ageSeconds:p.ageSeconds,temperatureC:45+Math.floor(p.percent/10)}))},
    usage:{source:'studio',scope:'local',period:month.period,timeZone:'Asia/Shanghai',freshness:'cached',coverage:'complete',sourceLastEventAt:null,
      collectedAt:'2026-12-27T07:40:00+08:00',models:[],tools:[],warnings:[],totalTokens:month.totalTokens,requests:month.requests,...month.split,
      costUsd:null,estimatedCost:false,daily,activityYear:{year:2026,from:'2026-01-01',to:month.to,values:year,coverage:'complete'},
      windows:[windowOf('today',1),windowOf('7d',7),month]}};
}
