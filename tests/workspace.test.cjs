'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { createHash } = require('node:crypto');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { parse, filter, prepare } = require('../assets/workspace/app.js');

const base = {
  schema: 'foxforge.qos.v1', source: 'meraki', decision: 'review_required', authorized: false,
  samples: 2, incomplete: 0, violations: 0, max_probe_latency_ms: 250, max_one_way_ms: null,
  max_jitter_ms: 8, max_loss_percent: 0.5, inbound: 'pending', outbound: 'pending'
};
const held = { ...base, incomplete: 2, decision: 'hold', max_loss_percent: null };
const blocked = { ...base, decision: 'blocked', violations: 1, max_loss_percent: 1 };
const calls = { ...base, source: 'teams', max_probe_latency_ms: null, max_one_way_ms: 130,
  inbound: 'pass', outbound: 'pass' };

test('accepts native summaries and bounded bundles without conflating one-way and probe latency', () => {
  assert.deepEqual(parse(JSON.stringify(base) + '\n'), [base]);
  const items = [base, held, blocked, calls, { ...calls, source: 'cisco' }];
  assert.deepEqual(parse(JSON.stringify(items)), items);
  assert.equal(parse(JSON.stringify(Array(200).fill(base))).length, 200);
  assert.throws(() => parse(JSON.stringify(Array(201).fill(base))));
  assert.throws(() => parse(JSON.stringify(base), 200));
});

test('rejects malformed or contradictory evidence atomically', () => {
  for (const change of [
    { schema: 'other' }, { authorized: true }, { id: 'extra' }, { violations: -1 },
    { incomplete: 3 }, { samples: 0 }, { max_loss_percent: 1000 }, { max_one_way_ms: 40 },
    { max_jitter_ms: 30 }, { max_loss_percent: 1 }, { inbound: 'pass' }, { source: 'teams' },
    { max_jitter_ms: undefined }, { max_loss_percent: null }, { samples: '2' }, { decision: 'hold' },
    { source: '__proto__' }, { decision: 'approved' }
  ]) assert.throws(() => parse(JSON.stringify([base, { ...base, ...change }])));
  assert.throws(() => parse(JSON.stringify({ ...calls, outbound: 'pending' })));
  assert.throws(() => parse(JSON.stringify(base).replace('{', '{"authorized":true,')));
  for (const raw of ['null','[]','[null]','{' + ' '.repeat(131072) + '}', 'not a report']) {
    assert.throws(() => parse(raw));
  }
});

test('retains import positions and gaps when searching or charting', () => {
  const rows = filter([base, held, blocked, calls], 'meraki', '');
  assert.deepEqual(rows.map(row => row.id), [1, 2, 3]);
  assert.deepEqual(filter([base, held, blocked, calls], '', 'TEAMs pass').map(row => row.id), [4]);
  const points = prepare(rows, 'max_loss_percent');
  assert.deepEqual(points.map(p => p.value), [0.5, null, 1]);
  assert.equal(prepare(filter(Array(55).fill(base), '', ''), 'max_loss_percent')[0].id, 6);
});

