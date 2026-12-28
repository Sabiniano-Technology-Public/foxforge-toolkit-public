const https = require('node:https');
const http = require('node:http');
const path = require('node:path');

function send(res, status, body = {}) {
  res.writeHead(status,{'content-type':'application/json','cache-control':'no-store','connection':'close'});
  res.end(JSON.stringify(body));
}
async function serve() {
  const [,file,dir] = process.argv.slice(1);
  const {master,reader,writer} = await json(process.stdin,1024);
  assert(new Set([master,reader,writer]).size === 3);
  const roles = {GET:bytes(reader), PUT:bytes(writer)};
  const cert = fs.readFileSync(path.join(dir,'tls.crt'));
  const keyPath = path.join(dir,'tls.key');
  const mode = fs.lstatSync(keyPath);
  assert(mode.isFile() && !(mode.mode & 0o077));
  const x509 = new crypto.X509Certificate(cert);
  assert(x509.checkIP('127.0.0.1') && Date.parse(x509.validFrom)<=Date.now() && Date.parse(x509.validTo)>Date.now());
  const db = openStore(file,bytes(master),'vault',true);
  const socketDir = fs.mkdtempSync(path.join(require('node:os').tmpdir(),'ff-vault-'));
  const socket = path.join(socketDir,'service');
  const service = http.createServer(async (req,res) => {
    try {
      const alias = req.url.slice(4);
      if (req.method === 'GET') {
        const item = db.transaction()[alias];
        return item ? send(res,200,item) : send(res,404);
      }
      const {value,expected} = await json(req,8192);
      assert(typeof value === 'string' && value.length && value.length<=4096);
      assert(Number.isSafeInteger(expected) && expected>=0);
      db.transaction(records=>{
        if ((records[alias]?.version || 0) !== expected) throw Error('stale');
        records[alias] = {version:expected+1,value};
      });
      send(res,200,{version:expected+1});
    } catch (err) { send(res,err.message === 'stale' ? 409 : 400); }
  });
  const edge = https.createServer({
    cert,key:fs.readFileSync(keyPath),minVersion:'TLSv1.3',requestTimeout:5000,
    headersTimeout:5000,handshakeTimeout:5000,maxHeaderSize:2048,
  }, async (req,res)=>{
    try {
      if (req.method === 'GET' && req.url === '/certificate')
        return send(res,200,{fingerprint:x509.fingerprint256,expires:x509.validTo});
      if (!['GET','PUT'].includes(req.method) || !/^\/v1\/[a-z][a-z0-9-]{0,47}$/.test(req.url))
        return send(res,404);
      const match = /^Bearer ([0-9a-f]{64})$/.exec(req.headers.authorization || '');
      if (!match || !crypto.timingSafeEqual(bytes(match[1]),roles[req.method]))
        return send(res,403);
      const body = req.method === 'PUT' ? JSON.stringify(await json(req,8192)) : '';
      const upstream = http.request({socketPath:socket,path:req.url,method:req.method,agent:false,
        headers:{'content-length':Buffer.byteLength(body)}}, reply=>{
        res.writeHead(reply.statusCode,reply.headers);
        reply.pipe(res);
      });
      upstream.setTimeout(4000,()=>upstream.destroy());
      upstream.on('error',()=>{ if (!res.headersSent) send(res,502); else res.destroy(); });
      upstream.end(body);
    } catch { send(res,400); }
  });
  edge.maxConnections = 12;
  edge.setTimeout(6000);
  const stop = () => {
    edge.close();
    edge.closeAllConnections();
    service.close(()=>{db.close();fs.rmdirSync(socketDir);});
    service.closeAllConnections();
  };
  const life = setTimeout(stop,Math.min(3600000,Date.parse(x509.validTo)-Date.now()));
  process.once('SIGTERM',()=>{clearTimeout(life);stop();});
  const fail = () => { process.exitCode=1; clearTimeout(life); stop(); };
  service.once('error',fail);
  edge.once('error',fail);
  service.listen(socket,()=>edge.listen(0,'127.0.0.1',()=>{
    console.log(JSON.stringify({port:edge.address().port}));
  }));
}
serve().catch(()=>{process.exitCode=1;});
