import fs from 'node:fs'; import path from 'node:path'; import os from 'node:os'; import { execSync } from 'node:child_process'
import { openApp, Key } from '../e2e/app.js'
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'first-'))
const names = process.argv.slice(3)
for (const n of names) fs.linkSync(process.argv[2]+'/'+n, path.join(folder,n))
const app = await openApp({ folder })
await app.driver.manage().setTimeouts({ script: 60000 })
const mem=()=>''
for (const n of names) {
  await app.until(() => app.run((n)=>{const p=document.querySelector('.stage .picture'); return p?.dataset.path?.endsWith(n)&&!p.dataset.quick},n), n, 20000)
  await new Promise(r=>setTimeout(r,800))
  const before=mem()
  const r=await app.run(async()=>{ const t=performance.now(); let last=t,longest=0; document.querySelector('.stage .picture').click()
    while(performance.now()-t<30000){ await new Promise(r=>requestAnimationFrame(r)); longest=Math.max(longest,performance.now()-last); last=performance.now(); if(document.querySelector('.stage .picture img')) break }
    const full=performance.now()-t; for(let i=0;i<20;i++){ await new Promise(r=>requestAnimationFrame(r)); longest=Math.max(longest,performance.now()-last); last=performance.now()}
    const v=document.querySelector('.stage .picture'); let scroll=0; last=performance.now(); for(let i=0;i<20;i++){ v.scrollTop+=300; await new Promise(r=>requestAnimationFrame(r)); scroll=Math.max(scroll,performance.now()-last); last=performance.now()}
    return {full:Math.round(full),longest:Math.round(longest),scroll:Math.round(scroll)} })
  console.log(n, JSON.stringify(r), 'MB before', before, 'zoomed', mem())
  await app.run(()=>document.querySelector('.stage .picture').click()); await new Promise(r=>setTimeout(r,1200)); console.log('   after', mem())
  await app.key(Key.ARROW_RIGHT)
}
await app.close(); fs.rmSync(folder,{recursive:true})
