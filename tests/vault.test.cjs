'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs'), https = require('node:https'), crypto = require('node:crypto');
const { spawn, spawnSync } = require('node:child_process');
const { once } = require('node:events');
const dir = fs.mkdtempSync(require('node:os').tmpdir()+'/vault-');
const bin = process.argv[2], db = dir+'/data', tls = dir+'/cert';
const secret = () => crypto.randomBytes(32).toString('hex');
const input = {master:secret(),reader:secret(),writer:secret()};
const args = ['serve',db,tls];
let port, ca, child;
async function start() {
  child = spawn(bin,args,{timeout:12000});
  child.stdin.end(JSON.stringify(input));
  const [out] = await Promise.race([
    once(child.stdout,'data'),
    once(child,'exit').then(()=>{ throw Error('server exited before startup'); })
  ]);
  port = JSON.parse(out).port;
}
async function stop() {
  const exit = once(child,'exit');
  child.kill('SIGTERM');
  assert.equal((await exit)[0],0);
  child = null;
}
function request(method, path, token, body) {
  return new Promise((resolve,reject)=>{
    const options = {host:'127.0.0.1',method,port,ca,path,agent:false,timeout:3000,
      headers:token?{authorization:'Bearer '+token}:{}};
    const req = https.request(options,async res=>{
      assert.equal(res.socket.getProtocol(),'TLSv1.3');
      let text='';
      for await (const chunk of res) text+=chunk;
      resolve([res.statusCode,JSON.parse(text)]);
    });
    req.on('error',reject);
    req.end(body && JSON.stringify(body));
  });
}
async function test() {
  assert.equal(spawnSync(bin,['certificate',tls]).status,0);
  assert.notEqual(spawnSync(bin,['certificate',tls]).status,0);
  ca = fs.readFileSync(tls+'/tls.crt');
  await start();
  const path = '/v1/net-lab';
  const get = () => request('GET',path,input.reader);
  const put = (value,expected) => request('PUT',path,input.writer,{value,expected});
  assert.equal((await request('GET','/certificate'))[1].fingerprint,new crypto.X509Certificate(ca).fingerprint256);
  assert.equal((await request('GET',path))[0],403);
  assert.equal((await request('GET',path,input.writer))[0],403);
  assert.equal((await request('PUT',path,input.reader))[0],403);
  assert.equal((await request('GET','/v1/../x',input.reader))[0],404);
  assert.equal((await get())[0],404);
  assert.equal((await put('',0))[0],400);
  const value = secret();
  assert.deepEqual(await put(value,0),[200,{version:1}]);
  assert.deepEqual(await get(),[200,{version:1,value}]);
  const next = secret();
  assert.deepEqual(await put(next,1),[200,{version:2}]);
  assert.equal((await put(value,1))[0],409);
  await stop();
  for (const token of [...Object.values(input),next,value,'net-lab']) assert(!fs.readFileSync(db).includes(token));
  const wrong = spawnSync(bin,args,{input:JSON.stringify({...input, master:secret()}),timeout:4000});
  assert.equal(wrong.status,1);
  assert.equal(wrong.stdout.length,0);
  await start();
  assert.deepEqual(await get(),[200,{version:2,value:next}]);
  await stop();
  const sql = new (require('node:sqlite').DatabaseSync)(db);
  sql.exec('UPDATE sealed SET envelope=zeroblob(64)');
  sql.close();
  assert.equal(spawnSync(bin,args,{input:JSON.stringify(input),timeout:4000}).status,1);
}
test().then(()=>console.log('TLS proxy, role separation, encrypted restart and tamper rejection passed')).finally(()=>{child?.kill();fs.rmSync(dir,{recursive:true});});
