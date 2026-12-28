'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs'), crypto = require('node:crypto');
const { spawn, spawnSync } = require('node:child_process');
const { once } = require('node:events');
const bin = process.argv[2], tmp = fs.mkdtempSync(require('node:os').tmpdir()+'/group-');
const dir = tmp+'/dealer';
const key = ()=>crypto.randomBytes(32).toString('hex');
function run(code, args, input) {
  const child = spawnSync(bin,args,{input:JSON.stringify(input)+'\n',timeout:12000});
  assert.equal(child.status,code,args[0]+': '+child.stderr);
  if (!code) return JSON.parse(child.stdout);
  assert.equal(child.stdout.length,0);
}
const masters = [key(),key(),key()], hash = key();
async function test() {
  run(1,['deal',dir],{masters:masters.slice(1)});
  const group = run(0,['deal',dir],{masters});
  const args = n=>['sign',dir+'/seat'+n+'.db','13',hash];
  run(1,args(2),{master:masters[1]});
  run(1,args(1),{master:masters[2]});
  const peers = [1,3].map(n=>{
    const child = spawn(bin,args(n),{timeout:12000});
    const finished = once(child,'close');
    const lines = require('node:readline').createInterface({input:child.stdout})[Symbol.asyncIterator]();
    child.stdin.write(JSON.stringify({master:masters[n-1]})+'\n');
    return {child,finished,next:async()=>JSON.parse((await lines.next()).value)};
  });
  const round1 = await Promise.all(peers.map(p=>p.next()));
  peers.forEach(({child},n)=>child.stdin.end(JSON.stringify(round1[1-n])+'\n'));
  const round2 = await Promise.all(peers.map(p=>p.next()));
  for (const p of peers) assert.equal((await p.finished)[0],0);
  const aggregate = ['aggregate',dir+'/group.json','13',hash];
  const result = run(0,aggregate,{round1,round2});
  assert.equal(result.publicKey,group.publicKey);
  const pub = crypto.createPublicKey({format:'jwk',key:{kty:'OKP',crv:'Ed25519',
    x:Buffer.from(group.publicKey,'hex').toString('base64url')}});
  assert(crypto.verify(null,Buffer.from('foxforge-review-v1\n'+hash+'\n'),pub,Buffer.from(result.signature,'hex')));
  run(1,aggregate,{round1,round2:round2.slice(1)});
  run(1,aggregate,{round1,round2:[round2[0],round2[0]]});
  run(1,[...aggregate.slice(0,-1),key()],{round1,round2});
}
test().then(()=>console.log('Two-party FROST and independent Ed25519 verification passed')).finally(()=>fs.rmSync(tmp,{recursive:true}));
