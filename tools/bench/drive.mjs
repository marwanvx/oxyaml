
import {spawn} from 'node:child_process'; import fs from 'node:fs';
const [cmd,...args]=process.argv[2].split(' '); const fileP=process.argv[3]; const schema=process.argv[4];
const p=spawn(cmd,args,{stdio:['pipe','pipe','ignore']});
let peak=0; const samp=setInterval(()=>{try{const s=fs.readFileSync('/proc/'+p.pid+'/status','utf8');const m=s.match(/VmRSS:\s+(\d+)/);if(m)peak=Math.max(peak,+m[1]);}catch{}},10);
let buf=Buffer.alloc(0),id=0;const pend={};const diagW=[];
p.stdout.on('data',d=>{buf=Buffer.concat([buf,d]);for(;;){const h=buf.indexOf('\r\n\r\n');if(h<0)break;const len=+/Content-Length: (\d+)/i.exec(buf.slice(0,h).toString())[1];if(buf.length<h+4+len)break;const msg=JSON.parse(buf.slice(h+4,h+4+len).toString());buf=buf.slice(h+4+len);
 if(msg.id!==undefined&&pend[msg.id]&&!msg.method){pend[msg.id](msg);delete pend[msg.id];}
 else if(msg.method==='textDocument/publishDiagnostics'){diagW.splice(0).forEach(r=>r(msg));}
 else if(msg.id!==undefined&&msg.method){ // server request
   let result=null; if(msg.method==='workspace/configuration') result=msg.params.items.map(()=>({validate:true,completion:true,hover:true,schemaStore:{enable:false},schemas:schema?{[schema]:'*.yaml'}:{} ,maxItemsComputed:5000}));
   send({jsonrpc:'2.0',id:msg.id,result});}
}});
const send=o=>{const s=JSON.stringify(o);p.stdin.write('Content-Length: '+Buffer.byteLength(s)+'\r\n\r\n'+s);};
const req=(method,params)=>new Promise(r=>{const i=++id;pend[i]=r;send({jsonrpc:'2.0',id:i,method,params});});
const note=(method,params)=>send({jsonrpc:'2.0',method,params});
const diag=()=>new Promise(r=>diagW.push(r));
const T=()=>performance.now();
const uri='file://'+fileP; let text=fs.readFileSync(fileP,'utf8');
const out={};let t=T();
await req('initialize',{processId:process.pid,rootUri:'file://'+fileP.replace(/\/[^/]+$/,''),capabilities:{textDocument:{publishDiagnostics:{},completion:{completionItem:{snippetSupport:true}}},workspace:{configuration:true}}});
note('initialized',{});
note('workspace/didChangeConfiguration',{settings:{yaml:{validate:true,completion:true,hover:true,schemaStore:{enable:false},schemas:schema?{[schema]:'*.yaml'}:{},maxItemsComputed:5000}}});
out.initMs=+(T()-t).toFixed(1);
t=T(); let d=diag(); note('textDocument/didOpen',{textDocument:{uri,languageId:'yaml',version:1,text}}); let m=await d; out.openToDiagMs=+(T()-t).toFixed(1); out.diagCount=m.params.diagnostics.length;out.sample=[...new Set(m.params.diagnostics.map(x=>x.message))].slice(0,4);
// edits: change replicas value in a deployment near the end, 10 times, introduce a type error each other time
const lines=text.split('\n'); const li=lines.findLastIndex(l=>l.includes('replicas:'));
let tot=0,v=1;for(let k=0;k<10;k++){lines[li]='  replicas: '+(k%2?'"bad"':k+1);const nt=lines.join('\n');t=T();d=diag();note('textDocument/didChange',{textDocument:{uri,version:++v},contentChanges:[{text:nt}]});const dm=await d;tot+=T()-t;if(k==1)out.badEdit=dm.params.diagnostics.filter(x=>/bad|integer|type/i.test(x.message)).map(x=>x.message).slice(0,2);}
out.editToDiagAvgMs=+(tot/10).toFixed(1);
// completion inside last container spec: position at line after 'image:' line
const ci=lines.findLastIndex(l=>l.includes('image: nginx'));
t=T();const c=await req('textDocument/completion',{textDocument:{uri},position:{line:ci,character:10}});out.completionMs=+(T()-t).toFixed(1);
const items=(c.result&&(c.result.items||c.result))||[];out.completionItems=items.length;
t=T();await req('textDocument/hover',{textDocument:{uri},position:{line:li,character:4}});out.hoverMs=+(T()-t).toFixed(1);
out.peakRssMB=+(peak/1024).toFixed(1);
clearInterval(samp);p.kill();console.log(JSON.stringify(out));process.exit(0);
