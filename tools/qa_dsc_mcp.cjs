// Independent interop check using the official TypeScript MCP client, not the server dispatcher.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const root = path.resolve(__dirname, '..');
const sdk = path.resolve(process.argv[2] || path.join(root, '.build/mcp-sdk-client/node_modules/@modelcontextprotocol/sdk'));
const exe = path.resolve(process.argv[3] || path.join(root, '.build/target/debug/dsc.exe'));
const state = path.resolve(process.argv[4] || path.join(root, '.build/dsc-mcp-qa-' + Date.now()));
const sourceVersion=JSON.parse(fs.readFileSync(path.join(root,'desktop/package.json'),'utf8')).version;
const output = path.resolve(process.argv[5] || path.join(root, 'output/playwright/dsc'+sourceVersion.replaceAll('.','')+'/mcp'));
assert(state.startsWith(path.join(root, '.build') + path.sep), 'QA state must be inside the project build directory');
assert(fs.existsSync(exe), 'Build DSC first');
const buildReal=fs.realpathSync(path.join(root,'.build'));
let existingAncestor=state;while(!fs.existsSync(existingAncestor))existingAncestor=path.dirname(existingAncestor);
const ancestorReal=fs.realpathSync(existingAncestor);
assert(ancestorReal===buildReal||ancestorReal.startsWith(buildReal+path.sep),'QA state cannot traverse a junction outside .build');
fs.mkdirSync(state, {recursive:true}); fs.mkdirSync(output, {recursive:true});
const {Client} = require(path.join(sdk, 'dist/cjs/client/index.js'));
const {StdioClientTransport} = require(path.join(sdk, 'dist/cjs/client/stdio.js'));
const sdkVersion = JSON.parse(fs.readFileSync(path.join(sdk, 'package.json'), 'utf8')).version;
const hash = value => crypto.createHash('sha256').update(value).digest('hex');
const fileHash = name => fs.existsSync(path.join(state,name)) ? hash(fs.readFileSync(path.join(state,name))) : null;
const originalFiles = Object.fromEntries(['state.json','application.json','appearance.json','dashboards.json','printers.json','usage-config.json','native-usage/config.json','native-usage/index.json'].map(name=>[name,fileHash(name)]));
const report = {version:sourceVersion,
  at:new Date().toISOString(), sdkVersion, exe, executableSha256:hash(fs.readFileSync(exe)), state, checks:[], passed:false, cleanup:{}};
const originalRegistry=fs.existsSync(path.join(state,'extensions.json'))?JSON.parse(fs.readFileSync(path.join(state,'extensions.json'),'utf8')):null;
const originalEntries=new Map((originalRegistry?.extensions||[]).map(item=>[item.package.id,item]));
const clients=[]; const owned=[];let phase='baseline'; const keepPage=process.env.DSC_QA_KEEP_PAGE==='1';
const seed=Date.now().toString(36)+'-'+crypto.randomBytes(3).toString('hex'); const pageId='qa-mcp-page-'+seed, cardId='qa-mcp-card-'+seed;
const check=(condition,name,details={})=>{assert(condition,name);report.checks.push({name,phase,...details});console.log('PASS '+name);};
async function connect(name){
  const transport=new StdioClientTransport({command:exe,args:['--mcp'],cwd:root,stderr:'pipe',
    env:{...process.env,DSC_DATA_DIR:state,T113_DESK_DATA_DIR:state,T113_DESK_TEST_MODE:'1'}});
  let stderr=''; transport.stderr?.on('data',chunk=>stderr+=chunk.toString());
  const client=new Client({name,version:'1.0.0'},{capabilities:{}});
  clients.push({client,transport,stderr:()=>stderr}); await client.connect(transport); return client;
}
function unpack(result){
  const value=result.structuredContent || JSON.parse(result.content.filter(c=>c.type==='text').map(c=>c.text).join('\n'));
  if(result.isError)throw Error(JSON.stringify(value));
  return value;
}
async function call(client,name,args={}){return unpack(await client.callTool({name,arguments:args}));}
async function failure(client,name,args){
  try { const result=await client.callTool({name,arguments:args}); return result.isError===true; }
  catch{return true;}
}
async function readJson(client,uri){const result=await client.readResource({uri});return JSON.parse(result.contents.find(c=>typeof c.text==='string').text);}
async function current(client){return call(client,'dsc_extensions_list');}


