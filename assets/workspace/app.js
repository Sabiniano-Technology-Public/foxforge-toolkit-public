'use strict';

// Every accepted field is scalar. Counting separators also rejects duplicate keys
// that JSON.parse would otherwise silently overwrite.
const fields = 'schema source decision authorized samples incomplete violations max_probe_latency_ms max_one_way_ms max_jitter_ms max_loss_percent inbound outbound'.split(' ');
const sources = {meraki: 'Meraki', 'one-way': 'One-way', cisco: 'Cisco', teams: 'Teams'};
const limit = 131072;

function check(ok) {
  if (!ok) throw new Error('Invalid report');
}

function validate(r) {
  check(r && Object.keys(r).length === fields.length && fields.every(key => Object.hasOwn(r, key)));
  check(r.schema === 'foxforge.qos.v1' && r.authorized === false && typeof r.source === 'string' && Object.hasOwn(sources, r.source));
  const probe = r.source === 'meraki';
  const calls = r.source === 'cisco' || r.source === 'teams';
  const count = (n, bound) => Number.isInteger(n) && n >= 0 && n <= bound;
  check(count(r.samples, 4096) && count(r.incomplete, r.samples) && count(r.violations, r.samples));
  check(probe || r.samples > 0);
  check((probe ? r.max_one_way_ms : r.max_probe_latency_ms) === null);
  const delay = probe ? r.max_probe_latency_ms : r.max_one_way_ms;
  const metrics = [delay, r.max_jitter_ms, r.max_loss_percent];
  metrics.forEach((v, i) => {
    if (v === null) check(r.incomplete === r.samples);
    else check(r.samples && Number.isFinite(v) && v >= 0 && v <= (i === 2 ? 100 : 60000));
  });
  const directions = [r.inbound, r.outbound];
  check(directions.every(d => calls ? ['pass','pending','fail'].includes(d) : d === 'pending'));
  const failures = directions.filter(d => d === 'fail').length;
  const measuredFailure = (!probe && delay > 150) || r.max_jitter_ms >= 30 || r.max_loss_percent >= 1;
  check((r.violations > 0) === (failures > 0 || measuredFailure));
  if (calls) {
    check((failures > 0) === (r.violations > 0) && failures <= r.violations);
    const passed = directions.filter(d => d === 'pass').length;
    check(passed <= r.samples - Math.max(r.incomplete, r.violations));
    if (!failures) {
      if (r.incomplete) check(directions.includes('pending'));
      if (!r.incomplete) check(passed > 0);
    }
  }
  const missing = !r.samples || r.incomplete || (calls && directions.includes('pending'));
  check(r.decision === (r.violations ? 'blocked' : missing ? 'hold' : 'review_required'));
}

function parse(text, existing = 0) {
  check(typeof text === 'string' && text.length <= limit && !/[^\t\r\n -~]/.test(text));
  const parsed = JSON.parse(text);
  const rows = Array.isArray(parsed) ? parsed : [parsed];
  check(rows.length && rows.length + existing <= 200);
  check(text.split(':').length - 1 === rows.length * fields.length);
  rows.forEach(validate);
  return rows;
}

async function readReports(file, existing = 0) {
  check(file.size > 0 && file.size <= limit);
  const bytes = new Uint8Array(await file.slice(0, 2).arrayBuffer());
  let stream = file.stream();
  if (bytes[0] === 31 && bytes[1] === 139) {
    stream = stream.pipeThrough(new DecompressionStream('gzip'));
  }
  const reader = stream.getReader();
  const out = new Uint8Array(limit);
  let size = 0;
  try {
    for (;;) {
      const {value, done} = await reader.read();
      if (done) break;
      check(size + value.length <= limit);
      out.set(value, size);
      size += value.length;
    }
  } finally { await reader.cancel(); }
  return parse(new TextDecoder('utf-8', {fatal:true}).decode(out.subarray(0, size)), existing);
}

async function archive(rows, gzip) {
  const text = JSON.stringify(rows);
  const raw = new Blob([text], {type:'application/json'});
  if (!gzip) return raw;
  const compressed = raw.stream().pipeThrough(new CompressionStream('gzip'));
  return new Blob([await new Response(compressed).arrayBuffer()], {type:'application/gzip'});
}

// FFQ1 fixes the algorithm parameters. No imported field controls the work factor.
const signature = new TextEncoder().encode('FFQ1');
async function backupKey(phrase, salt) {
  check(typeof phrase === 'string' && phrase.length >= 16 && phrase.length <= 256);
  const bytes = new TextEncoder().encode(phrase);
  const material = await crypto.subtle.importKey('raw', bytes, 'PBKDF2', false, ['deriveKey']);
  bytes.fill(0);
  return crypto.subtle.deriveKey({name:'PBKDF2', hash:'SHA-256', salt, iterations:600000},
    material, {name:'AES-GCM', length:256}, false, ['encrypt', 'decrypt']);
}

