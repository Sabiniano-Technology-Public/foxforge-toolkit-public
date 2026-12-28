'use strict';
const { DatabaseSync } = require('node:sqlite');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { Worker } = require('node:worker_threads');
const [op, path, a, b, c] = process.argv.slice(1);
const check = require('node:assert/strict');
process.umask(0o077);

function read(name, max) {
  const s = fs.lstatSync(name);
  check(s.isFile() && s.size > 0 && s.size <= max);
  return fs.readFileSync(name);
}

function key(der) {
  const k = crypto.createPublicKey({ key: der, type: 'spki', format: 'der' });
  check.equal(k.asymmetricKeyType, 'ed25519');
  return k;
}

function verified(k, {version, code, signature}) {
  const message = Buffer.concat([Buffer.from('foxforge-plugin-v1\n' + version + '\n'), code]);
  check(crypto.verify(null, message, k, signature));
  return code;
}

// Keep compilation, module initialization and evaluation inside the time limit.
function evaluate(code, value) {
  const source = `
    const {workerData: {code, value}, parentPort} = require('node:worker_threads');
    const mod = new WebAssembly.Module(code);
    if (WebAssembly.Module.imports(mod).length) throw Error();
    const result = new WebAssembly.Instance(mod).exports.evaluate(value);
    if (!Number.isInteger(result) || result !== (result | 0)) throw Error();
    parentPort.postMessage(result);
  `;
  return new Promise((resolve, reject) => {
    const w = new Worker(source, {eval:true, workerData:{code, value},
                                  resourceLimits:{maxOldGenerationSizeMb:32}});
    const timer = setTimeout(() => { w.terminate(); reject(Error()); }, 1500);
    w.once('message', resolve);
    w.once('error', reject);
    w.once('exit', () => { clearTimeout(timer); reject(Error()); });
  });
}

async function run() {
  if (op === 'init' && !fs.existsSync(path)) fs.closeSync(fs.openSync(path, 'wx', 0o600));
  const file = fs.lstatSync(path);
  check(file.isFile() && !(file.mode & 0o077));
  const db = new DatabaseSync(path);
  const stmt = sql => db.prepare(sql);
  const get = (sql, ...args) => stmt(sql).get(...args);
  const change = (sql, ...args) => check.equal(stmt(sql).run(...args).changes, 1);
  const begin = () => db.exec('BEGIN IMMEDIATE');
  const commit = () => db.exec('COMMIT');
  try {
    db.exec('PRAGMA trusted_schema=OFF; PRAGMA busy_timeout=5000;');
    begin();
    const schema = get('PRAGMA user_version').user_version;
    if (op === 'init') {
      const der = read(a, 128);
      key(der);
      if (schema === 0) {
        check.equal(get('SELECT count(*) n FROM sqlite_master').n, 0);
        db.exec('CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK(id=1), publisher BLOB, paused INTEGER);' +
                'CREATE TABLE plugins(version INTEGER PRIMARY KEY, code BLOB, signature BLOB); PRAGMA user_version=1');
        change('INSERT INTO settings VALUES(1,?,0)', der);
      }
      check([0,1,2].includes(schema));
      check(Buffer.from(get('SELECT publisher FROM settings WHERE id=1').publisher).equals(der));
      if (schema < 2) db.exec(`
        CREATE TABLE jobs(id TEXT PRIMARY KEY, version INTEGER REFERENCES plugins,
          input INTEGER, due INTEGER, attempts INTEGER DEFAULT 0,
          state TEXT DEFAULT 'ready', lease TEXT, result INTEGER);
        CREATE INDEX next_job ON jobs(state,due);
        PRAGMA user_version=2;`);
      commit();
      return {schema:2};
    }
    check.equal(schema,2);
    const {publisher, paused} = get('SELECT publisher, paused FROM settings WHERE id=1');
    const k = key(publisher);
    const latest = get('SELECT * FROM plugins ORDER BY version DESC LIMIT 1');
    if (op === 'install') {
      const version = Number(a), code = read(b,65536), signature = read(c,64);
      check(version > (latest?.version || 0));
      await evaluate(verified(k,{version,code,signature}), 0);
      change('INSERT INTO plugins VALUES(?,?,?)',version,code,signature);
      commit();
      return {version};
    }
    if (op === 'pause' || op === 'resume') {
      change('UPDATE settings SET paused=? WHERE id=1', Number(op === 'pause'));
      commit();
      return {paused:op === 'pause'};
    }
    if (op === 'status') return {paused:!!paused, version:latest?.version || 0,
      jobs:stmt('SELECT id,version,due,state,attempts,result FROM jobs ORDER BY id LIMIT 100').all()};
    if (paused || !latest) return null;
    if (op === 'eval') {
      commit();
      return {result:await evaluate(verified(k,latest),Number(a))};
    }
    if (op === 'schedule') {
      change('INSERT INTO jobs(id,version,input,due) VALUES(?,?,?,?)',a,latest.version,Number(c),Number(b));
      commit();
      return {id:a,version:latest.version};
    }
    check.equal(op, 'tick');
    db.exec("UPDATE jobs SET state='failed',lease=NULL WHERE state='leased' AND attempts>=3 AND due<=unixepoch()");
    const j = get("SELECT * FROM jobs WHERE state IN ('ready','leased') AND due<=unixepoch() ORDER BY due,id LIMIT 1");
    if (!j) { commit(); return null; }
    const lease = crypto.randomUUID();
    change("UPDATE jobs SET state='leased',lease=?,due=unixepoch()+15,attempts=attempts+1 WHERE id=?",lease,j.id);
    const plugin = get('SELECT * FROM plugins WHERE version=?',j.version);
    commit();
    let result = null, state = 'done';
    try { result = await evaluate(verified(k,plugin),j.input); }
    catch { state = j.attempts >= 2 ? 'failed' : 'ready'; }
    change('UPDATE jobs SET result=?,state=?,lease=NULL,due=unixepoch()+? WHERE id=? AND lease=? AND due>unixepoch()',
           result,state,2 ** j.attempts,j.id,lease);
    if (state !== 'done') process.exitCode = 1;
    return {id:j.id,state,result};
  } finally { db.close(); }
}
run().then(out => {
  if (out === null) process.exitCode = 2;
  else console.log(JSON.stringify(out));
}).catch(() => {process.exitCode = 1;});
