import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { androidVersion, checkSigner, checkPackage, signAndroid } from './sign-android.mjs';
import { validateApple, verifyIdentity, signMac } from './sign-macos.mjs';

test('Android: monotonic versions, no preview or out-of-range identifiers', () => {
  for (const tag of ['v0.9.3-preview.1','v1.1000.0','v1.0.0001','v2100.0.0','../x']) assert.throws(()=>androidVersion(tag));
  assert(androidVersion('v0.999.999').code < androidVersion('v1.0.0').code);
  const v=androidVersion('v1.2.3');
  const data=`package: name='top.mcschematic.dsc_mobile' versionCode='1002004' versionName='1.2.3'\nnative-code: 'armeabi-v7a' 'arm64-v8a' 'x86_64'`;
  checkPackage(data,v);
  for(const s of [data.replace('mobile','mobile.preview'),data.replace('x86_64','x86'),data+'\napplication-debuggable',data.replace('1002004','3')]) assert.throws(()=>checkPackage(s,v));
  assert.throws(()=>signAndroid('unsigned','out',{GITHUB_REF_NAME:'v1.2.3',DSC_ANDROID_CERT_SHA256:'ac'.repeat(32)}),/Missing DSC_ANDROID_KEYSTORE/);
});
test('Android: check pinned release signer and APK signing scheme',()=>{
  const pin='f2'.repeat(32);
  const output=`Verified using v2 scheme (APK Signature Scheme v2): true\nSigner #1 certificate DN: CN=DSC\nSigner #1 certificate SHA-256 digest: ${pin}`;
  checkSigner(output,Array(32).fill('F2').join(':'));
  assert.throws(()=>checkSigner(output,'ab'.repeat(32)),/mismatch/);
  assert.throws(()=>checkSigner(output.replace('CN=DSC','CN=Android Debug'),pin),/Debug/);
  assert.throws(()=>checkSigner(output+'\n'+output.replaceAll('#1','#2'),pin),/one APK signer/);
  assert.throws(()=>checkSigner(output.replace(': true',': false'),pin),/v2 or v3/);
});
const team='ABCD123456';
const apple={GITHUB_REF_NAME:'v1.2.3',APPLE_TEAM_ID:team,APPLE_SIGNING_IDENTITY:`Developer ID Application: DSC (${team})`,APPLE_API_KEY:'KEY0000001',APPLE_API_ISSUER:'11111111-1111-1111-1111-111111111111',APPLE_API_PRIVATE_KEY_BASE64:Buffer.from('-----BEGIN PRIVATE KEY-----\nfixture').toString('base64'),APPLE_CERTIFICATE:'c2FtcGxl',APPLE_CERTIFICATE_PASSWORD:'fixture'};
const report=`Identifier=io.t113.desk\nflags=0x10000(runtime)\nAuthority=${apple.APPLE_SIGNING_IDENTITY}\nTeamIdentifier=${team}\nTimestamp=Dec 1`;
test('macOS: reject wrong team, development signing, missing key, ID or hardened runtime',()=>{
  for(const options of [{APPLE_TEAM_ID:'AAAA123456'},{APPLE_API_PRIVATE_KEY_BASE64:''},{APPLE_SIGNING_IDENTITY:`Apple Development: Test (${team})`},{GITHUB_REF_NAME:'v0.1.0-test'}]) assert.throws(()=>validateApple({...apple,...options}));
  verifyIdentity(report,apple,true);
  for(const value of ['TeamIdentifier','Timestamp','runtime','io.t113.desk','Authority']) assert.throws(()=>verifyIdentity(report.replace(value,''),apple,true));
});
for(const fail of ['', 'sender','bundle','notarytool','staple','spctl']) test(`macOS flow: ${fail||'accepted'} and cleanup`,t=>{
  const dir=mkdtempSync(join(tmpdir(),'dsc-mac-test-'));
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const base=join(dir,'release','bundle');
  mkdirSync(join(base,'macos','DSC.app'),{recursive:true});
  mkdirSync(join(base,'dmg'),{recursive:true});
  writeFileSync(join(base,'dmg','DSC.dmg'),'fixture');
  let kc,api,inner=false,restore=false,deleted=false,assess=0,stapled=0;
  const fake=(bin,args,env)=>{
    assert(!env.APPLE_CERTIFICATE_PASSWORD && !env.APPLE_API_PRIVATE_KEY_BASE64);
    if(bin==='security'){
      if(args[0]==='list-keychains'){
        if(!args.includes('-s')) return '    "/Users/Test User/login.keychain-db"\n';
        if(args.length===5 && args[4]==='/Users/Test User/login.keychain-db')restore=true;
      }
      if(args[0]==='create-keychain') kc=args.at(-1);
      if(args[0]==='delete-keychain' && args[1]===kc)deleted=true;
      if(args[0]==='find-identity')return `    1) hash "${apple.APPLE_SIGNING_IDENTITY}"`;
    }
    if(bin==='python'){
      assert(args[2].endsWith('verify-unix-streaming.py'));
      assert.deepEqual(args.slice(3),['sign','--identity',apple.APPLE_SIGNING_IDENTITY]);
      assert(!Object.keys(env).some(name=>/^(APPLE_|TAURI_SIGNING_)/.test(name)));
      if(fail==='sender')throw Error(fail);
      inner=true;
    }
    if(bin==='npm'){
      assert(inner);
      api=env.APPLE_API_KEY_PATH; assert(existsSync(api));
      if (fail==='bundle')throw Error(fail);
    }
    if(bin==='codesign')return report;
    if(bin==='xcrun' && args[0]==='notarytool')return JSON.stringify({status:fail==='notarytool'?'Invalid':'Accepted'});
    if(bin==='xcrun' && args[1]==='staple'){stapled++;if(fail==='staple')throw Error(fail);}
    if(bin==='spctl'){assess++;if(fail==='spctl')throw Error(fail);}
    return '';
  };
  const build=()=>signMac({...apple,RUNNER_TEMP:dir,CARGO_TARGET_DIR:dir},fake);
  if(fail)assert.throws(build,fail==='notarytool'?/Apple rejected/:new RegExp(fail));
  else {build();assert.equal(assess,2);assert.equal(stapled,1);}
  if(fail==='notarytool')assert.equal(stapled,0);
  if (fail==='sender') assert(!api);
  else assert(api && !existsSync(api));
  assert(restore && deleted);
});
