export interface NoteTask {id:string;text:string;done:boolean}
export interface Note {id:string;title:string;body:string;kind:'note'|'checklist';color:'gray'|'blue'|'amber'|'green';pinned:boolean;archived:boolean;tasks:NoteTask[];updatedAt?:string}
export interface NotesSnapshot {schemaVersion:1;revision:number;notes:Note[];writable:boolean;warnings:string[];limits:{notes:number;tasks:number};pendingCount?:number;pendingIds?:string[]}
export type NotesAction=({type:'note.upsert';note:Note;expectedNote?:Note|null;createOnly?:boolean}|{type:'note.remove';noteId:string}|{type:'note.pin'|'note.archive';noteId:string;value:boolean}|{type:'task.toggle';noteId:string;taskId:string;done:boolean})&{expectedRevision?:number};
