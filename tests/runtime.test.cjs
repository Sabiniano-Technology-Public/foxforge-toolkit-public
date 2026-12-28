'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs'), crypto = require('node:crypto');
const { DatabaseSync } = require('node:sqlite');
const { execFile } = require('node:child_process');
const exec = require('node:util').promisify(execFile);
const dir = fs.mkdtempSync(require('node:os').tmpdir()+'/runtime-');
const db = dir+'/state';
const {publicKey,privateKey} = crypto.generateKeyPairSync('ed25519');
async function call(code, op, ...args) {
  const result = await exec(process.argv[2],[op,db,...args.map(String)]).catch(e=>e);
  assert.equal(result.code ?? 0,code,op+': '+result.stderr);
  return result.stdout && JSON.parse(result.stdout);
}
function plugin(v, hex) {
  const code = Buffer.from('0061736d0100000001060160017f017f03020100070c01086576616c756174650000'+hex,'hex');
  const msg = Buffer.concat([Buffer.from('foxforge-plugin-v1\n'+v+'\n'),code]);
  fs.writeFileSync(dir+'/plugin',code);
  fs.writeFileSync(dir+'/sig',crypto.sign(null,msg,privateKey));
}
const install = (rc,v) => call(rc,'install',v,dir+'/plugin',dir+'/sig');
function edit(sql) {
  const conn = new DatabaseSync(db);
  conn.exec(sql);
  conn.close();
}
async function test() {
  fs.writeFileSync(dir+'/pub',publicKey.export({format:'der',type:'spki'}));
  await call(0,'init',dir+'/pub');
  edit('DROP TABLE jobs; PRAGMA user_version=1');
  await call(0,'init',dir+'/pub');
  const other = crypto.generateKeyPairSync('ed25519').publicKey;
  fs.writeFileSync(dir+'/wrong',other.export({format:'der',type:'spki'}));
  await call(1,'init',dir+'/wrong');
  await call(2,'eval',9);
  plugin(1,'0a09010700200041016a0b'); // i32 -> i32 + 1
  await install(1,2);
  await install(0,1);
  await install(1,1);
  assert.equal((await call(0,'eval',41)).result,42);
  await call(0,'schedule','a',0,41);
  await call(1,'schedule','a',0,42);
  await call(0,'schedule','b',4102444799,0);
  await call(0,'pause');
  await call(2,'tick');
  await call(0,'resume');
  plugin(2,'0a09010700410120006d0b'); // division by zero on probe
  await install(1,2);
  plugin(2,'0a09010700200041026a0b');
  await install(0,2);
  const race = await Promise.all([0,1].map(()=>exec(process.argv[2],['tick',db]).catch(e=>e)));
  assert.deepEqual(race.map(r=>r.code??0).sort(),[0,2]);
  assert.equal(JSON.parse(race.find(r=>r.stdout).stdout).result,42);
  edit("UPDATE jobs SET state='leased',attempts=1,due=0,lease='expired' WHERE id='b'");
  assert.equal((await call(0,'tick')).result,1);
  plugin(3,'0a0c010a004101410120006b6d0b'); // 1 / (1 - x)
  await install(0,3);
  await call(0,'schedule','bad',0,1);
  for (let n=1;n<=3;n++) {
    edit("UPDATE jobs SET due=0 WHERE id='bad'");
    assert.equal((await call(1,'tick')).state,n<3?'ready':'failed');
  }
  await call(2,'tick');
  const j = (await call(0,'status')).jobs;
  assert.deepEqual(j.map(r=>r.attempts),[1,2,3]);
  plugin(4,'0a040102000b');
  await install(1,4);
  plugin(4,'0a09010700037f0c000b0b'); // nonterminating probe
  await install(1,4);
  assert.equal((await call(0,'status')).version,3);
  edit('UPDATE plugins SET signature=zeroblob(64) WHERE version=3');
  await call(1,'eval',0);
}
test().then(()=>console.log('Plugin migration, update verification, timeout, lease competition and retry checks passed')).finally(()=>fs.rmSync(dir,{recursive:true}));
