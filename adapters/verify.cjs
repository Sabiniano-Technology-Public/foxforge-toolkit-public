'use strict';
const {subtle} = require('node:crypto').webcrypto;
const input = require('node:fs').readFileSync(0, 'ascii');
async function verify() {
  if (!input.endsWith('\n')) throw Error();
  for (const row of input.slice(0, -1).split('\n')) {
    const [raw, sig, ...fields] = row.split('\t');
    const message = Buffer.from(fields.join('\t') + '\n', 'ascii');
    const key = await subtle.importKey('raw', Buffer.from(raw, 'hex'), 'Ed25519', false, ['verify']);
    if (!await subtle.verify('Ed25519', key, Buffer.from(sig, 'hex'), message)) throw Error();
  }
}
verify().catch(() => { process.exitCode = 1; });
