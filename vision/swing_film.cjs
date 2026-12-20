// Bake the two diagnostic views of an offline swing document at exact keys.
// Feed only a local, trusted export from vision.swing_orbit to the renderer.
const { chromium } = require("playwright-core");
const { pathToFileURL } = require("node:url");
const { writeFileSync, mkdirSync } = require("node:fs");
const { join } = require("node:path");

async function record(source, target, test) {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH,
    headless: true,
    args: ["--disable-gpu", "--enable-unsafe-swiftshader", "--use-angle=swiftshader",
           "--disable-background-networking", "--renderer-process-limit=2"]
  });
  try {
    const page = await browser.newPage({viewport:{width:1440,height:950}, reducedMotion:"reduce",offline:true});
    await page.goto(pathToFileURL(source).href);
    await page.waitForSelector("#pnum:not(:empty)", {timeout:15000});
    const ev = await page.evaluate(() => {
      play(false);
      if (!showRig) representation(true);
      if (!showRig || !fingers || !handTest) throw Error("Expected the detailed skeleton");
      window.panel = document.createElement("canvas");
      panel.width = 1440;
      panel.height = 940;
      return data.events;
    });
    const timeline=[];
    const take = async (kind, k, repeat) => {
      const jpg = await page.evaluate(([kind,k])=>{
        const c=panel.getContext("2d"), close=kind==="grip";
        const ink="#eef6fc",dim="#a6bacc", amber="#ffc27b",teal="#74f4d4";
        const type=(str,x,y,s,color=ink,bold=false,align="left")=>{
          c.fillStyle=color; c.font=(bold?"bold ":"")+s+"px Arial";
          c.textAlign=align;
          c.fillText(str,x,y);
        };
        c.fillStyle="#0b141e";c.fillRect(0,0,1440,940);
        W=H=720;
        if(screenCanvas.width!==720 || screenCanvas.height!==720) {
          renderer.setPixelRatio(1);renderer.setSize(W,H,false);
          overlay.width=W;overlay.height=H;
          ctx.setTransform(1,0,0,1,0,0);
        }
        if(close!==renderGrip()) {
          guideOn=close?detailGuides:wideGuides;
          syncControls();
        }
        spread=close?k:0;
        const frameKey=close?0:k;
        if(key!==frameKey)pose(frameKey);
        const pct=100*(1-k/30);
        const heading=close?"Two-hand overlap":el("phase").textContent;
        type(close?"01    /    GRIP TEST":"02    /    SWING",36,37,20,teal,true);
        type(heading,34,82,38,ink,true);
        type(close?"Closing the fingers":el("clock").textContent,1405,57,32,close?ink:k===impact?amber:ink,true,"right");
        type(close?"Separate articulation test":"Model time from impact",1405,84,19,dim,false,"right");
        for(let i=0;i<2;i++){
          const x=i*720;
          const gradient=c.createRadialGradient(x+362,444,25,x+362,444,620);
          gradient.addColorStop(0,"#263c50"); gradient.addColorStop(.68,"#152432"); gradient.addColorStop(1,"#111e2a");
          c.fillStyle=gradient;c.fillRect(x,104,720,720);
          selected=close?"grip":i?"line":"orbit";
          if(close) {
            detail=i?"under":"free";
            if(!i){
              detailDirection.set(.78,-.60,.46).normalize().applyQuaternion(equipment.quaternion);
              detailUp.set(0,0,1).applyQuaternion(equipment.quaternion);
            }
            zoom=1.2;
          } else {
            [yaw,pitch]=views[selected];
            zoom=i?1.07:1.04;
          }
          aim();render();
          c.drawImage(screenCanvas,x,104,720,720);
          c.drawImage(overlay,x,104,720,720);
          type(close?(i?"UNDERSIDE":"THUMB SIDE"):(i?"DOWN THE LINE":"OBLIQUE"),x+31,145,20,dim,true);
        }
        c.fillStyle="#344c60";c.fillRect(719,104,2,720);
        c.fillStyle="#344c60";c.fillRect(0,824,1440,4);
        c.fillStyle=close?teal:amber;
        c.fillRect(0,824,Math.round(1440*(close?pct/100:k/finalKey)),4);
        if(close){
          type("Lead   /   left",34,893,31,teal,true);
          type("Trail   /   right",379,893,31,"#ffac82",true);
          type("Finger closure",1404,866,20,dim,false,"right");
          type(Math.round(pct)+"%",1404,909,35,ink,true,"right");
        }else{
          const degree=x=>Math.abs(x)<.05?"0°":(x<0?"−":"")+Math.abs(x).toFixed(1)+"°";
          [["Hip turn",sampled(k,column("pelvis_deg")),ink],["Shoulder turn",sampled(k,column("shoulders_deg")),ink],
            ["Lead elbow bend",sampled(k,column("lead_deg")),teal],["Spine lean",sampled(k,column("spine_deg")),ink],
            ["Impact plane",guide.angle,amber]].forEach(([name,x,color],i)=>{
            type(name,34+286*i,865,22,dim);
            type(degree(x),34+286*i,909,36,color,true);
          });
        }
        return panel.toDataURL("image/jpeg",.972).split(",")[1];
      },[kind,k]);
      const name=kind+"-"+String(k).padStart(4,"0")+".jpg";
      writeFileSync(join(target,name), Buffer.from(jpg,"base64"));
      timeline.push({name,repeat});
      if(timeline.length%40===0)console.log(name);
    };
    mkdirSync(target,{recursive:true});
    for(const k of test?[30,12,0]:Array.from({length:31},(_,i)=>30-i))
      await take("grip",k,k===0?36:k===30?18:2);
    const poses=new Set(ev);
    if (!test) {
      for(let k=0;k<=ev[9];k+=4)poses.add(k);
      for(let k=ev[3]-6;k<ev[7]+40;k+=2)poses.add(k);
      for(let k=ev[5]-10;k<=ev[7]+7;k++)poses.add(k);
    }
    const holds=new Map([[ev[0],15],[ev[3],18],[ev[6],33],[ev[9],20]]);
    for(const k of [...poses].sort((a,b)=>a-b)) await take("swing",k,holds.get(k)||1);
    writeFileSync(join(target,"timeline.json"),JSON.stringify(timeline));
  } finally { await browser.close(); }
}
record(process.argv[2],process.argv[3],process.argv[4]==="--test")
  .then(()=>process.exit(0), error=>{console.error(error);process.exit(1);});