test('embedded runtime has the reviewed CSP hash and all referenced UI elements', () => {
  const asset = name => readFileSync(join(__dirname, '../assets/workspace/', name), 'utf8').replaceAll('\r\n', '\n');
  const script = asset('app.js');
  const page = asset('review.html');
  const hash = createHash('sha256').update(script).digest('base64');
  assert.ok(page.includes("script-src 'sha256-" + hash + "'"));
  assert.ok(page.includes('default-src \'none\''));
  assert.ok(!script.includes('</script>'));
  assert.ok(!/innerHTML|eval\(|fetch\(/.test(script));
  for (const [, id] of script.matchAll(/byId\('([\w-]+)'\)/g)) {
    assert.ok(page.includes('id="' + id + '"'), id);
  }
});

test('imports the three reports embedded by Rust when a rendered page is supplied',
  {skip: !process.env.FOXFORGE_WORKSPACE_HTML}, () => {
    const text = readFileSync(process.env.FOXFORGE_WORKSPACE_HTML, 'utf8');
    const rows = parse(text.match(/<template id="samples">([^<]+)<\/template>/)[1]);
    assert.deepEqual(rows.map(r => r.decision), ['review_required', 'hold', 'blocked']);
    assert.equal(rows[0].max_probe_latency_ms, 45.6);
    assert.equal(rows[2].outbound, 'fail');
    const code = text.match(/<script>([\s\S]+)<\/script>/)[1].replaceAll('\r\n', '\n');
    const hash = createHash('sha256').update(code).digest('base64');
    assert.ok(text.includes("script-src 'sha256-" + hash + "'"));
  });

const { readReports, archive, follow, coalesce } = require('../assets/workspace/app.js');
test('imports the same summaries from JSON and gzip with size and integrity checks', async () => {
  const rows = [base, held, calls];
  const plain = await archive(rows, false);
  const packed = await archive(rows, true);
  assert.equal(packed.type, 'application/gzip');
  assert.ok(packed.size < plain.size);
  assert.deepEqual(await readReports(packed), rows);
  assert.deepEqual(await readReports(plain), rows);
  await assert.rejects(readReports(packed, 198));
  await assert.rejects(readReports(packed.slice(0, -5)));
  const altered = new Uint8Array(await packed.arrayBuffer());
  altered[altered.length - 8] ^= 1;
  await assert.rejects(readReports(new Blob([altered])));
  const tooLarge = new Blob([' '.repeat(131073), JSON.stringify(base)]);
  await assert.rejects(readReports(tooLarge));
  const compressed = await new Response(tooLarge.stream().pipeThrough(new CompressionStream('gzip'))).blob();
  await assert.rejects(readReports(compressed));
});

test('file sync requires an exact ordered prefix and refuses rewrites and stale snapshots', async () => {
  const next = [base, held, blocked];
  assert.deepEqual(await follow([base, held], await archive(next, true)), next);
  assert.deepEqual(await follow(next, await archive(next, false)), next);
  const reordered = Object.fromEntries(Object.entries(base).reverse());
  assert.deepEqual(await follow([base], await archive([reordered, held], false)), [base, held]);
  for (const rows of [[base], [held, base], [blocked, held], [base, held, { ...calls, extra: null }]]) {
    await assert.rejects(follow([base, held], await archive(rows, false)));
  }
});

test('refresh queue combines repeated requests and retries after errors', async () => {
  let attempts = 0, failures = 0, finish;
  const gate = new Promise(resolve => { finish = resolve; });
  const refresh = coalesce(async () => {
    attempts++;
    if (attempts === 1) {
      await gate;
      throw new Error('read interrupted');
    }
  }, () => { failures++; });
  const run = refresh();
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(attempts, 1);
  assert.equal(refresh(), run);
  refresh();
  refresh();
  finish();
  await run;
  assert.equal(failures, 1);
  assert.equal(attempts, 2);
  await refresh();
  assert.equal(attempts, 3);
});

test('a pending retest of a passed direction can leave both directions pending', () => {
  const r = {...calls, inbound:'pending', outbound:'pending', decision:'hold', incomplete:1};
  assert.deepEqual(parse(JSON.stringify(r)), [r]);
  assert.throws(() => parse(JSON.stringify({...r, incomplete:0})));
});

test('encrypted backup round-trips without a plaintext fallback', async () => {
  const {seal, unseal} = require('../assets/workspace/app.js');
  const phrase = 'fictional-test-passphrase';
  const rows = [held, calls];
  const file = await seal(rows, phrase);
  assert.deepEqual(await unseal(file, phrase), rows);
  const copy = new Uint8Array(await file.arrayBuffer());
  assert.notDeepEqual(copy, new Uint8Array(await (await seal(rows, phrase)).arrayBuffer()));
  await assert.rejects(seal(rows, 'short'));
  await assert.rejects(unseal(file, phrase + 'x'));
  await assert.rejects(unseal(file, phrase, 199));
  await assert.rejects(unseal(file.slice(0, -1), phrase));
  await assert.rejects(unseal(new Blob(['x'.repeat(131121)]), phrase));
  copy[35] ^= 1;
  await assert.rejects(unseal(new Blob([copy]), phrase));
});
