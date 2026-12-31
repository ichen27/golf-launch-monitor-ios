// Capture the fitted golfer from two synchronized cameras in a trusted local
// swing_orbit document. Use lead swing-film to encode the resulting timeline.
const { chromium } = require("playwright-core");
const { pathToFileURL } = require("node:url");
const { writeFileSync, mkdirSync } = require("node:fs");
const { join } = require("node:path");

// Use the same camera scale in all six cells. Compute the ink from projected
// club coordinates so that it remains aligned even on the strike frame.
async function proofSheet(page, target) {
  const jpg = await page.evaluate(() => {
    const w = 710, h = 616, cap = 88;
    panel.width = 3 * w;
    panel.height = 2 * h + cap;
    const c = panel.getContext("2d");
    const text = (s, x, y, size, color, align = "left") => {
      c.font = "bold " + size + "px Arial";
      c.fillStyle = color;
      c.textAlign = align;
      c.fillText(s, x, y);
    };
    c.fillStyle = "#151c23";
    c.fillRect(0, 0, panel.width, panel.height);
    text("Dimple", 30, 57, 38, "#f6f8fa");
    text("SWING STUDY     /     7-IRON", 218, 55, 24, "#97e6d3");
    text("RIGHT-HANDED      •      TIME FROM IMPACT", panel.width - 30, 54, 21, "#c6cfd7", "right");
    W = w;
    H = h;
    renderer.setPixelRatio(1);
    renderer.setSize(W, H, false);
    overlay.width = W;
    overlay.height = H;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    Object.assign(wideGuides, { body: false, plane: false, path: false });
    guideOn = wideGuides;
    syncControls();
    syncGrip();
    selected = "face";
    yaw = -7;
    pitch = 4;
    zoom = 1;
    aim();
    // Frame the whole swing including the sole and both ends of the iron.
    const centre = vec(0, 1.07, .12);
    camera.position.copy(centre).addScaledVector(camera.getWorldDirection(vec()), -10);
    const vertical = 2.48;
    Object.assign(camera, { left: -vertical*w/h/2, right: vertical*w/h/2,
      top: vertical/2, bottom: -vertical/2 });
    camera.updateProjectionMatrix();
    camera.updateMatrixWorld();
    pathPx = trace.map(project);
    // Increase contrast of the steel on the pale studio backdrop.
    for (const mesh of equipment.children) {
      if (mesh.name.includes("/Hands/")) continue;
      mesh.material.color.setHex(mesh.name.includes("/Head/") ? 0x303b42 : 0x495661);
      mesh.material.emissive.setHex(0x0d1014);
    }
    const cells = [[1,"Address"], [2,"Takeaway"], [4,"Top"],
      [6,"Delivery"], [7,"Impact"], [10,"Finish"]];
    cells.forEach(([phase, title], i) => {
      const k = data.events[phase-1];
      pose(k);
      render();
      c.save();
      c.translate((i % 3) * w, cap + Math.floor(i/3) * h);
      c.beginPath();
      c.rect(0, 0, w-2, h-2);
      c.clip();
      const grad = c.createRadialGradient(w/2, h*.48, 10, w/2, h*.48, w*.76);
      grad.addColorStop(0, "#f3f5f6");
      grad.addColorStop(1, "#c2cbd1");
      c.fillStyle = grad;
      c.fillRect(0,0,w,h);
      c.drawImage(screenCanvas, 0, 0);
      if (phase > 1 && phase < 10) {
        const start = Math.max(0, k - Math.round(.13*data.fps));
        for (let j = start; j < k; j++) {
          const t = (j+1-start)/(k-start);
          c.beginPath();
          c.moveTo(...pathPx[j]);
          c.lineTo(...pathPx[j+1]);
          c.strokeStyle = "rgba(0,146,114," + (.15 + .79*t) + ")";
          c.lineWidth = 2+2.4*t;
          c.lineCap = "round";
          c.stroke();
        }
        c.beginPath();
        c.arc(...pathPx[k],6,0,2*Math.PI);
        c.fillStyle = "#008269";
        c.fill();
      }
      text("P"+phase, 25, 46, 25, "#086c5d");
      text(title, phase===10 ? 89 : 74, 46, 28, "#202b35");
      text(el("clock").textContent, w-26, 45, 22, "#485967", "right");
      c.restore();
    });
    return panel.toDataURL("image/jpeg",.967).split(",")[1];
  });
  writeFileSync(join(target,"Positions.jpg"), Buffer.from(jpg,"base64"));
}

