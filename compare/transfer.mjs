import fs from 'node:fs'; import path from 'node:path'; import os from 'node:os'
import { openApp } from '../e2e/app.js'
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'first-'))
for (const n of ['j002.jpg','j024.jpg','e024.jpg']) fs.linkSync(process.argv[2]+'/'+n, path.join(folder,n))
const app = await openApp({ folder })
await app.driver.manage().setTimeouts({ script: 60000 })
await app.until(() => app.run(()=>document.querySelector('.stage .picture')?.dataset.path), 'first')
await new Promise(r=>setTimeout(r,1500))
console.log(JSON.stringify(await app.run(async () => {
  const base=document.querySelector('.row img').src.split('thumb')[0]
  const dir=document.querySelector('.stage .picture').dataset.path.replace(/[^\/\\]+$/,'')
  const out={}
  for (const [name,q] of [['j024.jpg','view'],['e024.jpg','view'],['e024.jpg','quick'],['j002.jpg','view'],['j024.jpg','big']]) for (let i=0;i<3;i++) {
    const t=performance.now(); const size=q==='big'?'3840,2160':'1920,1080'
    const a=await fetch(base+encodeURIComponent((q==='big'?'view':q)+'/'+dir+name)+'?screen='+size); const h=performance.now()
    const b=await a.arrayBuffer(); const e=performance.now()
    let d=0; const s=a.headers.get('X-Size')?.split(',').map(Number)
    if(s){const c=document.createElement('canvas');c.width=s[0];c.height=s[1];c.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(b),s[0],s[1]),0,0); d=performance.now()-e}
    ;(out[name+' '+q]??=[]).push([h-t,e-h,d].map(Math.round).join('+')+' '+(b.byteLength/1e6).toFixed(1)+'MB')
  }
  return out }),null,1))
await app.close(); fs.rmSync(folder,{recursive:true})
