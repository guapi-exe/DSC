import assert from 'node:assert/strict';
import path from 'node:path';
import {mkdir,writeFile} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import {build} from 'esbuild';

// Use the project's TypeScript modules, with no browser, mock Lua or live device required.
const {outputFiles:[bundle]}=await build({bundle:true,format:'esm',write:false,platform:'node',stdin:{resolveDir:fileURLToPath(new URL('../src/',import.meta.url)),contents:
  ['model','templates','compiler','geometry','blocks','documents','example','render','data'].map(s=>"export * from './studio/"+s+"';").join('\n')+
  "\nexport * from './tilePlan';export * from './deviceDraft';"}});
const {design,compile,decode,draw,actionState,usageWindow,stampAt,validSplit,example,arrange,place,tileMask,part,vacant,transform,reconcileLibrary,draftSettings,changedSettings,resolveGrid,orderedCards,instantiate,makeBlock,translate,alignParts,inMarquee}=await import('data:text/javascript;base64,'+Buffer.from(bundle.contents).toString('base64'));
const output=process.argv[2];
for(const type of ['pulse','shift','usage']){
  const doc=design(type,'studio-'+type);
  // Stable package identifiers: the original clock stored its accumulated count under p12.
  [...doc.preview,...doc.detail].forEach((e,i)=>e.id=e.kind==='tracker'?'p12':'pwidget'+(i+1));
  const card=compile(doc);
  assert.deepEqual(decode(card),doc);
  assert.throws(()=>decode({...card,source:card.source+'-- changed'}));
  assert.throws(()=>decode({...card,manifest:{...card.manifest,permissions:[]}}));
  for(const surface of ['preview','detail'])for(const light of [true,false]){
    const view=draw(doc,surface,example({usage:{}}),light,'Asia/Shanghai');
    for(const n of view.nodes){
      assert.ok(n.x>=0&&n.y>=0&&n.x+n.width<=view.width&&n.y+n.height<=view.height,n.id);
      if(n.values)assert.ok(n.values.every(Number.isFinite));
    }
  }
  if(output){
    const dir=path.join(output,doc.id);
    await mkdir(path.join(dir,'modules/studio'),{recursive:true});
    await writeFile(path.join(dir,'manifest.json'),JSON.stringify(card.manifest,null,2)+'\n');
    await writeFile(path.join(dir,'card.lua'),card.source);
    for(const [key,value] of Object.entries(card.modules))await writeFile(path.join(dir,'modules',key.replaceAll('.','/')+'.lua'),value);
  }
}
// A known month crossover, a leap day and missing usage rows exercise the same controls
// as the selection dialog. Never let a partial sample look like a complete daily average.
const fixture=example({}),leap=new Date('2024-02-29T23:59:59+08:00');
const drawDetail=(doc,state={},at=leap,data=fixture)=>draw(doc,'detail',data,false,'Asia/Shanghai',state,at);
const calendar=design('shift'),calendarPart=calendar.detail.find(p=>p.kind==='month'),tracker=calendar.detail.find(p=>p.kind==='tracker');
const caption=state=>drawDetail(calendar,state).nodes.find(n=>n.id===calendarPart.id+'-title').text;
const step=(state,what)=>actionState(calendar.detail,state,calendarPart.id+'-'+what);
let calendarState=step(actionState(calendar.detail,{},tracker.id),'next');
assert.equal(caption(calendarState),'2024 年 3 月');
assert.equal(calendarState[tracker.id],1);
calendarState=step(calendarState,'now');
assert.equal(caption(calendarState),'2024 年 2 月');
assert(drawDetail(calendar,calendarState).nodes.some(n=>n.id===calendarPart.id+'-active'));
assert(!drawDetail(calendar,step(calendarState,'prev')).actions.some(a=>a.tabSelected!==undefined));
assert.equal(actionState(calendar.detail,{},tracker.id+'-less')[tracker.id],0);
assert.equal(stampAt(new Date(leap.getTime()+1000),'Asia/Shanghai').date,'2024-03-01');
const u=fixture.usage,usage=design('usage'),period=usage.detail.find(p=>p.kind==='daily');
const seven=actionState(usage.detail,{},period.id+'-7');
assert.equal(usageWindow(u,seven).total,u.daily.slice(-7).reduce((sum,row)=>sum+row.totalTokens,0));
assert.equal(usageWindow(u,seven).split.reduce((a,b)=>a+b),usageWindow(u,seven).total);
assert.equal(usageWindow(u,actionState(usage.detail,seven,period.id+'-30')).span,30);
const sparse=usageWindow({...u,period:'90d',daily:[u.daily[25],u.daily[29]],windows:[]},seven);
assert.equal(sparse.average,null);assert.equal(sparse.rows[3],null);assert.equal(sparse.rows[6].date,u.daily[29].date);
assert.equal(usageWindow({...u,coverage:'unknown'},seven).today,null);
assert.equal(usageWindow({...u,period:'90d',daily:[{...u.daily[0],totalTokens:0,split:null}],windows:[]},seven).total,0);
assert.equal(validSplit({...u.daily[0].split,cacheReadTokens:0},u.daily[0].totalTokens),null);
assert.equal(usageWindow({...u,coverage:'partial'},seven).average,null);
assert.equal(usageWindow({...u,freshness:'error'},seven).total,null);
const held=Array.from({length:5},()=>part('month',{y:88}));
assert.throws(()=>compile({...calendar,detail:held}),/内容太多/);
held[0].hidden=true;assert.doesNotThrow(()=>compile({...calendar,detail:held}));
const sample=design('shift');
sample.preview[0].text='空格 ，引号" 与换行\n反斜线\\';
assert.deepEqual(decode(compile(sample)),sample);
assert.throws(()=>compile(design('blank')));
assert.throws(()=>compile({...sample,detail:[sample.preview[0]]}));
const occupied=part('text',{w:180,h:50,x:180,y:145});
const inserted=vacant(part('text'),[occupied],'preview');
assert.ok(inserted.y+inserted.h<=occupied.y||inserted.y>=occupied.y+occupied.h||inserted.x+inserted.w<=occupied.x||inserted.x>=occupied.x+occupied.w);
const test=part('text',{x:0,y:0,w:120,h:42});
assert.equal(transform(test,[test],'preview',212,0,'move',true,5).item.x,214);
assert.equal(transform(test,[test],'preview',212,0,'move',false,5).item.x,212);
assert.equal(transform(test,[test],'preview',900,900,'resize',false,5).item.w,548);
const ids=Array.from({length:64},(_,i)=>'card-'+i);
function expectValid(grid,portrait){
  const pages=new Map();assert.equal(Object.keys(grid).length,ids.length);
  for(const id of ids){
    const p=grid[id],key=p.cell>>2,mask=tileMask(p);
    if(portrait)assert.ok(p.size==='wide'||p.size==='full');
    assert.ok(p.cell>=0&&p.cell<256&&mask<=15);
    assert.equal((pages.get(key)??0)&mask,0);pages.set(key,(pages.get(key)??0)|mask);
  }
  assert.equal(pages.size,Math.max(...pages.keys())+1);
}
for(const portrait of [false,true]){
  const sizes=portrait?['wide','full']:['small','wide','tall','full'];
  let grid=arrange(ids,{},portrait,Object.fromEntries(ids.map((id,i)=>[id,{cell:(i%8)*4,size:'full'}])));
  expectValid(grid,portrait);
  for(let i=0;i<800;++i){
    const id=ids[(i*31+3)%64],size=sizes[Math.floor(i/53)%sizes.length];
    grid=place(ids,grid,portrait,id,(i*27)%256,size);
    expectValid(grid,portrait);assert.equal(grid[id].size,size);
  }
}
const swapped=place(['a','b'],{a:{cell:1,size:'small'},b:{cell:2,size:'small'}},false,'b',1,'small');
assert.equal(swapped.a.cell,2);assert.equal(swapped.b.cell,1);
const base={cardOrder:['a','c','d'],activeCardId:'a'},patch={cardOrder:['c','b','a'],activeCardId:'b',gridLayout:{portrait:{b:{cell:2,size:'wide'}}}};
const reconciled=reconcileLibrary(base,patch,new Set(['a','c','d']));
assert.deepEqual(reconciled.cardOrder,['c','a','d']);assert.equal(reconciled.gridLayout,undefined);
assert.deepEqual(reconcileLibrary({...base,gridLayout:{portrait:{a:{cell:2,size:'wide'}}}},patch,new Set(base.cardOrder)).gridLayout,{portrait:{}});assert.equal(reconciled.activeCardId,undefined);
const landscape={a:{cell:1,size:'small'}}, portrait={a:{cell:2,size:'wide'}};
const persisted={...base,gridLayout:{landscape:{},portrait}};
const initialEdit={gridLayout:{landscape}};
const effective=draftSettings(persisted,initialEdit);
assert.deepEqual(effective.gridLayout,{landscape,portrait});
assert.deepEqual(changedSettings(persisted,effective),initialEdit);
assert.deepEqual(reconcileLibrary(persisted,initialEdit,new Set(base.cardOrder)),initialEdit);
assert.deepEqual(changedSettings(effective,draftSettings(effective,{gridLayout:{landscape:{}}})),{gridLayout:{landscape:{}}});
assert.deepEqual(changedSettings(effective,draftSettings(effective,{gridLayout:{landscape:{a:{size:'small',cell:1}}}})),{});
const merged=resolveGrid({},initialEdit.gridLayout,{portrait});
assert.deepEqual(merged,{grid:{portrait,landscape},patch:{landscape},conflicts:[]});
assert.deepEqual(resolveGrid({},initialEdit.gridLayout,{landscape:{},portrait}).conflicts,[]);
assert.deepEqual(resolveGrid({},initialEdit.gridLayout,{landscape}).patch,{});
assert.deepEqual(resolveGrid({},initialEdit.gridLayout,{landscape:{b:{cell:1,size:'wide'}}}).conflicts,['landscape']);
assert.deepEqual(orderedCards(['a','b','c','d'],['c','a']),['c','b','a','d']);
const big=[part('text',{x:8,y:79,w:190,h:32}),part('metric',{x:726,y:518,w:260,h:88}),part('icon',{x:427,y:370,w:60,h:60})];
const block=makeBlock('三项',big),pasted=instantiate(block,[],'preview',-50,-5);
assert.equal(new Set([...pasted,...big].map(p=>p.id)).size,6);
assert.ok(pasted.every(p=>p.x>=0&&p.y>=0&&p.x+p.w<=548&&p.y+p.h<=322));
const edge=translate(big,big,'detail',-200,-200).parts;
assert.equal(edge[0].x,0);assert.equal(edge[0].y,72);
assert.deepEqual(edge.map(p=>[p.x-edge[0].x,p.y-edge[0].y]),big.map(p=>[p.x-big[0].x,p.y-big[0].y]));
const spaced=alignParts(big,'x','space');
assert.deepEqual(spaced.map(p=>p.id),big.map(p=>p.id));
assert.ok(Math.abs(spaced[2].x-spaced[0].x-spaced[0].w-(spaced[1].x-spaced[2].x-spaced[2].w))<=1);
assert.deepEqual(inMarquee([...big,{...big[1],locked:true},{...big[0],hidden:true}],{x:0,y:72,w:1024,h:696}),big.map(p=>p.id));
console.log('Studio: group editing, reusable blocks, 3 template round trips, both surfaces and themes, source protection, snapping, 1600 dense layout moves, uninstall and concurrent grid updates passed.');
