// node vision/swing_compare.cjs Previous.html Revised.html frames [--line] [--test]
// Two trusted offline swing_orbit exports, rendered at a common camera and clock.
// Encode into a fresh folder with python -m vision.swing_film output/Review.mp4 frames
const { chromium } = require("playwright-core");
const { readFileSync, mkdirSync, writeFileSync, copyFileSync } = require("node:fs");
const { join } = require("node:path");

// This function runs in each offline viewer, where the animation bindings live.
function bindViewer() {
  play(false);
  representation(false);
  if (!fingers || !modelMeshes.length) throw Error("Expected a fitted model");
  for (const g of [wideGuides, detailGuides]) {
    Object.assign(g, { body: false, axes: false, plane: false, path: false });
  }
  const metrics = ["pelvis_deg", "shoulders_deg", "lead_deg", "trail_deg"].map(column);
  if (metrics.includes(-1)) throw Error("Missing comparison angles");
  return {
    count, impact, fps: data.fps, events: data.events,
    // Compute the union of both projected motion envelopes in metres.
    bounds(angle) {
      yaw = angle;
      pitch = 5;
      const c = Math.cos(pitch * rad), s = Math.sin(pitch * rad);
      const a = Math.sin(yaw * rad), b = Math.cos(yaw * rad);
      const right = vec(b, 0, -a), up = vec(-s*a, c, -s*b);
      const x = samplesForFit.map(p => right.dot(p));
      const y = samplesForFit.map(p => up.dot(p));
      return [Math.min(...x), Math.max(...x), Math.min(...y), Math.max(...y)];
    },
    draw(ctx2, k, grip, box, tint) {
      if (W !== 720 || H !== 720) {
        W = H = 720;
        renderer.setPixelRatio(1);
        renderer.setSize(W, H, false);
        overlay.width = overlay.height = W;
      }
      const guides = grip ? detailGuides : wideGuides;
      if (guideOn !== guides) {
        guideOn = guides;
        selected = grip ? "grip" : "face";
        syncControls();
        syncGrip();
      }
      if (grip) {
        detail = "under";
        zoom = 1.62;
        aim();
      } else {
        // Use the same orthographic frustum for every frame and both figures.
        const c = Math.cos(pitch * rad);
        const eye = vec(c*Math.sin(yaw*rad), Math.sin(pitch*rad), c*Math.cos(yaw*rad));
        camera.up.set(0,1,0);
        camera.position.copy(eye).multiplyScalar(10);
        pointAt(camera, vec(0,0,0));
        Object.assign(camera, box, { near: .01, far: 36 });
        camera.updateProjectionMatrix();
        camera.updateMatrixWorld();
        fill.intensity = 0;
      }
      if (k === key) render();
      else pose(k);
      if (key !== k || showRig) throw Error("Comparison pose mismatch");
      ctx2.drawImage(screenCanvas, 0, 0);
      if (!grip) {
        // A short trace ends at the clubface. Do not obscure the ball at rest.
        const first = Math.max(0, k - Math.round(.075 * data.fps));
        ctx2.save();
        ctx2.lineCap = "round";
        ctx2.lineWidth = 3;
        ctx2.strokeStyle = tint;
        for (let i = first; i < k; i++) {
          ctx2.globalAlpha = .9 * (i+1-first)/(k-first);
          ctx2.beginPath();
          ctx2.moveTo(...project(trace[i]));
          ctx2.lineTo(...project(trace[i+1]));
          ctx2.stroke();
        }
        ctx2.restore();
      }
      return { angles: metrics.map(i => sampled(k, i)), label: el("phase").textContent };
    }
  };
}