async function seal(rows, phrase) {
  const plain = JSON.stringify(rows);
  parse(plain);
  const header = crypto.getRandomValues(new Uint8Array(32));
  header.set(signature);
  const key = await backupKey(phrase, header.slice(4, 20));
  const data = await crypto.subtle.encrypt(
    {name:'AES-GCM', iv:header.slice(20), additionalData:header}, key, new TextEncoder().encode(plain));
  return new Blob([header, data], {type:'application/octet-stream'});
}

async function unseal(file, phrase, existing = 0) {
  check(file.size > 48 && file.size <= limit + 48);
  const bytes = new Uint8Array(await file.arrayBuffer());
  check(signature.every((b,i) => bytes[i] === b));
  const key = await backupKey(phrase, bytes.slice(4, 20));
  const plain = await crypto.subtle.decrypt(
    {name:'AES-GCM', iv:bytes.slice(20, 32), additionalData:bytes.slice(0, 32)}, key, bytes.slice(32));
  return parse(new TextDecoder('utf-8', {fatal:true}).decode(plain), existing);
}

async function follow(rows, file) {
  const next = await readReports(file);
  check(next.length >= rows.length);
  check(rows.every((row, i) => fields.every(f => row[f] === next[i][f])));
  return next;
}

function coalesce(work, onError) {
  let pending = false, running;
  return () => {
    pending = true;
    if (!running) running = Promise.resolve().then(async () => {
      try {
        while (pending) {
          pending = false;
          try { await work(); }
          catch { onError(); }
        }
      } finally { running = undefined; }
    });
    return running;
  };
}

function filter(rows, source, search) {
  const terms = search.trim().toLowerCase().split(/\s+/);
  return rows.map((r, i) => ({...r, id: i + 1})).filter(r => {
    const calls = r.source === 'cisco' || r.source === 'teams';
    const label = ['#' + r.id, r.source, r.decision.replace('_', ' '), calls ? r.inbound + ' ' + r.outbound : ''].join(' ');
    return (!source || source === r.source) && terms.every(t => label.includes(t));
  });
}

function prepare(rows, metric) {
  return rows.slice(-50).map(r => ({id: r.id, value: r[metric], state: r.decision}));
}

function stored(action, contents) {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open('foxforge-qos-v1', 1);
    req.onupgradeneeded = () => req.result.createObjectStore('reviews');
    let blocked = false;
    req.onerror = req.onblocked = () => {
      blocked = true;
      reject(new Error('Storage unavailable'));
    };
    req.onsuccess = () => {
      const db = req.result;
      if (blocked) return db.close();
      try {
        const tx = db.transaction('reviews', action === 'load' ? 'readonly' : 'readwrite');
        const store = tx.objectStore('reviews');
        const op = action === 'save' ? store.put(contents, 'latest') :
          action === 'load' ? store.get('latest') : store.delete('latest');
        tx.oncomplete = () => resolve(op.result);
        tx.onabort = () => reject(new Error('Storage transaction failed'));
      } catch (e) { reject(e); }
      finally { db.close(); }
    };
  });
}

async function assessFile(encoded, file, kind) {
  check(file.size > 0 && file.size <= (kind === 1 ? 1048576 : 65536));
  const moduleBytes = Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
  const {instance} = await WebAssembly.instantiate(moduleBytes, {});
  const api = instance.exports;
  const input = api.reserve_input(file.size);
  check(input > 0);
  const bytes = new Uint8Array(await file.arrayBuffer());
  check(bytes.length === file.size);
  new Uint8Array(api.memory.buffer, input, bytes.length).set(bytes);
  const length = api.assess_input(kind);
  check(length > 0 && length < 1024);
  const result = new Uint8Array(api.memory.buffer, api.output_address(), length);
  const text = new TextDecoder('utf-8', {fatal:true}).decode(result);
  if (kind !== 4) return parse(text)[0];
  const rules = JSON.parse(text);
  check(rules.schema === 'foxforge.meraki-rules.v1' && rules.authorized === false);
  return rules;
}

