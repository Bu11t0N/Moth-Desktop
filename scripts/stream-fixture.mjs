// Called only by the loopback VLESS integration test. Receives synthetic
// proxy credentials via stdin. Never inherits the system HTTP proxy.
import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import http from "node:http";
import h2 from "node:http2";
import tls from "node:tls";
import { setTimeout as delay } from "node:timers/promises";
const {port,username,password}=JSON.parse(readFileSync(0,"utf8"));
const auth=Buffer.from(username+":"+password).toString("base64");
const fixture=name=>readFileSync(new URL("../crates/moth-engine/tests/fixtures/public-test-only."+name,import.meta.url));
const cert=fixture("pem");
const host="127.0.0.1";
const servername="protocol.fixture.moth.invalid";
const duration=Number(process.env.MOTH_STREAM_SECONDS);
assert(Number.isInteger(duration)&&duration>=2&&duration<=3600);
const deadline=setTimeout(()=>process.exit(2),(duration+45)*1000);
const server=h2.createSecureServer({key:fixture("key"),cert,allowHTTP1:true});
const block=randomBytes(65536);
const digest=createHash("sha256");
for(let i=0;i<512;i++)digest.update(block);
const bulkHash=digest.digest("hex");
server.on("request",async(req,res)=>{
  if(req.url==="/events"){
    res.writeHead(200,{"content-type":"text/event-stream"});
    for(let i=0;i<duration;i++){
      res.write("data: "+i+"\n\n");
      await delay(1000);
    }
    res.end();
  } else {
    res.writeHead(200,{"content-type":"application/octet-stream"});
    for(let i=0;i<512;i++)if(!res.write(block))await once(res,"drain");
    res.end();
  }
});
const accept=key=>createHash("sha1").update(key+"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
server.on("upgrade",async(req,socket)=>{
  socket.write("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: "+accept(req.headers["sec-websocket-key"])+"\r\n\r\n");
  for(let i=0;i<duration;i++){
    socket.write(Buffer.from([0x82,1,i%256]));
    await delay(1000);
  }
  socket.end(Buffer.from([0x88,2,3,232]));
});
server.listen(0,host);
await once(server,"listening");
async function channel(alpn) {
  const request=http.request({host,port,method:"CONNECT",agent:false,path:host+":"+server.address().port,headers:{"Proxy-Authorization":"Basic "+auth}});
  request.end();
  const [response,socket,head]=await once(request,"connect");
  assert.equal(response.statusCode,200);
  assert.equal(head.length,0);
  const channel=tls.connect({socket,servername,ca:cert,ALPNProtocols:[alpn]});
  await once(channel,"secureConnect");
  assert(channel.authorized);
  assert.equal(channel.alpnProtocol,alpn);
  return channel;
}
async function websocket(){
  const socket=await channel("http/1.1");
  const key=randomBytes(16).toString("base64");
  socket.write("GET /socket HTTP/1.1\r\nHost: "+servername+"\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: "+key+"\r\nSec-WebSocket-Version: 13\r\n\r\n");
  const frames=[];
  for await (const chunk of socket)frames.push(chunk);
  const raw=Buffer.concat(frames);
  const end=raw.indexOf("\r\n\r\n");
  assert(end>0&&raw.subarray(0,end).toString().includes(accept(key)));
  const expected=[];
  for(let i=0;i<duration;i++)expected.push(0x82,1,i%256);
  expected.push(0x88,2,3,232);
  assert(raw.subarray(end+4).equals(Buffer.from(expected)));
}
async function multiplex(){
  const socket=await channel("h2");
  const client=h2.connect("https://"+servername,{createConnection:()=>socket});
  async function bulk(){
    const hash=createHash("sha256");
    for await(const chunk of client.request({":path":"/bulk"}))hash.update(chunk);
    assert.equal(hash.digest("hex"),bulkHash);
  }
  async function events(){
    let body="";
    for await(const chunk of client.request({":path":"/events"}))body+=chunk;
    assert.equal(body,Array.from({length:duration},(_,i)=>"data: "+i+"\n\n").join(""));
  }
  try {await Promise.all([events(),bulk(),bulk()]);} finally {client.close();}
}
try {
  await Promise.all([multiplex(),websocket()]);
  console.log("Verified HTTP/2 SSE, 64 MiB SHA-256 and WSS over loopback for %d seconds",duration);
} finally {server.close();clearTimeout(deadline);}
