'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs'), crypto = require('node:crypto');
const { spawnSync } = require('node:child_process');
const tmp = fs.mkdtempSync(require('node:os').tmpdir()+'/wallet-');
const file = tmp+'/wallet', master = crypto.randomBytes(32).toString('hex');
const hash = crypto.createHash('sha256').update('test review').digest('hex');
function run(rc, args, key=master) {
  const result = spawnSync(process.argv[2],[args[0],file,...args.slice(1)],
    {input:JSON.stringify({master:key}),timeout:5000});
  assert.equal(result.status,rc);
  assert(!result.stdout.includes(master) && !result.stderr.includes(master));
  if (rc) {assert.equal(result.stdout.length,0);return;}
  return JSON.parse(result.stdout);
}
try {
  run(1,['address']);
  run(1,['create'],'incomplete');
  const account = run(0,['create']);
  assert.match(account.address,/^[1-9A-HJ-NP-Za-km-z]{32,44}$/);
  assert.deepEqual(run(0,['address']),account);
  run(1,['create']);
  run(1,['address'],hash);
  run(1,['prove','ed25519','1']);
  run(1,['send','ed25519',hash]);
  for (const profile of ['ed25519','ml-dsa-65']) {
    const proof = run(0,['prove',profile,hash]);
    const pub = crypto.createPublicKey({format:'der',type:'spki',key:Buffer.from(proof.publicKey,'base64')});
    assert.equal(pub.asymmetricKeyType,profile);
    const msg = Buffer.from('foxforge-wallet-review-v1\n'+profile+'\n'+hash+'\n');
    const sig = Buffer.from(proof.signature,'base64');
    assert(crypto.verify(null,msg,pub,sig));
    msg[0] ^= 1;
    assert(!crypto.verify(null,msg,pub,sig));
  }
  assert(!fs.readFileSync(file).includes('ed25519'));
  console.log('Encrypted key custody, Ed25519 and ML-DSA-65 proofs passed');
} finally { fs.rmSync(tmp,{recursive:true}); }
