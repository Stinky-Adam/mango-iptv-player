const fs=require("fs"),path=require("path"),{spawn}=require("child_process");const K=require("./catalog.cjs");const only=process.argv[2];
const edge=["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe","C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(fs.existsSync);
const jobs=[];const slug=s=>s.toLowerCase().replace(/[^a-z0-9]+/g,"-");
[...K.movies.map(x=>["m",x]),...K.series.map(x=>["s",x])].forEach(([k,x],i)=>{const o={scene:x.scene,pal:x.pal,seed:i*7+11};jobs.push([`${k}-${slug(x.name)}.jpg`,"draw",{...o,w:500,h:750,title:x.title,font:x.font,top:x.top,sub:x.sub}]);jobs.push([`${k}-${slug(x.name)}-wide.jpg`,"draw",{...o,w:1600,h:900}]);jobs.push([`t-${slug(x.name)}.png`,"mark",{title:x.title,font:x.font}])});
const sc=["boat","lighthouse","rain","city","bridge","sea","house","forest"];const ps=["night","steel","ice","dusk","blood","moss","night","void"];for(let i=0;i<8;i++)jobs.push([`e-${i+1}.jpg`,"draw",{scene:sc[i],pal:K.palettes[ps[i]],seed:400+i*13,w:480,h:270}]);
jobs.push(["live-wild.jpg","draw",{scene:"mountains",pal:["#20345c","#c96a5a","#ffc98f","#fff0c9","#1b1a2c"],seed:91,w:2304,h:1296}],["live-one.jpg","draw",{scene:"boat",pal:K.palettes.night,seed:33,w:2304,h:1296}]);
K.faces.forEach((x,i)=>jobs.push([`p-${i+1}.jpg`,"face",x]));for(const x of K.channels)jobs.push([`c-${slug(x.name)}.png`,"logo",x.logo]);
(async()=>{const b=spawn(edge,["--headless=new","--disable-gpu","--no-first-run","--remote-debugging-port=9444","--user-data-dir="+path.join(__dirname,"edge"),"about:blank"],{stdio:"ignore"});
let p;for(let i=0;i<60&&!p;i++){await new Promise(r=>setTimeout(r,200));try{p=(await(await fetch("http://127.0.0.1:9444/json")).json()).find(x=>x.type==="page")}catch{}}
const ws=new WebSocket(p.webSocketDebuggerUrl);await new Promise(r=>ws.onopen=r);let id=0;const w={};ws.onmessage=e=>{const m=JSON.parse(e.data);w[m.id]?.(m)};const run=x=>new Promise(r=>{w[++id]=r;ws.send(JSON.stringify({id,method:"Runtime.evaluate",params:{expression:x,returnByValue:true}}))});
let r=await run(fs.readFileSync("art.js","utf8")+";1");if(r.result.exceptionDetails)console.log(r.result.exceptionDetails.exception.description);
for(const[n,f,o]of jobs){if(only&&!n.includes(only))continue;r=await run(`${f}(${JSON.stringify(o)})`);const v=r.result.result?.value;if(!v){console.log(n,r.result.exceptionDetails?.exception?.description);continue}fs.writeFileSync("art/"+n,Buffer.from(v.split(",")[1],"base64"))}
console.log(jobs.length,"pictures");ws.close();b.kill()})();
