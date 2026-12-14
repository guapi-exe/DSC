import type {PrinterRecord} from './printers';
export type Region='cn'|'global';
/** Only display fields cross IPC. Cloud credentials never travel to a card or the screen. */
export interface CloudView {region:Region|null;message:string;printers:PrinterRecord[]}
export type CloudOp={action:'view'|'refresh'|'logout'}|{action:'sendCode';region:Region;account:string}|{action:'login';region:Region;account:string;code:string;remember:boolean};
