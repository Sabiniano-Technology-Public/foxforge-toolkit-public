// Only the installed FROST implementation handles keys, nonces or signature math.
const modulePath = process.argv.pop();
const {ed25519_FROST:frost} = require(modulePath);
const [op, path, pair, hash] = process.argv.slice(1);
const roster = [1,2,3].map(n=>frost.Identifier.derive('foxforge-reviewer-'+n));
const hex = data => Buffer.from(data).toString('hex');
const message = Buffer.from('foxforge-review-v1\n'+hash+'\n');
const selected = Array.from(pair||'',n=>roster[Number(n)-1]);
function unpack(info) {
  const verifyingShares = Object.fromEntries(roster.map(id=>[id,bytes(info.keys[id])]));
  assert.equal(info.commitments.length,2);
  return {signers:{min:2,max:3},verifyingShares,commitments:info.commitments.map(bytes)};
}
function commitment({identifier,hiding,binding}) {
  return {identifier,hiding:bytes(hiding),binding:bytes(binding)};
}
async function deal() {
  const {masters} = await json(process.stdin,1024);
  assert(Array.isArray(masters) && masters.length === 3 && new Set(masters).size === 3);
  const keys = masters.map(bytes);
  fs.mkdirSync(path,{mode:0o700});
  const d = frost.trustedDealer({min:2,max:3},roster);
  const group = {keys:Object.fromEntries(roster.map(id=>[id,hex(d.public.verifyingShares[id])])),
                 commitments:d.public.commitments.map(hex)};
  roster.forEach((id,n)=>{
    const db = openStore(path+'/seat'+(n+1)+'.db',keys[n],'frost',true);
    db.transaction(r=>Object.assign(r,{group,id,share:hex(d.secretShares[id].signingShare)}));
    db.close();
  });
  fs.writeFileSync(path+'/group.json',JSON.stringify(group),{flag:'wx'});
  console.log(JSON.stringify({publicKey:group.commitments[0]}));
}
async function* lines() {
  let buf = '', remaining = 4096;
  for await (const chunk of process.stdin) {
    remaining -= chunk.length;
    assert(remaining>=0);
    buf += chunk.toString('ascii');
    while (buf.includes('\n')) {
      const at = buf.indexOf('\n');
      yield JSON.parse(buf.slice(0,at));
      buf = buf.slice(at+1);
    }
  }
}
async function sign() {
  // Exiting or losing a peer destroys this round. No nonce is serialized or retried.
  const input = lines();
  const {master} = (await input.next()).value;
  const db = openStore(path,bytes(master),'frost',false);
  const {group,id,share} = db.transaction();
  db.close();
  assert(selected.includes(id));
  const pub = unpack(group), secret = {identifier:id,signingShare:bytes(share)};
  frost.validateSecret(secret,pub);
  const own = frost.commit(secret);
  console.log(JSON.stringify({identifier:id,hiding:hex(own.commitments.hiding),binding:hex(own.commitments.binding)}));
  const peer = commitment((await input.next()).value);
  assert.equal(peer.identifier,selected.find(other=>other!==id));
  const list = selected.map(who=>who===id ? own.commitments : peer);
  const shareOut = frost.signShare(secret,pub,own.nonces,list,message);
  console.log(JSON.stringify({identifier:id,share:hex(shareOut)}));
}
async function aggregate() {
  const pub = unpack(JSON.parse(fs.readFileSync(path,'utf8')));
  const {round1,round2} = await json(process.stdin,4096);
  for (const round of [round1,round2]) assert.deepEqual(round.map(r=>r.identifier),selected);
  const shares = Object.fromEntries(round2.map(r=>[r.identifier,bytes(r.share)]));
  const sig = frost.aggregate(pub,round1.map(commitment),message,shares);
  assert(frost.verify(sig,message,pub.commitments[0]));
  console.log(JSON.stringify({publicKey:hex(pub.commitments[0]),signature:hex(sig),digest:hash}));
}
const deadline = setTimeout(()=>process.exit(1),30000);
({deal,sign,aggregate})[op]().then(()=>{clearTimeout(deadline);process.stdin.pause();})
  .catch(()=>process.exit(1));
