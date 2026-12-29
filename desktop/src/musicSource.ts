// Read a bounded tag prefix, never the entire audio file. Support ID3v2.3/4
// front pictures and the standard FLAC PICTURE metadata block.
export async function embeddedArt(file: File): Promise<Blob | undefined> {
  const head = new Uint8Array(await file.slice(0,10).arrayBuffer());
  const uint = (b:Uint8Array,i:number,sync=false) => {
    if (i<0 || i+4>b.length) return -1;
    let n=0;
    for(let j=i;j<i+4;j++) { if(sync && b[j]>127) return -1; n=n*(sync?128:256)+b[j]; }
    return n;
  };
  if (head.length<10) return;
  const magic=String.fromCharCode(...head.slice(0,4));
  const max=5*1024*1024;
  if (magic==='fLaC') {
    for(let i=4;i<max;) {
      const h=new Uint8Array(await file.slice(i,i+4).arrayBuffer());
      if(h.length!==4)return;
      const size=(h[1]<<16)+(h[2]<<8)+h[3]; i+=4;
      if(i+size>max || i+size>file.size)return;
      if((h[0]&127)===6) {
        const pic=new Uint8Array(await file.slice(i,i+size).arrayBuffer());
        const mime=uint(pic,4),desc=uint(pic,8+mime);
        const at=32+mime+desc,bytes=uint(pic,at-4);
        if(mime<0||desc<0||bytes<=0||at+bytes>pic.length)return;
        return new Blob([pic.slice(at,at+bytes)]);
      }
      if(h[0]&128)return;
      i+=size;
    }
  }
  if(!/^ID3[\x03\x04]/.test(magic) || (head[5]&128))return;
  const v4=head[3]===4, size=uint(head,6,true);
  if(size<=0||size>max)return;
  const tags=new Uint8Array(await file.slice(10,10+size).arrayBuffer());
  for(let i=(head[5]&64)?uint(tags,0,v4)+(v4?0:4):0;i>=0 && i+10<=tags.length;) {
    const bytes=uint(tags,i+4,v4), end=i+10+bytes;
    if(bytes<=0||end>tags.length)return;
    if(String.fromCharCode(...tags.slice(i,i+4))==='APIC' && tags[i+9]===0) {
      const frame=tags.subarray(i+10,end),zero=frame.indexOf(0,1);
      if(zero<1)return;
      const step=frame[0]===1||frame[0]===2?2:1;
      for(let p=zero+2;p+step<frame.length;p+=step) if(!frame[p] && (step===1||!frame[p+1]))return new Blob([frame.slice(p+step)]);
      return;
    }
    i=end;
  }
}
export type Cover = { image:string; jpeg:string; tint:string };
export async function makeCover(source: File | undefined, audio?: File): Promise<Cover | undefined> {
  const value = source || (audio && await embeddedArt(audio));
  if (!value) return;
  const image = new Image();
  if(value.size>8*1024*1024)return;
  const sig=new Uint8Array(await value.slice(0,4).arrayBuffer());
  if(!(sig[0]===255&&sig[1]===216) && !(sig[0]===137&&sig[1]===80&&sig[2]===78&&sig[3]===71))return;
  image.src=URL.createObjectURL(value);
  try {
    await image.decode();
    const w=image.naturalWidth,h=image.naturalHeight,s=Math.min(w,h);
    if(!s||w*h>24000000)return;
    const c=document.createElement('canvas'),ctx=c.getContext('2d',{alpha:false}); if(!ctx)return;
    function draw(size:number) {
      c.width=c.height=size;
      ctx!.fillStyle='#20232a';ctx!.fillRect(0,0,size,size);
      ctx!.drawImage(image,(w-s)/2,(h-s)/2,s,s,0,0,size,size);
    }
    draw(Math.min(s,820));
    const full=c.toDataURL('image/jpeg',.91);
    draw(280);
    let jpeg=c.toDataURL('image/jpeg',.79).split(',')[1];
    if(jpeg.length>42000){draw(192);jpeg=c.toDataURL('image/jpeg',.67).split(',')[1];}
    draw(1);
    const [r,g,b]=ctx.getImageData(0,0,1,1).data;
    return {image:full, jpeg:jpeg.length<=42000?jpeg:'',tint:`rgb(${r}, ${g}, ${b})`};
  } finally { URL.revokeObjectURL(image.src); }
}
