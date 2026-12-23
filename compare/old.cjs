// Launches the ORIGINAL built app under Xvfb: folder open -> usable, navigation latency, memory.
const {_electron}=require('playwright'),fs=require('fs'),path=require('path'),os=require('os');
const [,,base,dir,cap]=process.argv;(async()=>{
const cwd=fs.mkdtempSync(path.join(path.dirname(base),'cwd-'));
fs.writeFileSync(cwd+'/config.json',JSON.stringify({workspaces:[{id:'default',name:'Default',dir}],activeWorkspaceId:'default'}));
fs.writeFileSync(cwd+'/tags.ta',JSON.stringify({tags:Array.from({length:40},(_,i)=>({name:'tag'+i})),groups:[],version:2}));
const t=Date.now(),lim=+cap*1000;let app;
app=await _electron.launch({executablePath:base+'/node_modules/electron/dist/electron.exe',args:[base,'--current'],cwd,timeout:30000});
const p=await app.firstWindow();let dead=null;p.on('crash',()=>dead='RENDERER CRASHED');
const r={dir:path.basename(dir)};r.window_ms=Date.now()-t;
const n=await p.waitForFunction(()=>{const e=document.querySelector('header aside');const m=e&&+e.children[1].textContent;return m||0},null,{timeout:lim,polling:50}).then(h=>h.jsonValue()).catch(e=>dead||'not usable after '+cap+'s');
r.files=n;r.usable_ms=typeof n==='number'?Date.now()-t:null;
const mem=async()=>(await app.evaluate(({app})=>app.getAppMetrics().map(m=>[m.type,Math.round(m.memory.privateBytes/1024)]))).map(x=>x.join(':')+'MB').join(' ');
if(r.usable_ms){await p.waitForTimeout(1500);const lat=[];
for(let i=0;i<12;i++){lat.push(await p.evaluate(()=>new Promise((res,rej)=>{const nm=()=>document.querySelector('main input[readonly]').value,o=nm(),b=[...document.querySelectorAll('main button')].find(b=>b.textContent.trim()==='>');const t=performance.now();const end=t+9000;(function w(){if(!b.disabled&&nm()===o&&!w.c){w.c=1;b.click()}if(nm()!==o&&!b.disabled)return res(performance.now()-t);if(performance.now()>end)return res(9000);requestAnimationFrame(w)})()})));await p.waitForTimeout(80)}
lat.sort((a,b)=>a-b);r.next_ms={median:Math.round(lat[6]),max:Math.round(lat[11])};r.mem=await mem()}
console.log(JSON.stringify(r));await Promise.race([app.close(),new Promise(r=>setTimeout(r,3000))]);process.exit(0)})().catch(e=>{console.log('ERR',e.message.slice(0,300));process.exit(1)})