async function verifyHistory(client,other,firstPackage){
  const itemOf=(workspace,id=pageId)=>workspace.extensions.find(item=>item.id===id);
  const packageOf=async(id=pageId)=>{const value=await readJson(client,'dsc://extensions/'+id);return value.package||value;};
  const historyOf=(id=pageId)=>call(client,'dsc_extension_history',{id});
  const snapshotOf=(id,snapshotId)=>readJson(client,`dsc://extensions/${id}/history/${snapshotId}`);
  async function rejectedRestore(args,label){
    const before=fileHash('extensions.json');
    const result=await client.callTool({name:'dsc_extension_restore',arguments:args});
    check(result.isError===true&&fileHash('extensions.json')===before,label);
  }
  let workspace=await current(client),history=await historyOf();
  const originalCurrent=await packageOf(),createdAt=itemOf(workspace).createdAt;
  const historyReadHash=fileHash('extensions.json');
  check(history.id===pageId&&history.revision===workspace.revision&&history.snapshots.length===1,
    'History lists only prior content; enable/failed saves do not create snapshots');
  const firstId=history.snapshots[0].snapshotId;
  assert.deepEqual(await snapshotOf(pageId,firstId),firstPackage);
  check(fileHash('extensions.json')===historyReadHash,'History resource reads back the exact prior package without modifying storage');
  await rejectedRestore({id:pageId,snapshotId:'missing-'+seed,expectedRevision:workspace.revision},'Unknown snapshot restore fails without changing registry bytes');
  const stale=workspace.revision;
  workspace=await call(other,'dsc_extension_set_enabled',{id:pageId,enabled:false,expectedRevision:stale});
  await rejectedRestore({id:pageId,snapshotId:firstId,expectedRevision:stale},'Stale restore cannot undo a newer enable/disable decision');
  assert.equal(itemOf(await current(client)).enabled,false);
  workspace=await call(client,'dsc_extension_restore',{id:pageId,snapshotId:firstId,expectedRevision:workspace.revision});
  assert.deepEqual(await packageOf(),firstPackage);
  check(itemOf(workspace).enabled===false&&itemOf(workspace).createdAt===createdAt,
    'Restoring exact older content preserves disabled state and original creation time');
  history=await historyOf();
  const redoId=history.snapshots[0].snapshotId;
  assert.deepEqual(await snapshotOf(pageId,redoId),originalCurrent);
  check(redoId!==firstId&&new Set(history.snapshots.map(s=>s.snapshotId)).size===history.snapshots.length,
    'Restore captures displaced content as a new uniquely identified snapshot');
  workspace=await call(client,'dsc_extension_set_enabled',{id:pageId,enabled:true,expectedRevision:workspace.revision});
  workspace=await call(client,'dsc_extension_restore',{id:pageId,snapshotId:redoId,expectedRevision:workspace.revision});
  assert.deepEqual(await packageOf(),originalCurrent);
  check(itemOf(workspace).enabled===true,'Restoring forward again preserves the current enabled state');
  const states=[structuredClone(originalCurrent)];
  for(let index=1;index<=10;index++){
    const next=structuredClone(originalCurrent);next.version='0.4.'+index;next.description='History fixture state '+index;
    next.page.widgets.find(w=>w.kind==='text').options.text='History content '+index;
    workspace=await call(client,'dsc_extension_save',{extension:next,expectedRevision:workspace.revision});
    states.push(await packageOf());
  }
  history=await historyOf();
  check(history.snapshots.length===8&&new Set(history.snapshots.map(s=>s.snapshotId)).size===8,
    'More than eight updates retain exactly the newest eight bounded snapshots');
  const historical=[];for(const entry of history.snapshots)historical.push(await snapshotOf(pageId,entry.snapshotId));
  assert.deepEqual(historical,states.slice(-9,-1).reverse());
  check(true,'Snapshot metadata and resource content remain newest-first and match every prior saved package');
  await assert.rejects(()=>snapshotOf(pageId,firstId),e=>e.code===-32002);
  await rejectedRestore({id:pageId,snapshotId:firstId,expectedRevision:workspace.revision},'Evicted snapshot cannot be read or restored and leaves registry untouched');
  const beforeToggle=history.snapshots;
  workspace=await call(client,'dsc_extension_set_enabled',{id:pageId,enabled:false,expectedRevision:workspace.revision});
  workspace=await call(client,'dsc_extension_set_enabled',{id:pageId,enabled:true,expectedRevision:workspace.revision});
  assert.deepEqual((await historyOf()).snapshots,beforeToggle);
  check(true,'Enable/disable operations preserve content history instead of filling it');
  workspace=await call(client,'dsc_extension_save',{extension:states.at(-1),expectedRevision:workspace.revision});
  assert.deepEqual((await historyOf()).snapshots,beforeToggle);
  check(true,'Saving identical content does not create a redundant history snapshot');
  const originalCard=await packageOf(cardId),card=structuredClone(originalCard);
  card.description='Changed device-card history fixture';card.card.source+='\n-- history fixture\n';
  workspace=await call(client,'dsc_extension_save',{extension:card,expectedRevision:workspace.revision});
  const cardHistory=await historyOf(cardId);assert.equal(cardHistory.snapshots.length,1);
  workspace=await call(client,'dsc_extension_restore',{id:cardId,snapshotId:cardHistory.snapshots[0].snapshotId,expectedRevision:workspace.revision});
  assert.deepEqual(await packageOf(cardId),originalCard);
  check(itemOf(workspace,cardId).enabled===false,'Device-card history restores exact Lua content without enabling or deploying it');
  // Leave the optional kept test page exactly as it was after the original baseline workflow.
  workspace=await call(client,'dsc_extension_save',{extension:originalCurrent,expectedRevision:workspace.revision});
  assert.deepEqual(await packageOf(),originalCurrent);assert.equal(itemOf(workspace).enabled,true);
  check(Object.entries(originalFiles).every(([name,before])=>fileHash(name)===before),
    'History workflow changes only its owned extension packages, not app/device/usage configuration');
}

