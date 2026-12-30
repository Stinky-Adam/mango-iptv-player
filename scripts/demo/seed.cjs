const {DatabaseSync}=require("node:sqlite"),fs=require("fs"),path=require("path");const K=require("./catalog.cjs"),{eps,EP,EPD,B,slug}=require("./provider.cjs");
const folder=path.join(process.env.LOCALAPPDATA,"MangoIPTV-demo","cache");fs.mkdirSync(folder,{recursive:true});const d=new DatabaseSync(path.join(folder,"details.sqlite"));
d.exec("CREATE TABLE IF NOT EXISTS details (name TEXT PRIMARY KEY, data TEXT, saved INTEGER)");const put=(k,v)=>d.prepare("INSERT OR REPLACE INTO details VALUES (?,?,?)").run(k,JSON.stringify(v),Math.floor(Date.now()/1000));
// The same names as in details.rs, popular.rs and tmdb.rs: with these, nothing about a made-up title is asked from TMDB.
const ROLES=["Ines Marlowe","The purser","Captain Voss","Odile","The stranger","Old Tom"];
const actors=K.people.map((name,i)=>({id:-1-i,name,character:ROLES[i],photo:`${B}/art/p-${i+1}.jpg`}));
for(const [type,l,k,first,kind] of [[1,K.movies,"m",1,"movie"],[2,K.series,"s",1001,"series"]]){for(const [i,x] of l.entries()){
const name=type===1?`${x.name} - ${x.year}`:x.name,number=-first-i,poster=`${B}/art/${k}-${slug(x.name)}.jpg`;
put(`found:${type}:${name}`,{number,title:x.name,year:x.year,rating:x.rating,poster});
put(`from tmdb, with videos:${type}:${name}`,{title:x.name,year:String(x.year),description:x.plot||null,rating:x.rating,age:{label:["12A","PG","15","U"][i%4],country:"UK"},minutes:x.mins,genres:x.genres,cast:K.people,actors,directors:["Ottoline Brack"],poster,background:`${B}/art/${k}-${slug(x.name)}-wide.jpg`,logo:`${B}/art/t-${slug(x.name)}.png`,tmdb:number});
if(type===2)put(`episodes:${number}`,eps(x).map(e=>({season:e.season,episode:e.episode_num,title:x===K.series[0]?EP[e.episode_num-1]:`Episode ${e.episode_num}`,description:EPD[e.episode_num-1],image:e.info.movie_image,released:null})))}
put(`popular on TMDB:${kind}`,(type===1?[1,3,4,6,0,14,9,11,8,7,5,2]:[0,4,1,6,11,2,7,3]).map(i=>l[i]).map(x=>({title:x.name,year:x.year,series:type===2})))}
d.close();console.log("details ready");
