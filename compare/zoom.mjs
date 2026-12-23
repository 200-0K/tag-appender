import fs from 'node:fs'; import path from 'node:path'; import os from 'node:os'
import { openApp, Key } from '../e2e/app.js'
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'first-'))
const names = process.argv.slice(3)
for (const n of names) fs.linkSync(process.argv[2]+'/'+n, path.join(folder,n))
const app = await openApp({ folder })
await app.driver.manage().setTimeouts({ script: 60000 })
for (const n of names) {
  await app.until(() => app.run((n)=>{const p=document.querySelector('.stage .picture'); return p?.dataset.path?.endsWith(n)&&!p.dataset.quick},n), n, 20000)
  await new Promise(r=>setTimeout(r,800))
  const r=await app.run(async()=>{
    const view=document.querySelector('.stage .picture')
    const covered=()=>{ const v=view.getBoundingClientRect(); const all=[...view.querySelectorAll('canvas[style]')].map(c=>c.getBoundingClientRect()); if(!all.length) return 0
      const w=Math.min(v.width,view.clientWidth), h=Math.min(v.height,view.clientHeight); let hit=0; for(let i=0;i<8;i++) for(let j=0;j<8;j++){ const x=v.x+2+(w-4)*i/7, y=v.y+2+(h-4)*j/7; if(all.some(a=>x>=a.left&&x<=a.right&&y>=a.top&&y<=a.bottom)) hit++ } return hit/64 }
    const watch=async(act,until)=>{ const t=performance.now(); let last=t,longest=0,first; act(); while(performance.now()-t<30000){ await new Promise(r=>requestAnimationFrame(r)); longest=Math.max(longest,performance.now()-last); last=performance.now(); const c=covered(); if(c&&first===undefined) first=Math.round(last-t); if(until(c)) break } return {first,all:Math.round(performance.now()-t),still:Math.round(longest)} }
    const zoom=await watch(()=>view.click(),(c)=>c===1)
    let steps=0; const pan=await watch(()=>{},()=>{ view.scrollTop+=60; view.scrollLeft+=40; return ++steps>50 })
    const after=await watch(()=>{},(c)=>c===1)
    const jump=await watch(()=>{view.scrollTop=0;view.scrollLeft=0},(c)=>c===1)
    return {zoom,pan:pan.still,after:after.all,jump} })
  console.log(n, JSON.stringify(r))
  await app.run(()=>document.querySelector('.stage .picture').click()); await new Promise(r=>setTimeout(r,1200))
  await app.key(Key.ARROW_RIGHT)
}
await app.close(); fs.rmSync(folder,{recursive:true})