(async()=>{
  let client;
  try {
    client=await connect('dsc-official-sdk-qa');
    check(client.getServerVersion()?.name==='DSC','Official SDK initializes the DSC stdio server', {server:client.getServerVersion()});
    const names=(await client.listTools()).tools.map(t=>t.name);
    const required=['dsc_capabilities','dsc_extensions_list','dsc_template_get','dsc_extension_validate','dsc_extension_preview','dsc_extension_save','dsc_extension_set_enabled','dsc_extension_remove','dsc_extension_history','dsc_extension_restore','dsc_sidebar_set','dsc_sidebar_reset'];
    check(required.every(n=>names.includes(n)),'All declared authoring tools are discoverable',{tools:names});
    const capabilities=await call(client,'dsc_capabilities');
    check(capabilities.packageKinds.includes('desktop.page')&&capabilities.packageKinds.includes('device.card'),'Both runtime targets and limits are discoverable');
    const resources=(await client.listResources()).resources;
    check(resources.some(r=>r.uri==='dsc://schemas/extension-package-v1'),'Package schema is a discoverable resource');
    const schema=await readJson(client,'dsc://schemas/extension-package-v1');
    fs.writeFileSync(path.join(output,'extension-package.schema.json'),JSON.stringify(schema,null,2)+'\n');
    check(schema.type==='object'||schema.oneOf||schema.$defs,'Exported package schema is machine readable');
    const prompts=await client.listPrompts();
    const promptName=prompts.prompts[0]?.name;
    const prompt=await client.getPrompt({name:promptName,arguments:{goal:'Create a clock and notes page',kind:'desktop.page'}});
    check(prompt.messages.length>0,'Authoring prompt can be retrieved with a design brief');
    const draft=await call(client,'dsc_template_get',{kind:'desktop.page',id:pageId,name:'MCP 创建的示例页面'});
    check(draft.kind==='desktop.page'&&draft.id===pageId,'Template produces a valid package without installing it');
    const page=JSON.parse(fs.readFileSync(path.join(root,'examples/extensions/studio-overview.dsc.json'),'utf8'));
    page.id=pageId;page.name='MCP 创建的示例页面';page.page.id=pageId;page.page.name=page.name;
    page.page.widgets.find(w=>w.kind==='text').options.text='官方 MCP 客户端创建的验收页面 · 示例内容';
    check((await call(client,'dsc_extension_validate',{extension:page})).ok,'Desktop example passes the native extension validator');
    const preview=await call(client,'dsc_extension_preview',{extension:page,theme:'dark',width:960,height:640});
    check(preview.ok&&preview.sample&&preview.page&&preview.svg?.startsWith('<svg'),'Desktop preview returns a synthetic layout and safe SVG');
    fs.writeFileSync(path.join(output,'page-preview.svg'),preview.svg);
    const markup=structuredClone(page);markup.name='<script>bad()</script>';markup.page.name=markup.name;markup.page.widgets[0].title=markup.name;
    const escaped=await call(client,'dsc_extension_preview',{extension:markup});
    check(!escaped.svg.includes('<script>'),'Preview treats package titles as text, not active markup');
    let workspace=await current(client);
    assert(!workspace.extensions.some(e=>e.id===pageId));
    const expectedGrowth=(Buffer.byteLength(JSON.stringify(page))+2048)*10+(fs.statSync(path.join(root,'examples/extensions/counter-card.dsc.json')).size+2048)*4+65536;
    const existingBytes=fs.existsSync(path.join(state,'extensions.json'))?fs.statSync(path.join(state,'extensions.json')).size:0;
    assert(existingBytes+expectedGrowth<capabilities.limits.maxWorkspaceBytes,'Use a fresh QA profile: history tests need enough room to avoid evicting unrelated history');
    owned.push(pageId);
    workspace=await call(client,'dsc_extension_save',{extension:page,expectedRevision:workspace.revision});
    check(workspace.extensions.find(e=>e.id===pageId)?.enabled===false,'A newly saved package is registered and disabled');
    workspace=await call(client,'dsc_extension_set_enabled',{id:pageId,enabled:true,expectedRevision:workspace.revision});
    check(workspace.extensions.find(e=>e.id===pageId)?.enabled===true,'Explicit enable updates the registry');
    const resource=await readJson(client,'dsc://extensions/'+pageId);
    check((resource.package||resource).id===pageId,'Per-package resource reads back the saved interface');
    const other=await connect('dsc-conflict-qa');
    const stale=workspace.revision;
    page.description='Edited through the second official MCP client.';
    workspace=await call(other,'dsc_extension_save',{extension:page,expectedRevision:stale});
    check(await failure(client,'dsc_extension_set_enabled',{id:pageId,enabled:false,expectedRevision:stale}),'Stale concurrent writes are rejected');
    const afterConflict=await current(client);
    check(afterConflict.revision===workspace.revision&&afterConflict.extensions.find(e=>e.id===pageId).enabled,'Conflicting writer does not overwrite the accepted version');
    const bad=structuredClone(page);bad.page.widgets[1].layout=structuredClone(bad.page.widgets[0].layout);
    const beforeBad=fileHash('extensions.json');
    check(await failure(client,'dsc_extension_save',{extension:bad,expectedRevision:workspace.revision}),'Overlapping desktop layouts cannot be persisted');
    check(fileHash('extensions.json')===beforeBad,'Invalid package preserves the exact registry bytes');
    const card=JSON.parse(fs.readFileSync(path.join(root,'examples/extensions/counter-card.dsc.json'),'utf8'));
    card.id=cardId;card.card.manifest.id=cardId;
    const cardPreview=await call(client,'dsc_extension_preview',{extension:card,theme:'light',width:640,height:480});
    check(cardPreview.ok&&cardPreview.sample&&cardPreview.scene?.nodes.length===3,'Device example executes in the real Lua preview sandbox');
    fs.writeFileSync(path.join(output,'card-preview.svg'),cardPreview.svg);
    const looping=structuredClone(card);looping.card.source='while true do end';
    check(await failure(client,'dsc_extension_validate',{extension:looping}),'Unbounded Lua is stopped by the execution budget');
    workspace=await current(client);
    owned.push(cardId);
    workspace=await call(client,'dsc_extension_save',{extension:card,expectedRevision:workspace.revision});
    check(workspace.extensions.some(e=>e.id===cardId&&e.kind==='device.card'),'Device package saves separately from hardware deployment');
    phase='modules';
    const sampleRoot=path.join(root,'examples/modular-day');
    const sampleSource=f=>fs.readFileSync(path.join(sampleRoot,f),'utf8');
    const manifest=JSON.parse(sampleSource('manifest.json'));
    const modules=Object.fromEntries(['day','palette','views.preview','views.detail'].map(key=>[key,sampleSource('modules/'+key.replaceAll('.','/')+'.lua')]));
    const day={...card,id:manifest.id,name:manifest.name,card:{manifest,source:sampleSource('card.lua'),modules}};
    check((await call(client,'dsc_extension_validate',{extension:day})).ok,'Five-file day example validates both declared views');
    for(const surface of ['preview','detail']){
      const view=await call(client,'dsc_extension_preview',{extension:day,surface,theme:surface==='detail'?'dark':'light',width:800,height:600});
      check(view.ok&&view.scene.nodes.some(n=>n.text==='12:00')&&view.scene.nodes.some(n=>n.id==='left')===(surface==='detail'),'Explicit '+surface+' selects the correct view at identical dimensions');
      fs.writeFileSync(path.join(output,`day-${surface}.svg`),view.svg);
    }
    modules['views.detail']='return function(ctx) error("detail-only") end';
    check(await failure(client,'dsc_extension_validate',{extension:day}),'A broken detail render cannot hide behind a valid preview');
    const modular=structuredClone(card);
    modular.card.modules={'views.counter':modular.card.source,'views.main':'return require(\'views.counter\')'};
    modular.card.source='return require("views.main")';
    const rendered=await call(client,'dsc_extension_preview',{extension:modular,theme:'light',width:640,height:480});
    check(rendered.ok&&rendered.scene?.nodes.length===3,'Nested local modules execute in the installed Lua sandbox');
    modular.card.modules['views.counter']='return require("views.main")';
    check(await failure(client,'dsc_extension_validate',{extension:modular}),'Circular local dependencies are rejected');
    phase='baseline';
    let uriRejected=false;try{await client.readResource({uri:'file:///C:/Windows/win.ini'});}catch{uriRejected=true;}
    check(uriRejected,'Resources do not expose arbitrary filesystem paths');
    check(Object.entries(originalFiles).every(([name,before])=>fileHash(name)===before),'MCP authoring leaves unrelated application state and settings unchanged');
    assert.equal(report.checks.filter(c=>c.phase==='baseline').length,22,'Keep all original 22 acceptance checks');
    phase='history';
    await verifyHistory(client,other,resource.package||resource);
    phase='sidebar';
    const fixture=JSON.parse(fs.readFileSync(path.join(root,'examples/extensions/print-desk.dsc.json'),'utf8'));
    check((await call(client,'dsc_extension_validate',{extension:fixture})).ok,'Printer workbench example passes the installed MCP validator');
    const sampleBoard=await call(client,'dsc_extension_preview',{extension:fixture,theme:'light',width:1100,height:640});
    check(sampleBoard.ok&&sampleBoard.sample&&sampleBoard.svg?.startsWith('<svg'),'Printer workbench renders a complete desktop preview');
    fs.writeFileSync(path.join(output,'print-desk.svg'),sampleBoard.svg);
    const sidebar={label:'打印工作台',after:'printers',icon:'Printer3D',order:1,shortcuts:['printers','device-status']};
    const savedPage=async()=>{const r=await readJson(other,'dsc://extensions/'+pageId);return r.package||r;};
    const before=await savedPage();
    workspace=await current(client);
    const request={id:pageId,sidebar,expectedRevision:workspace.revision};
    workspace=await call(client,'dsc_sidebar_set',request);
    const placed=await savedPage();
    check(placed.sidebar?.after==='printers'&&placed.sidebar.icon==='Printer3D'&&placed.sidebar.shortcuts[0]==='printers','Second process reads the printer shortcut after sidebar update');
    check(await failure(other,'dsc_sidebar_set',request),'Concurrent sidebar edits honor revision checks');
    check(await failure(other,'dsc_sidebar_set',{...request,id:cardId,expectedRevision:workspace.revision}),'Cards cannot claim desktop navigation');
    workspace=await call(client,'dsc_sidebar_reset',{id:pageId,expectedRevision:workspace.revision});
    const reset=await savedPage();
    check(!reset.sidebar&&JSON.stringify(reset.page)===JSON.stringify(before.page),'Reset keeps page content');
    phase='metadata';
    check(client.getServerVersion()?.version===sourceVersion,'Running MCP binary version matches the current source release');
    report.keptPageId=keepPage?pageId:null;
    report.passed=true;
  } catch(error){report.error=String(error.stack||error);console.error(report.error);process.exitCode=1;}
  finally {
    if(client){
      for(const id of owned.reverse()){
        if(keepPage&&report.passed&&id===pageId)continue;
        try{const ws=await current(client);if(ws.extensions.some(e=>e.id===id))await call(client,'dsc_extension_remove',{id,expectedRevision:ws.revision});report.cleanup[id]=true;}
        catch(error){report.cleanup[id]=String(error);report.passed=false;process.exitCode=1;}
      }
    }
    try {
      const after=fs.existsSync(path.join(state,'extensions.json'))?JSON.parse(fs.readFileSync(path.join(state,'extensions.json'),'utf8')):null;
      const entries=new Map((after?.extensions||[]).map(item=>[item.package.id,item]));
      for(const [id,item] of originalEntries)assert.deepEqual(entries.get(id),item,'Unrelated installed package/history must remain unchanged: '+id);
      for(const id of owned)if(!(keepPage&&report.passed&&id===pageId))assert(!entries.has(id),'Owned test package and history were removed: '+id);
      assert(Object.entries(originalFiles).every(([name,before])=>fileHash(name)===before),'Unrelated application files remained unchanged through history/restore');
      report.cleanup.unrelatedEntriesPreserved=true;
    }catch(error){report.cleanup.integrityError=String(error);report.passed=false;process.exitCode=1;}
    for(const item of clients.reverse())try{await item.client.close();}catch{}
    report.stderr=clients.map(c=>c.stderr()).filter(Boolean);
    fs.writeFileSync(path.join(output,'official-sdk-report.json'),JSON.stringify(report,null,2)+'\n');
    console.log(JSON.stringify({passed:report.passed,checks:report.checks.length,baselineChecks:report.checks.filter(c=>c.phase==='baseline').length,historyChecks:report.checks.filter(c=>c.phase==='history').length,keptPageId:report.keptPageId,output}));
  }
})();
