import {spawn} from 'node:child_process'; import fs from 'node:fs'; import path from 'node:path';
export const sleep=ms=>new Promise(r=>setTimeout(r,ms));
export async function launch(files,{tag='ui',port=9350,settings={},args=['--new-window'],keep=false}={}){
  const exe=path.resolve('target/release/HasaraMd.exe'), dd=process.env.TEMP+'\\hmd-'+tag; fs.mkdirSync(dd,{recursive:true});
  if(!keep)fs.writeFileSync(dd+'\\settings.json',JSON.stringify({theme:'aero',mode:'dark',...settings}));
  const env={...process.env,HASARAMD_DATA_DIR:dd,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port};
  const p=spawn(exe,[...args,...files],{env,stdio:'ignore'}); let exited=false; p.on('exit',()=>exited=true); process.on('exit',()=>{if(!exited)p.kill();});
  let pg; for(let k=0;k<120&&!pg;k++){try{pg=(await(await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t=>t.url.includes('hmd.localhost'))}catch{} if(!pg)await sleep(60);}
  const ws=new WebSocket(pg.webSocketDebuggerUrl); await new Promise(r=>ws.onopen=r); let id=0; const pend=new Map(); const errors=[];
  ws.onmessage=e=>{const m=JSON.parse(e.data); if(m.id){pend.get(m.id)?.(m);pend.delete(m.id);} else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text); else if(m.method==='Runtime.consoleAPICalled'&&m.params.type==='error')errors.push(m.params.args.map(a=>a.description||a.value).join(' '));};
  const cmd=(method,params={})=>new Promise(r=>{const i=++id;pend.set(i,r);ws.send(JSON.stringify({id:i,method,params}));});
  await cmd('Runtime.enable');
  const ev=async x=>{const r=await cmd('Runtime.evaluate',{expression:x,awaitPromise:true,returnByValue:true}); if(r.result?.exceptionDetails)throw Error(x.slice(0,80)+' => '+(r.result.exceptionDetails.exception?.description||r.result.exceptionDetails.text)); return r.result?.result?.value;};
  const until=async(x,ms=8000)=>{const t=Date.now();while(Date.now()-t<ms){let v=false;try{v=await ev(x)}catch{} if(v)return true;await sleep(15);}throw Error('timeout: '+x+'\n'+errors.join('\n'));};
  const M={ctrl:2,shift:8,alt:1}, VK={enter:13,escape:27,backspace:8,tab:9,home:36,end:35,arrowdown:40,arrowup:38,f5:116};
  const key=async(combo)=>{const parts=combo.toLowerCase().split('+'),k=parts.pop();const mod=parts.reduce((a,b)=>a|M[b],0);const name={enter:'Enter',escape:'Escape',backspace:'Backspace',tab:'Tab',home:'Home',end:'End',arrowdown:'ArrowDown',arrowup:'ArrowUp',f5:'F5'}[k]||(mod&8?k.toUpperCase():k);const code=k.length===1?(/\d/.test(k)?'Digit'+k:'Key'+k.toUpperCase()):name;const vk=VK[k]||k.toUpperCase().charCodeAt(0);
    await cmd('Input.dispatchKeyEvent',{type:k==='enter'?'keyDown':'rawKeyDown',modifiers:mod,key:name,code,windowsVirtualKeyCode:vk,...(k==='enter'?{text:'\r'}:{})});await cmd('Input.dispatchKeyEvent',{type:'keyUp',modifiers:mod,key:name,code,windowsVirtualKeyCode:vk});};
  const type=t=>cmd('Input.insertText',{text:t});
  const shot=async f=>{const r=await cmd('Page.captureScreenshot',{format:'png'});fs.writeFileSync(f,Buffer.from(r.result.data,'base64'));};
  const click=async sel=>{const b=JSON.parse(await ev(`(()=>{const r=document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();return JSON.stringify([r.x+r.width/2,r.y+r.height/2,r.width])})()`));if(!b[2])throw Error('not visible '+sel);for(const type of['mousePressed','mouseReleased'])await cmd('Input.dispatchMouseEvent',{type,x:b[0],y:b[1],button:'left',clickCount:1});await sleep(30);};
  return {ev,until,key,type,shot,click,cmd,errors,p,dd,exited:()=>exited,close:()=>{ws.close();if(!exited)p.kill();}};
}
let fails=0,n=0; export const ok=(c,m,x='')=>{n++;if(!c)fails++;console.log((c?'  ok   ':'  FAIL ')+m+(c?'':'  '+x));}; export const done=()=>{console.log(`${n-fails}/${n} passed`);process.exit(fails?1:0);};
