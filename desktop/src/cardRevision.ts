import {command} from './bridge';
import type {AppState, CardManifest} from './types';

export type CardText={manifest:CardManifest;source:string;modules:Record<string,string>;revision:string};
export function readCard(id:string){return command<CardText>('get_card_source',{id});}
import {sameObject} from './equal';
/** Do not adopt someone else's edit if it raced our read-back. */
export async function savedRevision(result:AppState,id:string,source:string,files:Record<string,string>){
  const card=await readCard(id);
  const normalized=(v:string)=>v.replace(/\r\n/g,'\n');
  if(!card.revision||!sameObject(result.cards.find(c=>c.manifest.id===id)?.manifest,card.manifest)||
     normalized(card.source)!==normalized(source)||!sameObject(card.modules,Object.fromEntries(Object.entries(files).map(([k,v])=>[k,normalized(v)]))))
    throw Error('保存后卡片内容已变化，请重新打开检查。');
  return card.revision;
}
