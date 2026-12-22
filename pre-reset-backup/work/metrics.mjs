import { spawn } from 'node:child_process';
import { rm } from 'node:fs/promises';
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const port=9223, endpoint=`http://127.0.0.1:${port}`, profile='/tmp/kacx-cdp-inspect';
await rm(profile,{recursive:true,force:true});
const chrome=spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',['--headless=new','--disable-gpu','--hide-scrollbars','--no-first-run','--no-default-browser-check',`--remote-debugging-port=${port}`,`--user-data-dir=${profile}`,'about:blank'],{stdio:'ignore'});
for(let i=0;i<80;i++){try{const r=await fetch(`${endpoint}/json/version`);if(r.ok)break}catch{} await sleep(100)}
const tab=await (await fetch(`${endpoint}/json/new?about:blank`,{method:'PUT'})).json();
const ws=new WebSocket(tab.webSocketDebuggerUrl);await new Promise((res,rej)=>{ws.addEventListener('open',res,{once:true});ws.addEventListener('error',rej,{once:true})});
let id=0;const pending=new Map();ws.addEventListener('message',e=>{const m=JSON.parse(String(e.data));if(m.id){const p=pending.get(m.id);pending.delete(m.id);m.error?p.reject(new Error(m.error.message)):p.resolve(m.result)}});
const send=(method,params={})=>new Promise((resolve,reject)=>{const i=++id;pending.set(i,{resolve,reject});ws.send(JSON.stringify({id:i,method,params}))});
await send('Page.enable');await send('Runtime.enable');
await send('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:2,mobile:true,screenWidth:390,screenHeight:844});
const selectors={
wallet:['.screen--wallet .topbar','.avatar-button','.topbar__title','.currency-pill','.balance-label','.balance-amount','.wallet-actions','.masked-card','.card-tiles','.add-account','.grab-handle','.sheet--wallet','.tray--wallet','.tray-header','.tx-card','.dock','.nav-capsule','.dock-companion','.toast'],
ai:['.screen--ai .sheet--ai','.ai-stage','.ai-orb','.ai-orb-label','.thinking','.suggestions','.suggest-card','.suggest-label','.suggest-hero','.suggest-footer','.chat-card','.chat-question','.chat-time','.composer','.composer-add','.send-button','.grab-handle','.tray--ai','.dock','.nav-capsule','.ai-chip'],
activity:['.screen--activity .topbar','.topbar__title','.search-button','.spend-card','.spend-title','.spend-sub','.spend-amount','.spend-visual','.spend-gain','.spend-caption','.filter-pill','.section-heading','.activity-grid','.activity-card','.coffee-card','.sheet--activity','.tray--activity','.tray-header--activity','.sent-card','.dock','.dock-companion']};
for (const screen of Object.keys(selectors)) {
 await send('Page.navigate',{url:`http://127.0.0.1:8000/?preview=1&freeze=1&m=${screen}#${screen}`});
 await sleep(1200);
 const res=await send('Runtime.evaluate',{expression:`(() => { const out={}; for (const s of ${JSON.stringify(selectors[screen])}) { const el=document.querySelector(s); if(!el){out[s]=null;continue;} const r=el.getBoundingClientRect(); const cs=getComputedStyle(el); out[s]={x:+r.x.toFixed(1),y:+r.y.toFixed(1),w:+r.width.toFixed(1),h:+r.height.toFixed(1),fs:cs.fontSize,color:cs.color,opacity:cs.opacity}; } out['inner']=[innerWidth,innerHeight,devicePixelRatio]; return out; })()`,returnByValue:true});
 console.log('\n###',screen);for(const [k,v] of Object.entries(res.result.value)) console.log(k,JSON.stringify(v));
}
ws.close();chrome.kill('SIGTERM');await sleep(200);spawn('pkill',['-f',`user-data-dir=${profile}`],{stdio:'ignore'}).unref();
