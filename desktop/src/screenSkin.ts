import type {ScreenAppearance} from '../../protocol/types';

export const defaultAppearance:ScreenAppearance={accent:'',tint:'',wallpaper:'',shade:48,motion:'fluid',radius:20};
export const palettes=[
  {name:'原色',accent:'',tint:''},
  {name:'松石',accent:'#57b89d',tint:'#307863'},
  {name:'深海',accent:'#659de2',tint:'#354f84'},
  {name:'陶土',accent:'#dc8a63',tint:'#93533d'},
  {name:'藤紫',accent:'#a68ada',tint:'#63547d'},
] as const;

// Same integer interpolation and contrast guard as device/src/home_skin.inc.
export function homePalette(light:boolean,a:ScreenAppearance){
  const rgb=(hex:string)=>[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16));
  function mix(origin:string,target:string,pct:number){
    if(!target)return origin;
    const t=rgb(target);
    return '#'+rgb(origin).map((x,i)=>Math.floor((x*(100-pct)+t[i]*pct+50)/100).toString(16).padStart(2,'0')).join('');
  }
  const accent=a.accent||(light?'#217c70':'#8bd7c3');
  const [r,g,b]=rgb(accent);const luma=Math.floor((299*r+587*g+114*b)/1000);
  const amt=Math.floor(light?(luma>112?(luma-112)*100/luma:0):(luma<170?(170-luma)*100/(255-luma):0));
  return {focus:mix(accent,light?'#000000':'#ffffff',amt),page:mix(light?'#f5f5f7':'#1a1a1d',a.tint,light?14:16),
    paper:mix(light?'#ffffff':'#232327',a.tint,light?3:5),ink:light?'#202124':'#f4f4f5',dock:mix(light?'#ffffff':'#141416',a.tint,light?4:8)};
}

// Local decode and cover crop: the source filename, EXIF, and original image
// never cross the device boundary. An opaque base also handles transparent PNGs.
export async function prepareWallpaper(file:File):Promise<string>{
  if(!['image/jpeg','image/png','image/webp'].includes(file.type)||file.size>16*1024*1024||!file.size)
    throw new Error('请选择 16 MB 以内的 JPG、PNG 或 WebP 图片');
  const src=URL.createObjectURL(file);
  try{
    const image=new Image();image.src=src;
    try{await image.decode();}catch{throw new Error('图片无法打开，请换一张试试');}
    const w=image.naturalWidth,h=image.naturalHeight;
    if(!w||!h||w*h>40e6)throw new Error('图片分辨率过大，请先缩小到 4000 万像素以内');
    const sw=Math.min(w,h*4/3),sh=sw*3/4;
    const canvas=document.createElement('canvas');
    for(const width of [1024,832,640,480]){
      canvas.width=width;canvas.height=width*3/4;
      const g=canvas.getContext('2d',{alpha:false});if(!g)throw new Error('无法处理图片');
      g.fillStyle='#1a1a1d';g.fillRect(0,0,width,canvas.height);
      g.imageSmoothingQuality='high';g.drawImage(image,(w-sw)/2,(h-sh)/2,sw,sh,0,0,width,canvas.height);
      for(const quality of [.87,.76,.64,.50]){
        const data=canvas.toDataURL('image/jpeg',quality);
        if(data.startsWith('data:image/jpeg;base64,')&&data.length-23<=131072)return data.slice(23);
      }
    }
    throw new Error('无法压缩到屏幕可用的大小');
  }finally{URL.revokeObjectURL(src);}
}
