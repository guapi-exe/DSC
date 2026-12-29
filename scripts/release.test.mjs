import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, copyFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { spawnSync } from 'node:child_process';

function fixture(t, tag, signed) {
  const base = mkdtempSync(join(tmpdir(), 'dsc-release-'));
  t.after(() => rmSync(base,{recursive:true,force:true}));
  for (const f of ['scripts/release.mjs','tools/DSC-USB.html','desktop/package.json','desktop/package-lock.json',
      'desktop/src-tauri/tauri.conf.json','desktop/src-tauri/Cargo.toml','desktop/src-tauri/Cargo.lock']) {
    const dest=join(base,f);
    mkdirSync(dirname(dest),{recursive:true});
    copyFileSync(new URL('../'+f,import.meta.url),dest);
  }
  const env={...process.env,CARGO_TARGET_DIR:join(base,'target'),GITHUB_REF_NAME:tag,TAURI_SIGNING_PRIVATE_KEY:signed?'mock':'',
    TAURI_SIGNING_PUBLIC_KEY:signed?Buffer.from('untrusted comment: fixture').toString('base64'):''};
  function run(...args){return spawnSync(process.execPath,['scripts/release.mjs',...args],{env,cwd:base,encoding:'utf8'});}
  const read=f=>readFileSync(join(base,f),'utf8');
  return {base,run,read};
}
for(const signed of [true,false]) test('matrix release; signed = '+signed,t=>{
  const v=signed?'1.2.3':'1.2.3-beta.1';
  const {base,run,read}=fixture(t,'v'+v,signed);
  const prep=run('prepare');
  assert.equal(prep.status,0,prep.stderr);
  assert.equal(JSON.parse(read('desktop/package-lock.json')).packages[''].version,v);
  assert(read('desktop/src-tauri/Cargo.lock').replaceAll('\r','').includes('name = "t113-desk"\nversion = "'+v+'"'));
  mkdirSync(join(base,'out'));
  assert.notEqual(run('aggregate','out').status,0);
  for (const file of ['windows-x86_64.exe','linux-x86_64.AppImage','linux-x86_64.deb',
      ...['x86_64','aarch64'].flatMap(arch=>['.dmg',...(signed?['.app.tar.gz']:[])].map(ext=>'darwin-'+arch+ext))]) {
    const path=join(base,'out','DSC-'+v+'-'+file);
    writeFileSync(path,file);
    if(signed && !/\.(dmg|deb)$/.test(file)) writeFileSync(path+'.sig','A'.repeat(96));
  }
  if (signed) {
    assert.notEqual(run('aggregate','out').status,0,'stable tag requires the Android package');
    writeFileSync(join(base,'out',`DSC-${v}-android-universal.apk`),'signed-apk-fixture');
  }
  const result=run('aggregate','out');
  assert.equal(result.status,0,result.stderr);
  assert.equal(read('out/DSC-USB.html'),read('tools/DSC-USB.html'));
  assert.match(read('out/SHA256SUMS'),/^[a-f0-9]{64}  DSC-USB\.html$/m);
  assert.equal(read('out/SHA256SUMS').trim().split('\n').length,signed?14:6);
  if(signed){
    const feed=JSON.parse(read('out/latest.json'));
    assert.equal(Object.keys(feed.platforms).length,4);
    assert(feed.platforms['darwin-aarch64'].url.endsWith('/v1.2.3/DSC-1.2.3-darwin-aarch64.app.tar.gz'));
  } else assert.throws(()=>read('out/latest.json'));
});
test('main installers use the source version, include checksums and never make an update feed',t=>{
  const {base,run,read}=fixture(t,'main',false);
  const version=JSON.parse(read('desktop/src-tauri/tauri.conf.json')).version;
  const platform={win32:'windows',linux:'linux',darwin:'darwin'}[process.platform]+'-'+(process.arch==='arm64'?'aarch64':'x86_64');
  const bundles={win32:['nsis/demo-setup.exe'],darwin:['dmg/demo.dmg'],linux:['deb/demo.deb','appimage/demo.AppImage']}[process.platform];
  for(const name of bundles){
    const file=join(base,'target/release/bundle',name);
    mkdirSync(dirname(file),{recursive:true});
    writeFileSync(file,'abc');
  }
  const check=run('collect-test',platform,'out');
  assert.equal(check.status,0,check.stderr);
  const sums=read('out/SHA256SUMS').trim().split('\n');
  assert.equal(sums.length,bundles.length);
  for(const name of bundles) {
    const dest='DSC-'+version+'-'+platform+name.slice(name.lastIndexOf('.'));
    assert(sums.includes('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  '+dest));
  }
  assert.throws(()=>read('out/latest.json'));
  assert.notEqual(run('collect',platform,'out').status,0);
});
test('invalid tag cannot become a filename',t=>{
  assert.notEqual(fixture(t,'v1.2.3/invalid',false).run('prepare').status,0);
});