async function record(source, target, test) {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH,
    headless: true,
    args: ["--disable-gpu", "--enable-unsafe-swiftshader", "--use-angle=swiftshader",
           "--disable-background-networking", "--renderer-process-limit=2"]
  });
  try {
    const page = await browser.newPage({
      viewport: { width: 1440, height: 940 }, reducedMotion: "reduce", offline: true
    });
    await page.goto(pathToFileURL(source).href);
    await page.waitForSelector("#pnum:not(:empty)", { timeout: 15000 });
    const events = await page.evaluate(() => {
      play(false);
      representation(false);
      if (!fingers || !modelMeshes.length) throw Error("Expected a fitted golfer with hands");
      window.panel = document.createElement("canvas");
      panel.width = 1440;
      panel.height = 940;
      return data.events;
    });

    mkdirSync(target, { recursive: true });
    const timeline = [];
    async function take(kind, k, repeat, orbit = 0) {
      const jpg = await page.evaluate(([close, frame, orbit]) => {
        const c = panel.getContext("2d");
        const ink = "#f4f6f8", dim = "#b4beca", teal = "#88e6cc", amber = "#ffd08a";
        const text = (str, x, y, size, color = ink, bold = false, align = "left") => {
          c.fillStyle = color;
          c.font = (bold ? "bold " : "") + size + "px Arial";
          c.textAlign = align;
          c.fillText(str, x, y);
        };
        W = H = 720;
        if (screenCanvas.width !== W || screenCanvas.height !== H) {
          renderer.setPixelRatio(1);
          renderer.setSize(W, H, false);
          overlay.width = W;
          overlay.height = H;
          ctx.setTransform(1, 0, 0, 1, 0, 0);
        }
        if (guideOn !== (close ? detailGuides : wideGuides)) {
          guideOn = close ? detailGuides : wideGuides;
          Object.assign(guideOn, { body: false, axes: false, plane: false, path: !close });
          syncControls();
          syncGrip();
        }
        pose(close ? data.events[0] : frame);
        c.fillStyle = "#12161c";
        c.fillRect(0, 0, 1440, 940);
        text("Dimple", 32, 61, 30, ink, true);
        text("7-IRON    /    RIGHT-HANDED", 162, 60, 17, dim, true);
        text(close ? "Overlapping grip" : el("phase").textContent, 720, 62, 33, ink, true, "center");
        text(close ? "Address" : el("clock").textContent, 1406, 61, 27,
             !close && key === impact ? amber : teal, true, "right");

        for (let i = 0; i < 2; i++) {
          const x = 720 * i;
          selected = close ? "grip" : i ? "line" : "face";
          guideOn.plane = !close && i === 1;
          if (close) {
            detail = i ? "under" : "free";
            if (!i) {
              const a = .1 + .85 * orbit;
              detailDirection.set(Math.sin(a), -Math.cos(a), .27).normalize()
                .applyQuaternion(equipment.quaternion);
              detailUp.set(0, 0, 1).applyQuaternion(equipment.quaternion);
            }
            zoom = 1.72;
          } else {
            [yaw, pitch] = views[selected];
            zoom = 1.085;
          }
          const far = camera.far;
          aim();
          if (close) {
            // Isolate the grip from the legs behind the moving thumb view.
            camera.far = camera.position.distanceTo(equipment.position) + .15;
            camera.updateProjectionMatrix();
          }
          render();
          camera.far = far;
          const grad = c.createRadialGradient(x + 360, 432, 18, x + 360, 432, 535);
          grad.addColorStop(0, "#3a4049");
          grad.addColorStop(1, "#181c23");
          c.fillStyle = grad;
          c.fillRect(x, 96, 720, 720);
          if (!close) {
            // Both cameras are level. Project the patch of contact underneath
            // each shoe because the 3D floor is exactly edge-on here.
            const contact = (u, v, width, height, opacity) => {
              c.save();
              c.translate(x + u, 96 + v);
              c.scale(width, height);
              const shade = c.createRadialGradient(0, 0, 0, 0, 0, 1);
              shade.addColorStop(0, "rgba(6,9,14," + opacity + ")");
              shade.addColorStop(1, "rgba(6,9,14,0)");
              c.fillStyle = shade;
              c.fillRect(-1, -1, 2, 2);
              c.restore();
            };
            const scale = W / (camera.right - camera.left);
            const [u, v] = project(vec(0, 0, .06));
            contact(u, v, .78 * scale, .036 * scale, .52);
            for (const j of [15, 19]) {
              const ankle = vec().setFromMatrixPosition(bones[j].matrixWorld);
              const toe = vec().setFromMatrixPosition(bones[j + 1].matrixWorld);
              const heel = project(ankle)[0], tip = project(toe)[0];
              const middle = ankle.y > .12 ? tip : .5 * (heel + tip);
              contact(middle, v, .11 * scale + Math.abs(heel - tip), .022 * scale, .75);
            }
          }
          c.drawImage(screenCanvas, x, 96, 720, 720);
          c.drawImage(overlay, x, 96, 720, 720);
          if (close) {
            const shade = c.createRadialGradient(x + 64, 96, 0, x + 64, 96, 160);
            shade.addColorStop(0, "rgba(6,9,14,.65)");
            shade.addColorStop(1, "rgba(6,9,14,0)");
            c.fillStyle = shade;
            c.fillRect(x, 96, 240, 162);
          }
          text(close ? (i ? "UNDERSIDE" : "THUMB SIDE") : (i ? "DOWN THE LINE" : "FACE-ON"),
               x + 32, 137, 18, "#c5cdd6", true);
        }
        c.fillStyle = "#414750";
        c.fillRect(719, 96, 2, 720);
        c.fillRect(0, 816, 1440, 3);
        if (close) {
          text("Lead hand", 32, 865, 22, teal, true);
          text("Left thumb under the right palm", 32, 905, 27);
          text("Trail hand", 752, 865, 22, teal, true);
          text("Right little finger over the left index finger", 752, 905, 27);
        } else {
          c.fillStyle = teal;
          c.fillRect(0, 816, 1440 * key / finalKey, 3);
          const angle = v => Math.abs(v) < .05 ? "0°" : (v < 0 ? "−" : "") + Math.abs(v).toFixed(1) + "°";
          const metrics = [
            ["Hip turn", sampled(key, column("pelvis_deg"))],
            ["Shoulder turn", sampled(key, column("shoulders_deg"))],
            ["Spine lean", sampled(key, column("spine_deg"))],
            ["Lead elbow bend", sampled(key, column("lead_deg")), teal],
            ["Impact plane", guide.angle, amber]
          ];
          metrics.forEach(([label, value, color], i) => {
            text(label, 32 + i * 288, 862, 22, dim);
            text(angle(value), 32 + i * 288, 910, 36, color, true);
          });
        }
        return panel.toDataURL("image/jpeg", .972).split(",")[1];
      }, [kind === "grip", k, orbit]);
      const name = kind + "-" + String(k).padStart(4, "0") + ".jpg";
      writeFileSync(join(target, name), Buffer.from(jpg, "base64"));
      timeline.push({ name, repeat });
      if (timeline.length % 40 === 0) console.log(name);
    }

    // The grip stays closed. The left camera turns around the shaft at address.
    const end = 72;
    for (let k = 0; k <= end; k += test ? end / 2 : 1) {
      await take("grip", k, 1, .5 - .5 * Math.cos(Math.PI * k / end));
    }
    // Preserve all ten checkpoints and show each sampled strike frame.
    const poses = new Set(events);
    if (!test) {
      for (let k = 0; k < events[9]; k += 4) poses.add(k);
      for (let k = events[3] - 6; k < events[7] + 40; k += 2) poses.add(k);
      for (let k = events[5] - 10; k <= events[7] + 7; k++) poses.add(k);
    }
    const holds = new Map([[events[0], 15], [events[3], 19], [events[6], 32], [events[9], 20]]);
    for (const k of [...poses].sort((a, b) => a - b)) await take("swing", k, holds.get(k) || 1);
    await proofSheet(page, target);
    writeFileSync(join(target, "timeline.json"), JSON.stringify(timeline));
  } finally {
    await browser.close();
  }
}

record(process.argv[2], process.argv[3], process.argv[4] === "--test")
  .then(() => process.exit(0), error => { console.error(error); process.exit(1); });