function start() {
  const byId = id => document.getElementById(id);
  const source = byId('source'), query = byId('search'), metric = byId('metric');
  const file = byId('file'), status = byId('status'), controls = byId('controls');
  const table = byId('records'), plot = byId('plot'), text = byId('caption');
  let rows = [], demo = false, handle;
  const password = byId('phrase'), confirmPhrase = byId('confirm-phrase'), unlock = byId('unlock');
  byId('protection').hidden = !globalThis.crypto?.subtle;
  function resetPhrase() {
    password.value = confirmPhrase.value = '';
  }
  byId('protection').ontoggle = e => { if (!e.target.open) resetPhrase(); };
  const rules = byId('rules');
  function dismissRules() {
    rules.hidden = true;
    byId('rule-summary').textContent = byId('rule-issues').textContent = '';
  }
  byId('close-rules').onclick = dismissRules;
  function showRules(r) {
    byId('rule-summary').textContent = [
      r.decision === 'hold' ? 'Hold' : 'Human review required', r.rules + ' rules',
      r.distinct_vlans + ' specific VLANs', r.trust + ' trust incoming DSCP',
      r.mark_46 + ' mark 46', r.mark_zero + ' mark 0'
    ].join(' · ');
    byId('rule-issues').textContent = r.ambiguous + ' ambiguous, ' + r.duplicate_pairs +
      ' duplicate pairs, ' + r.action_overlaps + ' overlapping pairs with different actions. ' +
      (r.first_pair ? 'Check rows ' + r.first_pair.join(' and ') + ' first. ' : '') +
      'Verify switch rule order separately.';
    rules.hidden = false;
  }
  const engine = byId('engine').content.textContent;
  const rawfile = byId('rawfile');
  byId('raw').hidden = !engine || typeof WebAssembly === 'undefined';
  const pick = byId('pick'), reload = byId('reload'), zip = byId('zip');
  pick.hidden = reload.hidden = typeof window.showOpenFilePicker !== 'function';
  zip.hidden = typeof CompressionStream !== 'function';
  const titles = {review_required: 'Review', hold: 'Hold', blocked: 'Blocked'};
  const metrics = {max_loss_percent: '%', max_jitter_ms: 'ms', max_one_way_ms: 'ms', max_probe_latency_ms: 'ms'};

  function draw(found) {
    plot.replaceChildren();
    if (!source.value && new Set(found.map(r => r.source)).size > 1) {
      text.textContent = 'Select a single source to compare summaries.';
      return;
    }
    const points = prepare(found, metric.value);
    const peak = Math.max(...points.map(p => p.value ?? -1));
    if (peak < 0) {
      text.textContent = found.length ? 'This metric has no readings here.' : 'No matching reports.';
      return;
    }
    text.textContent = 'Peak ' + peak + ' ' + metrics[metric.value] + ' · Last ' + points.length +
      ' matching reports in import order. A dash means no reading.';
    for (const p of points) {
      const bar = document.createElement('span');
      bar.title = '#' + p.id + ' · ' + (p.value ?? 'Missing');
      bar.className = p.state;
      if (p.value === null) bar.textContent = '–';
      else bar.style.height = (peak ? p.value / peak * 100 : 0) + '%';
      plot.append(bar);
    }
  }

  function render() {
    const found = filter(rows, source.value, query.value);
    byId('mode').textContent = demo ? 'Fictional examples' : 'Local review';
    byId('total').textContent = found.length + ' / ' + rows.length;
    byId('blocked').textContent = found.filter(r => r.decision === 'blocked').length;
    byId('held').textContent = found.filter(r => r.decision === 'hold').length;
    byId('review').textContent = found.filter(r => r.decision === 'review_required').length;
    byId('clear').disabled = !rows.length;
    reload.disabled = !handle;
    pick.disabled = demo;
    unlock.disabled = demo;
    byId('seal').disabled = byId('download').disabled = zip.disabled = byId('save').disabled = demo || !rows.length;
    byId('example').disabled = !!rows.length;
    rawfile.disabled = file.disabled = demo;
    byId('empty').hidden = found.length > 0;
    table.replaceChildren();
    for (const r of found.slice().reverse()) {
      const tr = document.createElement('tr');
      const calls = r.source === 'cisco' || r.source === 'teams';
      const values = [r.id, sources[r.source], titles[r.decision], r.samples, r.incomplete,
        r.violations, r.max_probe_latency_ms, r.max_one_way_ms, r.max_jitter_ms, r.max_loss_percent,
        calls ? r.inbound : null, calls ? r.outbound : null];
      values.forEach((value, i) => {
        const cell = tr.insertCell();
        cell.textContent = value ?? '–';
        if (i === 2) cell.className = r.decision;
      });
      table.append(tr);
    }
    draw(found);
  }

  function load(next, message, synthetic = false) {
    dismissRules();
    resetPhrase();
    rows = next;
    handle = undefined;
    demo = synthetic;
    source.value = query.value = '';
    status.textContent = message;
    render();
  }
  rawfile.onchange = async () => {
    const chosen = rawfile.files[0];
    if (!chosen || demo) return;
    rawfile.value = '';
    dismissRules();
    controls.disabled = true;
    try {
      const kind = Number(byId('kind').value);
      check(kind === 4 || rows.length < 200);
      const report = await assessFile(engine, chosen, kind);
      if (kind === 4) {
        showRules(report);
        status.textContent = 'Switch rule audit complete. Voice reports are unchanged.';
        return;
      }
      load([...rows, report], 'Assessed locally. Only the summary was added.');
    } catch {
      status.textContent = 'Nothing added. Check format, size, session limit and browser support for WebAssembly.';
    } finally { controls.disabled = false; }
  };
  file.onchange = async () => {
    const chosen = file.files[0];
    if (!chosen || demo) return;
    file.value = '';
    controls.disabled = true;
    try {
      const more = await readReports(chosen, rows.length);
      load(rows.concat(more), 'Added ' + more.length + ' report(s). Save or export to keep your changes.');
    } catch {
      status.textContent = 'Nothing added. Select a valid FoxForge QoS report or backup up to 128 KiB. Limit 200 reports.';
    } finally { controls.disabled = false; }
  };
  byId('example').onclick = () => {
    load(parse(byId('samples').content.textContent), 'Clear these fictional reports before importing your own.', true);
  };
  byId('clear').onclick = () => {
    if (demo || confirm('Discard this session? The saved snapshot will stay in this browser.')) {
      load([], 'Session cleared.');
    }
  };
  unlock.onchange = async () => {
    const file = unlock.files[0];
    if (!file || demo) return;
    unlock.value = '';
    controls.disabled = true;
    try {
      const more = await unseal(file, password.value, rows.length);
      load(rows.concat(more), 'Opened encrypted backup. Reports are now in memory.');
    } catch {
      status.textContent = 'Nothing added. Check the backup, passphrase and session limit.';
    } finally { resetPhrase(); controls.disabled = false; }
  };
  async function download(gzip, protect = false) {
    controls.disabled = true;
    try {
      parse(JSON.stringify(rows));
      const a = document.createElement('a');
      if (protect) check(password.value === confirmPhrase.value);
      const data = protect ? await seal(rows, password.value) : await archive(rows, gzip);
      a.href = URL.createObjectURL(data);
      a.download = 'foxforge-review.local.' + (protect ? 'ffq' : gzip ? 'json.gz' : 'json');
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 30000);
      status.textContent = protect ? 'Encrypted download requested. Verify it before clearing.' : 'Unencrypted download requested.';
    } catch {
      status.textContent = protect ? 'No export. Check the two passphrases and Web Crypto support.' : 'Export failed.';
    } finally { resetPhrase(); controls.disabled = false; }
  }
  byId('download').onclick = () => download(false);
  zip.onclick = () => download(true);
  byId('seal').onclick = () => download(false, true);
  const refresh = coalesce(async () => {
    controls.disabled = true;
    try {
      const next = await follow(rows, await handle.getFile());
      const count = next.length - rows.length;
      rows = next;
      render();
      status.textContent = 'Checked local file. Added ' + count + ' new report(s).';
    } finally { controls.disabled = false; }
  }, () => {
    status.textContent = 'Session unchanged. Check file permissions, format and the order of previous reports.';
  });
  pick.onclick = async () => {
    controls.disabled = true;
    try {
      const [chosen] = await window.showOpenFilePicker({multiple:false});
      handle = chosen;
      await refresh();
      reload.disabled = false;
    } catch { status.textContent = 'No new file selected.'; }
    finally { controls.disabled = false; }
  };
  reload.onclick = refresh;
  for (const action of ['save', 'load', 'delete']) {
    byId(action).onclick = async () => {
      const warning = {save: 'Store all reports unencrypted and replace any previous snapshot?',
        load: 'Replace your current session from browser storage?', delete: 'Delete the saved snapshot? The current session will stay open.'};
      if (!confirm(warning[action])) return;
      controls.disabled = true;
      try {
        const raw = await stored(action, JSON.stringify(rows));
        if (action === 'load') {
          if (raw === undefined) status.textContent = 'No snapshot saved in this browser.';
          else load(parse(raw), 'Saved snapshot restored.');
        } else status.textContent = action === 'save' ? 'Saved in this browser.' : 'Saved snapshot deleted.';
      } catch {
        status.textContent = 'Storage unavailable or invalid. Use a JSON backup instead.';
      } finally { controls.disabled = false; }
    };
  }
  query.oninput = source.onchange = metric.onchange = render;
  render();
}

if (typeof document !== 'undefined') start();
else if (typeof module !== 'undefined') module.exports = {parse, filter, prepare, readReports, archive, follow, coalesce, assessFile, seal, unseal};
