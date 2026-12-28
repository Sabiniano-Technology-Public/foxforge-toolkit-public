async function wallet() {
  const [op,file,profile,digest] = process.argv.slice(1);
  const {master} = await json(process.stdin,512);
  const db = openStore(file,bytes(master),'wallet',op==='create');
  try {
    if (op==='create') {
      db.transaction(r=>{
        assert.equal(Object.keys(r).length,0);
        for (const scheme of ['ed25519','ml-dsa-65']) {
          const {privateKey} = crypto.generateKeyPairSync(scheme);
          r[scheme] = privateKey.export({type:'pkcs8',format:'der'}).toString('base64');
        }
      });
    }
    const scheme = profile || 'ed25519';
    const der = Buffer.from(db.transaction()[scheme],'base64');
    const priv = crypto.createPrivateKey({type:'pkcs8',format:'der',key:der});
    der.fill(0);
    assert.equal(priv.asymmetricKeyType,scheme);
    const pub = crypto.createPublicKey(priv);
    if (op==='prove') {
      const message = Buffer.from('foxforge-wallet-review-v1\n'+scheme+'\n'+digest+'\n');
      const signature = crypto.sign(null,message,priv);
      assert(crypto.verify(null,message,pub,signature));
      console.log(JSON.stringify({profile,digest,signature:signature.toString('base64'),
        publicKey:pub.export({type:'spki',format:'der'}).toString('base64')}));
    } else {
      process.stdout.write(Buffer.from(pub.export({format:'jwk'}).x,'base64url'));
    }
  } finally { db.close(); }
}
wallet().catch(()=>{process.exitCode=1;});
