// Everything here is made up.
const P={dusk:["#1b1440","#7a2f6b","#f08a5d","#ffd59a","#150f28"],ice:["#06142b","#1d6f8f","#4d7ea8","#7ff0c8","#071426"],gold:["#3a1c12","#b5532a","#f3a64b","#ffe7ae","#1c0e0a"],night:["#050a1e","#12305c","#2d5f8a","#f4ecd0","#040812"],rose:["#2a0f33","#a03a6a","#f39aa0","#ffe3cf","#1d0b22"],mars:["#2b0d1a","#94392c","#e08a4a","#ffcf9b","#2a0f12"],neon:["#0d0628","#5a1e8c","#d6408f","#ff6fae","#0a0418"],moss:["#0b1f22","#2d5d57","#8fb59a","#f4edc4","#081413"],deep:["#0a3a52","#2a8fa3","#0a3042","#9fe8e4","#03111b"],void:["#0a0720","#4b2a8f","#2a7aa8","#ffc98a","#05030f"],steel:["#1a2230","#5b6f86","#b9c4cd","#fff1d6","#10161f"],candy:["#4bb7d6","#8fd8d0","#ffe3a6","#ffd35c","#2a1f4a"],blood:["#14060c","#5a1220","#b5422f","#ffb27a","#0b0306"]};
const M=(title,year,scene,pal,font,top,genres,rating,mins,plot,sub)=>({title,name:title.replace(/\|/g," "),year,scene,pal:P[pal],font,top,genres,rating,mins,plot,sub});
exports.movies=[
M("The Lamp|at Farrow|Point",2026,"lighthouse","night","serif",false,["Mystery","Drama"],"8.1",124,"When the light at Farrow Point goes out for the first time in ninety years, its last keeper has one night to find out who, or what, is keeping the ships away.","Someone has to keep it lit"),
M("Red Dune|Express",2026,"train","mars","impact",true,["Adventure","Science fiction"],"7.8",131,"Eleven strangers, one train, and four thousand kilometres of desert that nobody has crossed twice.","The last train across the desert"),
M("The Paper|Astronaut",2026,"astronaut","void","gothic",true,["Family","Adventure"],"8.4",108,"A boy who builds rockets out of newspaper gets an answer to the message he folded inside one of them.","Fold. Launch. Dream."),
M("Neon Orchard",2026,"road","neon","din",true,["Thriller","Action"],"7.3",117,"A getaway driver has until sunrise to return a car she never knew she had stolen.","Drive until sunrise"),
M("Below the|Ice Line",2025,"deep","deep","impact",false,["Thriller"],"7.6",112,"Six hundred metres under the polar ice, the crew of the Marigold hears somebody knocking.","Somebody is knocking"),
M("Winter at|Number Nine",2025,"cabin","moss","pala",true,["Drama","Romance"],"7.9",103,"Two people book the same cabin for the same week, and the snow makes the decision for them.","One cabin. Two bookings."),
M("Mango|Season",2026,"balloons","candy","treb",false,["Comedy","Family"],"8.0",98,"Three generations, one runaway fruit stall, and the balloon festival nobody in the village agreed to.","A very ripe comedy"),
M("Sixteen|Bridges",2025,"bridge","steel","din",false,["Crime","Drama"],"7.7",126,"An engineer inspects the bridges of a city that would rather not know what is holding them up.",""),
M("The|Clockmender",2025,"gears","gold","serif",false,["Fantasy","Mystery"],"8.2",119,"Every clock in Aldermoor stops at the same minute. The only man who can repair them remembers why.","Time is out of order"),
M("Bright Little|Monsters",2026,"monsters","candy","black",true,["Animation","Family"],"7.5",91,"Under every bed lives somebody who is just as scared of you.","Who's scared of who?"),
M("Two Tickets|North",2025,"snow","ice","gothic",true,["Romance","Comedy"],"7.2",105,"He bought two tickets to see the northern lights. She only wanted to share the taxi.",""),
M("Umbrella|Weather",2026,"rain","blood","serif",true,["Crime","Thriller"],"7.9",121,"In a city where it hasn't stopped raining for a year, a private detective follows the only man without an umbrella.","It never stops"),
M("Captain|Marrow",2025,"boat","gold","pala",true,["Adventure"],"7.1",114,"She inherited a ship, a debt and a very bad map.","A ship. A debt. A bad map."),
M("Ember|Hollow",2025,"house","blood","serif",true,["Horror"],"6.9",97,"The house on the hill has been for sale for forty years. Tonight, someone made an offer.","Viewings after dark"),
M("The Long Walk|to Luna",2026,"walker","dusk","thin",true,["Science fiction","Drama"],"8.3",138,"The mission went well. The way home is on foot.",""),
M("High|Meadow",2024,"mountains","rose","gothic",false,["Drama"],"7.4",109,"A shepherd, a satellite engineer and a summer without signal.",""),
M("Skyline|Serenade",2024,"city","dusk","treb",true,["Music","Romance"],"7.0",111,"Two rooftop musicians have never met, but they have been playing together for a year.",""),
M("Fog|Cartographer",2024,"forest","steel","pala",true,["Mystery"],"7.6",116,"Maps of the valley never agree. She was sent to find out which one is lying.",""),
];
exports.series=[
M("The Night|Ferry",2026,"boat","night","din",true,["Mystery","Drama"],"8.6",48,"Every night at 23:10 the ferry leaves with one passenger more than it sold tickets. Purser Ines Valloway starts to count.","Mind the gap"),
M("Station|Kestrel",2026,"space","void","impact",false,["Science fiction"],"8.3",52,"The crew of a forgotten relay station receives a distress call. It was sent from their own station, eleven days from now.",""),
M("Harrow|Lane",2025,"rain","steel","serif",true,["Crime"],"8.0",55,"One street, eight front doors, and a detective who grew up behind the last one.",""),
M("Copper|& Clay",2025,"desert","gold","pala",false,["History","Drama"],"7.8",50,"Two families of potters, one river, and an empire that wants both.",""),
M("Northbound",2026,"snow","ice","gothic",true,["Documentary"],"8.8",44,"A small crew follows the longest railway in the north, one village at a time.",""),
M("The|Allotment",2024,"balloons","rose","treb",false,["Comedy"],"8.1",28,"Five plots, nine gardeners, and a marrow that must not be named.",""),
M("Lowlight",2026,"city","neon","din",true,["Thriller"],"7.9",47,"She photographs the city at night. Last Tuesday, it started to pose.",""),
M("Grimsdyke|Manor",2025,"house","moss","serif",true,["Comedy","Horror"],"7.7",31,"Britain's worst haunted house gets a new manager, and a deadline.",""),
M("Deep|Field",2024,"astronaut","dusk","thin",true,["Science fiction"],"8.2",53,"",""),
M("Tall|Pines",2025,"cabin","gold","pala",true,["Drama"],"7.5",46,"",""),
M("Coastline",2024,"lighthouse","rose","gothic",false,["Documentary"],"8.4",42,"",""),
M("Pixel|Street",2026,"road","dusk","black",true,["Animation","Comedy"],"7.6",24,"",""),
];
const ch=(name,group,logo,shows)=>({name,group,logo,shows});
exports.channels=[
ch("Mango One","Entertainment",{text:"mango|1",font:"Century Gothic",weight:700,color:"#ffffff",accent:"#f59e3c",on:"#2a120a"},["The Morning Table","Homes by the Sea","Lunch with Lena","The Great Shed Build","Quizmaster","Town & Tide","Mango News at Six","The Night Ferry","Late with Otis"]),
ch("Mango Two","Entertainment",{text:"mango|2",font:"Century Gothic",weight:700,color:"#ffffff",accent:"#37b6a4"},["Garden Rescue Squad","Antiques in the Attic","The Repair Yard","Canal Diaries","Bake or Break","The Allotment","Copper & Clay","Film: High Meadow","Night Owls"]),
ch("Planet Wild UHD","Documentaries",{text:"PLANET|WILD",font:"Bahnschrift",weight:700,space:4,color:"#eaf6e6",accent:"#3f9b57"},["Rivers of Ice","Night on the Savanna","Island of Foxes","The Secret Reef","Valley of the First Light","Kingdom of Moss","Northbound","Oceans After Dark","Wings"]),
ch("Arena Sport 1","Sport",{text:"ARENA|1",font:"Impact",weight:400,space:3,color:"#ffffff",accent:"#d8333f"},["Morning Kick-off","Cycling: Hill Classic","Tennis: Harbour Open","Classic Finals","Football: Build-up","Live: Rovers v Harbour City","Match Review","Boxing Night","Highlights"]),
ch("Arena Sport 2","Sport",{text:"ARENA|2",font:"Impact",weight:400,space:3,color:"#ffffff",accent:"#2c6fd6"},["Athletics","Sailing: Round the Isles","Rugby Replay","Darts Live","Snooker: Quarter-final","Basketball Live","Motor Week","Surf Diaries","Replay"]),
ch("Arena 4K","Sport",{text:"ARENA|4K",font:"Impact",weight:400,space:3,color:"#ffffff",accent:"#f59e3c",on:"#20100a"},["Slow TV: Stadium","Tennis: Harbour Open","Cycling: Hill Classic","Best of 4K","Football: Build-up","Live: Rovers v Harbour City","Goals of the Week","Boxing Night","Highlights"]),
ch("Beacon News","News",{text:"BEACON",font:"Segoe UI Black",color:"#ffffff",box:"#a81e2c",space:4},["Beacon Breakfast","Markets Today","Newsroom","World in Focus","Newsroom Live","The Six","The Interview","Newsnight Desk","Overnight"]),
ch("Cinema Ember","Movies",{text:"ember|cinema",font:"Georgia",weight:700,color:"#ffcf8a",accent:"#6a2030"},["Fog Cartographer","Two Tickets North","Captain Marrow","Skyline Serenade","The Clockmender","Sixteen Bridges","The Lamp at Farrow Point","Umbrella Weather","Ember Hollow"]),
ch("Little Pips","Kids",{text:"little|pips",font:"Trebuchet MS",weight:700,color:"#ffe08a",accent:"#e8607a"},["Pip & Pop","Bright Little Monsters","Tractor Tom's Farm","Story Boat","Pixel Street","Captain Sock","Bedtime Stars","Goodnight Garden","Lullabies"]),
ch("Kitchen 24","Lifestyle",{text:"kitchen|24",font:"Georgia",weight:700,color:"#ffffff",accent:"#d9772c"},["Bread Before Dawn","Five Ingredients","Market Day","Spice Route","One Pot Wonders","Street Food Nights","The Pastry Room","Supper Club","Repeat Serving"]),
ch("Pulse Music","Music",{text:"PULSE",font:"Segoe UI Black",space:10,color:"#ff7ac0"},["Wake Up Mix","Indie Hour","Vinyl Stories","Charts","Live Sessions","Festival Flashback","Dance Floor","Late Lounge","Night Mix"]),
ch("Retro Reels","Movies",{text:"RETRO|reels",font:"Bahnschrift",weight:700,space:5,color:"#9fe0d8",accent:"#b5532a"},["Silent Sundays","The Tin Detective","Harbour Lights","Matinee","The Velvet Case","Drive-in Double","Moon over Milton","Midnight Reel","Credits"]),
];
exports.people=["Idony Farthingale","Tobin Achterberg","Maro Quillfeather","Selby Oduwolle","Wren Castellane","Jorah Pemberwick"];
exports.palettes=P;

exports.faces=[{hair:"long",hc:"#7a3b22",skin:"#f2c7a5",top:"#2f6f7a",bg:["#f2b56b","#c9653b"]},{hair:"short",hc:"#2b2320",skin:"#d9a27c",top:"#39465e",beard:true,bg:["#8fb3c9","#46637f"]},{hair:"curls",hc:"#2a1a18",skin:"#8f5a3c",top:"#d98a2f",bg:["#d9a0b8","#8a4a74"]},{hair:"short",hc:"#17110f",skin:"#6f432d",top:"#e6dccb",glasses:true,bg:["#9ccfb4","#3f8272"]},{hair:"bun",hc:"#d8b36a",skin:"#f6d3b8",top:"#8c2f3d",bg:["#b9a7e0","#6a58a8"]},{hair:"bald",hc:"#a9a3a0",skin:"#e8b896",top:"#24303f",beard:true,glasses:true,bg:["#f0cf8a","#b98a3a"]}];