'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { createHash } = require('node:crypto');
const { spawnSync } = require('node:child_process');
const { assessFile } = require('../assets/workspace/app.js');
const html = readFileSync(process.env.FOXFORGE_BROWSER_HTML, 'utf8');
const encoded = html.match(/<template id="engine">([a-zA-Z0-9+/=]+)<\/template>/)[1];
const wasm = new WebAssembly.Module(Buffer.from(encoded, 'base64'));

test('the offline module imports nothing and the workspace script remains pinned', () => {
  assert.deepEqual(WebAssembly.Module.imports(wasm), []);
  const script = html.match(/<script>([\s\S]+)<\/script>/)[1];
  const hash = createHash('sha256').update(script).digest('base64');
  assert.ok(html.includes("script-src 'wasm-unsafe-eval' 'sha256-" + hash + "'"));
});

test('WebAssembly reports match native Rust for probes, measurements and calls', async () => {
  for (const [kind, cmd, name] of [[1,'meraki','meraki.json'], [1,'meraki','series.json'],
    [2,'assess','measurements.tsv'], [3,'calls','calls.tsv']]) {
    const input = readFileSync('examples/qos/' + name);
    const native = spawnSync(process.env.FOXFORGE_CLI, ['qos', cmd], {input});
    assert.ok([0,1,2].includes(native.status));
    assert.deepEqual(await assessFile(encoded, new Blob([input]), kind), JSON.parse(native.stdout));
    await assert.rejects(assessFile(encoded, new Blob([input, 'private-marker']), kind));
  }
  await assert.rejects(assessFile(encoded, new Blob([' '.repeat(1048576),'[]']), 1));
  await assert.rejects(assessFile(encoded, new Blob(['[]']), 5));
  await assert.rejects(assessFile(encoded, new Blob([new Uint8Array([255])]), 1));
});

test('switch classifiers produce the same separate review as the Rust CLI', async () => {
  const input = readFileSync('examples/net/rules.json');
  const native = spawnSync(process.env.FOXFORGE_CLI, ['qos','rules'], {input});
  assert.equal(native.status, 0);
  const report = await assessFile(encoded, new Blob([input]), 4);
  assert.deepEqual(report, JSON.parse(native.stdout));
  assert.equal((await assessFile(encoded, new Blob(['[]']), 4)).decision, 'hold');
  await assert.rejects(assessFile(encoded, new Blob([input]), 1));
});
