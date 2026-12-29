// Package a clean, staged Windows build. No registration, certificate creation or signing here.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, rmdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const [staged,output,version,publisher,tool='MakeAppx.exe']=process.argv.slice(2);
if (process.platform!=='win32'||!staged||!output?.endsWith('.msix')||!/^\d+\.\d+\.\d+\.\d+$/.test(version)||!publisher?.startsWith('CN=')) {
  throw Error('Usage: node scripts/package-notifications.mjs STAGED_FOLDER OUTPUT.msix 0.0.0.1 "CN=publisher" [path to MakeAppx.exe]');
}
const root=resolve(staged), destination=resolve(output);
if(existsSync(destination)||!statSync(join(root,'DSC.exe')).isFile()||!relative(root,destination).startsWith('..'))throw Error('Select a new output file outside the staged DSC folder');
const icons=fileURLToPath(new URL('../desktop/src-tauri/icons/',import.meta.url));
const files=[];
function add(file,target){
  if(/["\r\n]/.test(file+target))throw Error('Invalid mapping');
  files.push(`"${file}" "${target}"`);
}
function collect(dir){
  for(const item of readdirSync(dir,{withFileTypes:true})){
    const file=join(dir,item.name);
    if(item.isSymbolicLink()||/\.(key|pfx|env|db|pdb|dscbackup|pem)$/i.test(item.name))throw Error('Private or linked item in staging folder');
    if(item.isDirectory())collect(file);
    else if(item.isFile())add(file,relative(root,file));
    else throw Error('Not a regular file');
  }
}
collect(root);
const escaped=publisher.replaceAll('&','&amp;').replaceAll('"','&quot;').replaceAll('<','&lt;').replaceAll('>','&gt;');
const dir=mkdtempSync(join(dirname(destination),'dsc-msix-'));
try{
  const manifest=join(dir,'AppxManifest.xml');
  writeFileSync(manifest,`<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
 xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
 xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
 xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
 IgnorableNamespaces="uap uap3 rescap">
 <Identity Name="DSC.Desktop" Version="${version}" ProcessorArchitecture="x64" Publisher="${escaped}" />
 <Properties><DisplayName>DSC</DisplayName><PublisherDisplayName>DSC</PublisherDisplayName><Logo>Assets\\DSC.png</Logo></Properties>
 <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.22621.0"/></Dependencies>
 <Resources><Resource Language="zh-CN"/></Resources>
 <Applications>
  <Application Id="DSC" Executable="DSC.exe" EntryPoint="Windows.FullTrustApplication">
   <uap:VisualElements DisplayName="DSC" Description="DSC 桌面屏" BackgroundColor="transparent" Square150x150Logo="Assets\\DSC.png" Square44x44Logo="Assets\\DSC-small.png"/>
  </Application>
 </Applications>
 <Capabilities>
  <uap3:Capability Name="userNotificationListener"/>
  <rescap:Capability Name="runFullTrust"/>
 </Capabilities>
</Package>`);
  add(manifest,'AppxManifest.xml');add(join(icons,'128x128@2x.png'),'Assets\\DSC.png');add(join(icons,'64x64.png'),'Assets\\DSC-small.png');
  const map=join(dir,'files.txt');writeFileSync(map,'\ufeff[Files]\r\n'+files.join('\r\n')+'\r\n','utf16le');
  const result=spawnSync(tool,['pack','/f',map,'/p',destination,'/no'],{windowsHide:true,stdio:'inherit'});
  if(result.error)throw result.error;
  if(result.status!==0)throw Error('Windows SDK packaging failed');
}finally{
  // Only the two generated metadata files are disposable.
  for(const name of ['AppxManifest.xml','files.txt'])rmSync(join(dir,name),{force:true});
  rmdirSync(dir);
}
