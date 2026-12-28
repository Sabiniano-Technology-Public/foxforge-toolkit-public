'use strict';
const fs = require('node:fs');
const crypto = require('node:crypto');
const assert = require('node:assert/strict');
const { DatabaseSync } = require('node:sqlite');
process.umask(0o077);

async function json(stream, max) {
  const chunks = [];
  for await (const chunk of stream) {
    max -= chunk.length;
    assert(max >= 0);
    chunks.push(chunk);
  }
  return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}

function bytes(text) {
  assert(typeof text === 'string' && /^[0-9a-f]{64}$/.test(text));
  return Buffer.from(text,'hex');
}

// Keep all record names, versions and values inside one authenticated payload.
// The owner supplies a random, independent 256-bit key through a private pipe.
function openStore(file, key, scope, create) {
  if (!fs.existsSync(file)) {
    assert(create);
    fs.closeSync(fs.openSync(file, 'wx', 0o600));
  }
  const mode = fs.lstatSync(file);
  assert(mode.isFile() && mode.nlink === 1 && !(mode.mode & 0o077));
  const db = new DatabaseSync(file);
  const aad = Buffer.from('foxforge-store-v1/' + scope);
  db.exec('PRAGMA trusted_schema=OFF; PRAGMA busy_timeout=3000;');
  if (create) db.exec('CREATE TABLE IF NOT EXISTS sealed(id INTEGER PRIMARY KEY CHECK(id=1), envelope BLOB NOT NULL)');
  const get = db.prepare('SELECT envelope FROM sealed WHERE id=1');
  const put = db.prepare('INSERT OR REPLACE INTO sealed VALUES(1,?)');

  function transaction(update) {
    db.exec('BEGIN IMMEDIATE');
    try {
      const row = get.get();
      let records = Object.create(null);
      if (row) {
        const data = Buffer.from(row.envelope);
        const dec = crypto.createDecipheriv('aes-256-gcm',key,data.subarray(0,12),{authTagLength:16});
        dec.setAAD(aad);
        dec.setAuthTag(data.subarray(12,28));
        const plain = Buffer.concat([dec.update(data.subarray(28)),dec.final()]);
        try { Object.assign(records,JSON.parse(plain)); } finally { plain.fill(0); }
      } else assert(create);
      if (update || !row) {
        if (update) update(records);
        const iv = crypto.randomBytes(12);
        const enc = crypto.createCipheriv('aes-256-gcm',key,iv);
        enc.setAAD(aad);
        const data = Buffer.concat([enc.update(JSON.stringify(records),'utf8'),enc.final()]);
        assert(data.length <= 1048576);
        put.run(Buffer.concat([iv,enc.getAuthTag(),data]));
      }
      db.exec('COMMIT');
      return records;
    } catch (err) {
      db.exec('ROLLBACK');
      throw err;
    }
  }
  transaction();
  return {transaction,close(){ key.fill(0); db.close(); }};
}
