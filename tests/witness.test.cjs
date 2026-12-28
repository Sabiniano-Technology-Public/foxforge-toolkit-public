'use strict';
const {strict: assert} = require('node:assert');
const crypto = require('node:crypto');
const fs = require('node:fs');
const {join} = require('node:path');
const {spawnSync} = require('node:child_process');
const home = fs.mkdtempSync(join(require('node:os').tmpdir(), 'witness-'));
const roster = join(home, 'trust.tsv');
const digest = crypto.createHash('sha256').update('fictional review').digest('hex');
const ids = ['reviewer-001','reviewer-002','reviewer-003'];
const pairs = ids.map(() => crypto.generateKeyPairSync('ed25519'));
const publicKeys = pairs.map(pair => Buffer.from(pair.publicKey.export({format:'jwk'}).x, 'base64url').toString('hex'));
function vote(i, outcome) {
  const msg = Buffer.from(['foxforge-review-v1',digest,ids[i],outcome].join('\t') + '\n');
  return [ids[i], outcome, crypto.sign(null, msg, pairs[i].privateKey).toString('hex')].join('\t') + '\n';
}
function check(input, code, hash = digest) {
  const p = spawnSync(process.argv[2], [hash, roster], {input, timeout:5000, encoding:'utf8'});
  assert.equal(p.status, code);
  assert.ok(!/reviewer-|[0-9a-f]{64}/.test(p.stdout+p.stderr));
  if (code === 64) return assert.equal(p.stdout, '');
  const report = JSON.parse(p.stdout);
  assert.equal(report.authorized, false);
  assert.equal(report.decision, ['review_required','blocked','hold'][code]);
}
try {
  const trusted = 'foxwitness-v1\t2\n'+ids.map((id,i) => id+'\t'+publicKeys[i]+'\n').join('');
  fs.writeFileSync(roster, trusted);
  const two = vote(0,'approve') + vote(1,'approve');
  const complete = two + vote(2,'abstain');
  check(complete, 0);
  check(two, 2);
  check(two + vote(2,'reject'), 1);
  check(complete.replace('abstain','approve'), 64);
  check(complete, 64, '0'.repeat(64));
  check(complete + vote(1,'approve'), 64);
  fs.writeFileSync(roster, trusted.replace(publicKeys[2], publicKeys[1]));
  check(complete, 64);
  console.log('Detached review signature checks passed on synthetic records');
} finally { fs.rmSync(home, {recursive:true}); }