// Each iframe retains its own WebGL state. Composite both canvases synchronously
// in the same task so neither drawing buffer is discarded between reads.
async function prepare({ sources, setup, angle }) {
  const players = await Promise.all(sources.map(html => new Promise((resolve, reject) => {
    const iframe = document.createElement("iframe");
    iframe.style.cssText = "position:absolute;left:0;top:0;width:1440px;height:940px;border:0";
    iframe.onload = () => {
      const player = iframe.contentWindow.reviewPlayer;
      if (!player) reject(Error("Could not load the offline swing viewer"));
      else resolve(player);
    };
    iframe.srcdoc = html + "<script>window.reviewPlayer = (" + setup + ")()</script>";
    document.body.appendChild(iframe);
  })));
  const [past, current] = players;
  if (past.count !== current.count || past.fps !== current.fps || past.impact !== current.impact ||
      current.fps !== 240 || current.events[9] !== current.count-1) {
    throw Error("Expected matching 240 Hz timelines and impact keys");
  }
  const [a,b] = players.map(p => p.bounds(angle));
  const left = Math.min(a[0], b[0])-.115, right = Math.max(a[1], b[1])+.115;
  const low = Math.min(a[2], b[2])-.15, high = Math.max(a[3], b[3])+.14;
  const r = .5 * Math.max(right-left, high-low);
  const x = .5 * (left+right), y = .5 * (low+high);
  const box = { left:x-r, right:x+r, bottom:y-r, top:y+r };
  const canvas = document.createElement("canvas");
  canvas.width = 1440;
  canvas.height = 940;
  const c = canvas.getContext("2d");
  const dim = "#b7c4d1", ink = "#f5f8fb", colors = ["#a2c6ef", "#81ebc8"];
  function text(str,x,y,size,color,align="left",weight="bold") {
    c.fillStyle = color;
    c.font = weight + " " + size + "px Arial";
    c.textAlign = align;
    c.fillText(str, x, y);
  }
  const degree = x => (Math.abs(x)<.05 ? "0.0" : (x<0 ? "−" : "")+Math.abs(x).toFixed(1))+"°";
  window.recordPair = ([k,grip]) => {
    c.fillStyle = "#11171e";
    c.fillRect(0, 0, canvas.width, canvas.height);
    players.forEach((player,i) => {
      c.save();
      c.translate(720*i, 0);
      text(i ? "Revised" : "Previous", i ? 688 : 32, 57, 34, colors[i], i ? "right" : "left");
      c.save();
      c.translate(0, 88);
      const bg = c.createRadialGradient(360, 365, 20, 360, 365, 535);
      bg.addColorStop(0, "#454b53");
      bg.addColorStop(1, "#1a2028");
      c.fillStyle = bg;
      c.fillRect(0, 0, 720, 720);
      const result = player.draw(c, k, grip, box, colors[i]);
      c.restore();
      // The times agree even when the two swings reach the top at different keys.
      text(grip ? "Grip detail" : result.label, i ? 132 : 588, 56, 27, ink, i ? "left" : "right");
      if (grip) {
        text("Address", 30, 860, 24, dim);
        text("Underside of the grip", 30, 907, 32, ink);
      } else {
        ["Hip turn", "Shoulder turn", "Lead elbow", "Trail elbow"].forEach((label,j) => {
          const x = 30 + j*172;
          text(label, x, 854, 22, dim, "left", "normal");
          text(degree(result.angles[j]), x, 906, 35, j<2 ? colors[i] : ink);
        });
      }
      c.restore();
    });
    const ms = Math.round(1000*(k-current.impact)/current.fps);
    const stamp = (ms>0 ? "+" : ms<0 ? "−" : "") + Math.abs(ms) + " ms";
    c.fillStyle = "#242f39";
    c.beginPath();
    c.roundRect(623, 19, 194, 50, 12);
    c.fill();
    text(stamp, 720, 54, 26, k===current.impact ? "#ffd28d" : dim, "center");
    c.fillStyle="#485361";
    c.fillRect(719,88,2,852);
    c.fillRect(0,808,1440,3);
    c.fillStyle=colors[1];
    c.fillRect(0,808,1440*k/(current.count-1),3);
    return canvas.toDataURL("image/jpeg", .973).split(",")[1];
  };
  return { events: current.events, previous: past.events };
}

async function record(previous, revised, target, ...flags) {
  const sources = [previous, revised].map(file => readFileSync(file, "utf8"));
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH, headless: true,
    args: ["--disable-gpu","--enable-unsafe-swiftshader","--use-angle=swiftshader",
      "--disable-background-networking","--renderer-process-limit=2"]
  });
  try {
    const page = await browser.newPage({
      viewport:{width:1440,height:940}, reducedMotion:"reduce", offline:true
    });
    page.on("pageerror", e => console.error(e.message));
    const { events, previous: earlier } = await page.evaluate(prepare, {
      sources, setup:bindViewer.toString(), angle: flags.includes("--line") ? -90 : -12
    });
    const [start,,,top,,delivery,impact,,,finish] = events;
    const keys = new Set([...events, ...earlier]);
    if (!flags.includes("--test")) {
      for (let k=0; k<=finish; k+=4) keys.add(k);
      for (let k=impact-26; k<=impact+22; k++) keys.add(k);
    }
    const holds = new Map([[start,11], [top,20], [delivery,13], [impact,24], [finish,26]]);
    mkdirSync(target, {recursive:true});
    const timeline=[];
    async function frame(k, grip, repeat) {
      const bytes = await page.evaluate(args => window.recordPair(args), [k,grip]);
      const name = (grip?"grip-":"swing-")+String(k).padStart(4,"0")+".jpg";
      writeFileSync(join(target,name), Buffer.from(bytes,"base64"));
      if (!grip && (k === top || k === finish))
        copyFileSync(join(target,name), join(target,k===top?"Top.jpg":"Finish.jpg"));
      timeline.push({name, repeat});
      if (timeline.length%40===0) console.log(name);
    }
    await frame(start, true, 28);
    for (const k of [...keys].sort((a,b) => a-b)) await frame(k,false,holds.get(k)||1);
    writeFileSync(join(target,"timeline.json"), JSON.stringify(timeline));
  } finally {
    await browser.close();
  }
}

record(...process.argv.slice(2)).then(() => process.exit(0), e => {
  console.error(e);
  process.exit(1);
});
