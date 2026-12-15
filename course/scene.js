import { ballRadius, poleHeight, poleDiameter, flagHeight, flagWidth, markerDiameter } from "./scale.js";
import { createTracer } from "./tracer.js";
import { treeStops } from "./obstacles.js";
import * as T from "three";
import { frameBall } from "./playback.js";
import { move, dist } from "./physics.js";
const handheld = matchMedia("(pointer: coarse)").matches;
const golden = { value: 1 };
const V = (x, y, z) => new T.Vector3(x, y, z);
const flat = (c) => new T.MeshBasicMaterial({ color: c });
const mesh = (g, m) => new T.Mesh(g, m);
function rng(seed) {
  return () =>
    (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296;
}
const vertex = `
varying vec3 wp;
void main(){
 wp=(modelMatrix*vec4(position,1.)).xyz;
 gl_Position=projectionMatrix*viewMatrix*vec4(wp,1.);
}`;
const noise = `
varying vec3 wp;
uniform float golden;
const vec3 sunlight=vec3(-.21,.108,.962);
float hash(vec2 p){vec3 a=fract(p.xyx*vec3(.1031,.103,.0973));a+=dot(a,a.yzx+33.33);return fract((a.x+a.y)*a.z);}
float n(vec2 p){
 vec2 a=floor(p),u=fract(p);u=u*u*(3.-2.*u);
 return mix(mix(hash(a),hash(a+vec2(1,0)),u.x),mix(hash(a+vec2(0,1)),hash(a+vec2(1)),u.x),u.y);
}
float fbm(vec2 p){return .54*n(p)+.28*n(p*2.14)+.13*n(p*4.48)+.05*n(p*9.1);}
vec3 mist(vec3 rgb,float d){
 return mix(rgb,mix(vec3(.82,.89,.90),vec3(.97,.798,.634),golden),1.-exp(-d*.00084));
}
`;
export function sky(scene) {
  let obj = mesh(
    new T.SphereGeometry(4800, 40, 30),
    new T.ShaderMaterial({
      side: T.BackSide,
      uniforms: { golden },
      depthWrite: false,
      vertexShader: vertex,
      fragmentShader:
        noise +
        `
 void main(){
 vec3 ray=normalize(wp-cameraPosition); float y=max(0.,ray.y);
 float altitude=pow(smoothstep(0.,.56,y),.47);
 vec3 noon=mix(vec3(.925,.956,.975),vec3(.116,.397,.695),altitude);
 vec3 dusk=mix(vec3(1.,.721,.474),vec3(.18,.363,.615),altitude);
 vec3 col=mix(noon,dusk,golden);
 vec3 sunDir=normalize(mix(vec3(-.54,.35,.75),sunlight,golden));
 float sun=max(0.,dot(ray,sunDir));
 col+=vec3(1.,.64,.295)*(.31*pow(sun,12.)+.59*pow(sun,230.));
 vec2 uv=ray.xz/(y+.057);
 float cloud=fbm(uv*1.1+fbm(uv*2.3))+.16*n(uv*8.);
 float density=smoothstep(.552,.88,cloud)*smoothstep(.015,.13,y);
 vec3 cloudcolor=mix(vec3(1.),mix(vec3(1.,.852,.667),vec3(.41,.405,.53),smoothstep(.58,.98,cloud)),golden);
 col=mix(col,cloudcolor,density*.83);
 col+=vec3(1.,.89,.62)*(smoothstep(.99981,.99989,sun)+.5*pow(sun,1460.));
 float a=atan(ray.z,ray.x);
 float land=smoothstep(-.39,.54,ray.x+.57*ray.z);
 for(int j=0;j<3;j++){
 float f=float(j);
 float ridge=(.016+.089*fbm(vec2(a*6.+f*15.,12.))+.014*fbm(vec2(a*39.,f*4.)))*land*(1.-.26*f);
 float depth=smoothstep(-.005,.051,ridge-y);
 vec3 mountains=mix(vec3(.43,.576,.665),vec3(.416,.357,.398),golden);
 vec3 wash=mix(vec3(.85,.908,.924),vec3(1.,.788,.615),golden);
 vec3 profile=mix(wash,mountains,.38+.21*f-.22*depth);
 col=mix(col,profile,1.-smoothstep(ridge-.0014,ridge+.0014,y));
 }
 gl_FragColor=vec4(col,1.);
 }`,
    }),
  );
  obj.renderOrder = -2;
  scene.add(obj);
  return obj;
}
function sea(scene, shore) {
  const time = { value: 0 };
  let water = mesh(
    new T.PlaneGeometry(8200, 8200),
    new T.ShaderMaterial({
      uniforms: { time, shore, golden },
      vertexShader: vertex,
      fragmentShader:
        noise +
        `
 uniform float time;
 uniform sampler2D shore;
 void main(){
 vec2 p=wp.xz;vec3 v=normalize(cameraPosition-wp);float d=length(wp-cameraPosition);
 vec2 q=p*vec2(.32,1.8);float swell=fbm(p*.063+time*.13);
 q.y+=.34*sin(p.x*.79+time*.44);
 float wave=fbm(q+vec2(time*.6,time*.25)+swell*3.);
 float edge=texture2D(shore,p/vec2(2300.,2200.)).r;
 vec3 deep=mix(vec3(.027,.215,.344),vec3(.043,.42,.53),swell);
 vec3 base=mix(deep,vec3(.06,.615,.59),edge*.87);
 base+=vec3(.45,.54,.52)*(wave-.47)*(.75+.4*edge);
 float foam=smoothstep(.58,.88,edge*.8+wave*.42+.07*sin(32.*edge+time*1.6+6.*swell));
 base=mix(base,vec3(.92,.987,.958),foam*.93);
 float shine=smoothstep(.603,.779,wave);
 float reflected=pow(max(0.,dot(normalize(-v.xz),normalize(sunlight.xz))),56.);
 base=mix(base,base*vec3(.86,.80,.85)+vec3(.127,.056,.029),golden);
 base+=vec3(.75,.82,.90)*shine*.55;
 base+=golden*vec3(1.,.62,.24)*reflected*(.25+1.25*shine+.38*(wave-.4));
 base+=vec3(.16,.18,.22)*smoothstep(48.,480.,d);
 gl_FragColor=vec4(mist(base,d),1.);
 }`,
    }),
  );
  water.rotation.x = -Math.PI / 2;
  water.position.set(1150, 1, 1100);
  scene.add(water);
  return time;
}
const colors = {
  rough: "#5e7c38",
  fairway: "#77a14b",
  bunker: "#f1d79f",
  green: "#93c561",
  tee: "#78a64a",
};
function maps(c) {
  const canvas = document.createElement("canvas");
  const scale = handheld ? 1 : 2;
  canvas.width = c.w * scale;
  canvas.height = c.h * scale;
  const ctx = canvas.getContext("2d");
  ctx.scale(scale, scale);
  ctx.fillStyle = colors.rough;
  ctx.fillRect(0, 0, c.w, c.h);
  for (let [type, polys] of Object.entries(c.layers)) {
    for (let rings of polys) {
      ctx.beginPath();
      for (let r of rings) {
        ctx.moveTo(...r[0]);
        for (let p of r) ctx.lineTo(...p);
        ctx.closePath();
      }
      if (type === "green" || type === "bunker") {
        ctx.lineWidth = type === "green" ? 3.6 : 1.2;
        ctx.strokeStyle = type === "green" ? "#739e40" : "#686832";
        ctx.stroke();
      }
      ctx.fillStyle = colors[type];
      ctx.fill("evenodd");
    }
  }
  let shore = new Uint8Array(c.w * c.h);
  for (let i = 0; i < shore.length; i++) if (c.grid[i] > 22) shore[i] = 255;
  for (let i = c.w + 1; i < shore.length; i++)
    shore[i] = Math.max(
      shore[i],
      shore[i - c.w] - 9,
      shore[i - 1] - 9,
      shore[i - c.w - 1] - 13,
      shore[i - c.w + 1] - 13,
    );
  for (let i = shore.length - c.w - 2; i >= 0; i--)
    shore[i] = Math.max(
      shore[i],
      shore[i + c.w] - 9,
      shore[i + 1] - 9,
      shore[i + c.w + 1] - 13,
      shore[i + c.w - 1] - 13,
    );
  const mask = new T.DataTexture(shore, c.w, c.h, T.RedFormat);
  mask.magFilter = T.LinearFilter;
  mask.minFilter = T.LinearFilter;
  mask.needsUpdate = true;
  const tex = new T.CanvasTexture(canvas);
  tex.flipY = false;
  tex.anisotropy = 4;
  return { tex, mask, ctx };
}
function land(scene, c, tex) {
  const material = new T.ShaderMaterial({
    uniforms: { atlas: { value: tex }, golden },
    vertexShader: vertex,
    fragmentShader:
      noise +
      `
 uniform sampler2D atlas;
 void main(){
 vec2 p=wp.xz;
 vec3 normal=normalize(cross(dFdx(wp),dFdy(wp)));
 float slope=1.-normal.y;
 vec3 albedo=texture2D(atlas,p/vec2(2300.,2200.)).rgb;
 float d=distance(wp,cameraPosition);
 float grain=n(p*124.)-.5; float detail=n(p*27.)-.5;
 float band=sin((p.x*.72+p.y*.69)*.98);
 float stripe=.056*tanh(3.*band)+.023*tanh(2.7*sin((p.x-p.y)*.75));
 float cut=smoothstep(.51,.621,albedo.g)*(1.-smoothstep(.68,.8,albedo.r));
 float turf=.22*(fbm(p*.4)-.5)+.17*(n(p*.043)-.5)+(detail*.15+grain*.19)*(.20+.57*exp(-d*.095));
 float sand=smoothstep(.745,.9,albedo.r);
 float tufts=fbm(p*2.75);
 float blades=n(vec2(p.x*107.-p.y*12.,p.y*31.))-.5;
 float micro=(.175*blades+.048*grain)*(1.-smoothstep(4.,25.,d));
 albedo*=1.+turf*(1.-cut*.42)+cut*stripe+micro*(1.-.76*sand);
 albedo+=vec3(.079,.052,.004)*(tufts-.4)*(1.-cut);
 albedo*=1.+sand*(.03*sin(48.*(p.x+.22*p.y+tufts*.14))+.13*detail);

 float rock=smoothstep(.095,.32,slope+.09*n(p*1.7));
 rock=max(rock,1.-smoothstep(2.,4.8,wp.y+n(p*.37)*1.7));
 vec3 stone=mix(vec3(.19,.164,.137),vec3(.71,.64,.51),fbm(p*1.6)+grain*.19+detail*.28);
 albedo=mix(albedo,stone,rock);
 float light=dot(normal,normalize(vec3(-.54,.76,.52)));
 vec3 daylight=albedo*(.58+.53*max(.0,light));
 float lambert=max(.0,dot(normal,normalize(vec3(-.42,.52,.91))));
 float clouds=smoothstep(.28,.65,fbm(p*.014));
 vec3 sunset=albedo*(vec3(.51,.566,.73)+vec3(1.19,.86,.444)*lambert*(.78+.3*clouds));
 albedo=mix(daylight,sunset,golden);

 gl_FragColor=vec4(mist(albedo,d),1.);
 }`,
  });
  // Phones use a lighter render mesh. Collision always samples the one-metre grid.
  for (let z = 0; z < c.h; z += 100)
    for (let x = 0; x < c.w; x += 100) {
      let center = [x + 50, z + 50],
        fine = c.paths.some((path) => path.some((v) => dist(v, center) < 240));
      let segments = fine ? (handheld ? 50 : 100) : 20;
      let geo = new T.PlaneGeometry(100, 100, segments, segments);
      geo.rotateX(-Math.PI / 2);
      let attr = geo.attributes.position,
        high = 0;
      for (let i = 0; i < attr.count; i++) {
        let X = attr.getX(i) + x + 50,
          Z = attr.getZ(i) + z + 50,
          Y = c.height([X + 0.5, Z + 0.5]);
        attr.setXYZ(i, X + 0.5, Y, Z + 0.5);
        high = Math.max(high, Y);
      }
      if (!high) {
        geo.dispose();
        continue;
      }
      let patch = mesh(geo, material);
      patch.frustumCulled = true;
      scene.add(patch);

      patch.userData.center = center;
    }
}
// Wind-shaped, individually textured coastal trees. Locations are illustrative.
export function treeImage(seed) {
  let random = rng(seed),
    el = document.createElement("canvas");
  el.width = 384;
  el.height = 448;
  let g = el.getContext("2d");
  function line(x, y, u, v, w) {
    g.beginPath();
    g.moveTo(x, y);
    g.lineTo(u, v);
    g.strokeStyle = "#443d2d";
    g.lineCap = "round";
    g.lineWidth = w;
    g.stroke();
  }
  line(191, 447, 201, 290, 16);
  line(201, 290, 183, 169, 11);
  let clusters = [];
  for (let i = 0; i < 24; i++) {
    let x = 64 + random() * 250,
      y = 64 + Math.abs(x - 193) * 0.9 + random() * 93;
    line(200, 300 + random() * 48, (200 + x) / 2, y + 82, 6);
    line((200 + x) / 2, y + 82, x, y, 4);
    clusters.push([x, y]);
  }
  for (let [x, y] of clusters.sort((a, b) => b[1] - a[1])) {
    for (let i = 0; i < 640; i++) {
      let a = random() * 6.28,
        r = Math.sqrt(random()),
        dx = Math.cos(a) * r,
        dy = Math.sin(a) * r;
      let light = 22 + random() * 15 - dy * 12 - dx * 4;
      g.fillStyle = "hsl(" + (92 + random() * 40) + " 29% " + light + "%)";
      g.beginPath();
      g.ellipse(
        x + dx * 56,
        y + dy * 42,
        random() * 8 + 1,
        random() * 6 + 1,
        a,
        0,
        6.29,
      );
      g.fill();
    }
  }
  let map = new T.CanvasTexture(el);
  map.colorSpace = T.SRGBColorSpace;
  return map;
}
function landscape(scene, c, ctx) {
  let rand = rng(9191);
  const trees = [];
  const uniforms = Array.from(
    { length: 4 },
    (_, i) =>
      new T.SpriteMaterial({
        map: treeImage(i + 16),
        alphaTest: 0.48,
        transparent: false,
      }),
  );
  function clearance(p) {
    let min = 1e6;
    for (let path of c.paths)
      for (let i = 1; i < path.length; i++) {
        let a = path[i - 1],
          b = path[i],
          x = b[0] - a[0],
          z = b[1] - a[1];
        let k = Math.min(
          1,
          Math.max(
            0,
            ((p[0] - a[0]) * x + (p[1] - a[1]) * z) / (x * x + z * z),
          ),
        );
        min = Math.min(
          min,
          Math.hypot(p[0] - a[0] - k * x, p[1] - a[1] - k * z),
        );
      }
    return min;
  }
  for (let i = 0; i < (handheld ? 7800 : 14000); i++) {
    let x = rand() * c.w,
      z = rand() * c.h,
      p = [x, z],
      y = c.height(p);
    if (
      y < 6 ||
      c.surface(p) !== "rough" ||
      (y < 19 && rand() < 0.85) ||
      clearance(p) < 36
    )
      continue;
    if (z > 1190 && x < 1250) continue;
    let size = 9 + rand() * 13;
    const tree = new T.Sprite(uniforms[i % 4]);
    tree.scale.set(size * (0.73 + rand() * 0.37), size, 1);
    tree.position.set(x, y + size * 0.47, z);
    trees.push(tree);
    scene.add(tree);
    let gradient = ctx.createRadialGradient(
      x + 3,
      z - 6,
      0,
      x + 3,
      z - 6,
      size * 0.66,
    );
    gradient.addColorStop(0, "rgba(13,33,32,.53)");
    gradient.addColorStop(0.7, "rgba(16,31,32,.29)");
    gradient.addColorStop(1, "rgba(19,36,31,0)");
    ctx.fillStyle = gradient;
    ctx.beginPath();
    ctx.ellipse(x + 3, z - 6, size * 0.69, size * 0.34, -1.12, 0, Math.PI * 2);
    ctx.fill();
  }
  const rocks = new T.InstancedMesh(
    new T.IcosahedronGeometry(1, 1),
    new T.MeshLambertMaterial({ flatShading: true }),
    6500,
  );
  const dummy = new T.Object3D();
  let j = 0;
  for (let i = 0; i < 180000 && j < 6500; i++) {
    let x = rand() * c.w,
      z = rand() * c.h,
      y = c.height([x, z]);
    if (y < 1.12 || y > 3.8 || c.surface([x, z]) !== "rough") continue;
    let s = 0.26 + rand() ** 2 * 1.63;
    dummy.position.set(x, y - 0.25, z);
    dummy.rotation.set(rand(), rand() * 3, rand());
    dummy.scale.set(s * 1.3, s * 0.76, s);
    dummy.updateMatrix();
    rocks.setMatrixAt(j, dummy.matrix);
    rocks.setColorAt(
      j++,
      new T.Color().setHSL(0.085, 0.14, 0.22 + rand() * 0.21),
    );
  }
  rocks.count = j;
  scene.add(rocks);
  return trees;
}
export function createScene(canvas, c) {
  const renderer = new T.WebGLRenderer({
    canvas,
    antialias: true,
    powerPreference: "high-performance",
  });
  const camera = new T.PerspectiveCamera(46, 1, 0.07, 5500),
    scene = new T.Scene();
  scene.fog = new T.FogExp2(0xd7e7ef, 0.0018);
  const skyMesh = sky(scene);
  const { tex, mask, ctx } = maps(c);
  const time = sea(scene, { value: mask });
  const trees = landscape(scene, c, ctx);
  land(scene, c, tex);
  scene.add(new T.HemisphereLight(0xfffffe, 0xabb098, 1.9));
  const sun = new T.DirectionalLight(0xffefd2, 2.25);
  sun.position.set(-54, 76, 52);
  scene.add(sun);
  let pin = new T.Group(),
    ball = mesh(
      new T.SphereGeometry(ballRadius, 24, 16),
      new T.MeshStandardMaterial({ color: 0xffffff }),
    );
  const pole = mesh(new T.CylinderGeometry(poleDiameter / 2, poleDiameter / 2, poleHeight), flat(0xffffff));
  pole.position.y = poleHeight / 2;
  const cloth = new T.PlaneGeometry(flagWidth, flagHeight, 14, 4);
  const flag = mesh(
    cloth,
    new T.MeshBasicMaterial({ color: 0xff4521, side: T.DoubleSide }),
  );
  const fabric = cloth.attributes.position;
  flag.position.set(flagWidth / 2, poleHeight - flagHeight / 2, 0);
  pin.add(pole, flag);
  scene.add(pin, ball);
  const tracer = createTracer(scene, ball, ([, x, z, y]) => V(x, y, z));
  const markers = [-1, 1].map(() =>
    mesh(
      new T.SphereGeometry(markerDiameter / 2, 16, 10),
      new T.MeshStandardMaterial({ color: 0x1755a9 }),
    ),
  );
  scene.add(...markers);
  let shadow = mesh(
    new T.CircleGeometry(ballRadius * 1.2, 24),
    new T.MeshBasicMaterial({
      color: 0x172412,
      opacity: 0.65,
      transparent: true,
    }),
  );
  shadow.rotation.x = -Math.PI / 2;
  scene.add(shadow);
  function resize() {
    let w = canvas.clientWidth,
      h = canvas.clientHeight;
    renderer.setPixelRatio(
      Math.min(1.6, devicePixelRatio, (handheld ? 1400 : 2200) / w),
    );
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.fov = w / h < 1 ? 66 : 58;
    camera.updateProjectionMatrix();
  }
  resize();
  window.addEventListener("resize", resize);
  const world = (p, y = c.height(p)) => V(p[0], y, p[1]);
  function project(p, y) {
    let v = world(p, y).project(camera);
    return [
      ((1 + v.x) * canvas.clientWidth) / 2,
      ((1 - v.y) * canvas.clientHeight) / 2,
      v.z < 1 && v.z > 0,
    ];
  }
  const tiles = scene.children.filter((x) => x.userData.center);
  function draw({ pos, aim, target, teeLine, high, frame, follow, flight, sample, clock }) {
    const h = c.height(pos);
    pin.position.copy(world(target));
    pin.rotation.y = -aim - Math.PI / 2;
    for (let i = 0; i < fabric.count; i++) {
      let u = fabric.getX(i) + flagWidth / 2;
      fabric.setZ(
        i,
        0.12 * u * Math.sin(10 * u - 4.1 * clock + 1.5 * fabric.getY(i)),
      );
      fabric.setY(
        i,
        flagHeight * (0.5 - Math.floor(i / 15) / 4) +
          0.043 * u * Math.sin(7 * u - 3 * clock) -
          0.045 * u,
      );
    }
    fabric.needsUpdate = true;
    let at = move(pos, aim, 30),
      eye = move(pos, aim, -7.4),
      focus = world(at, h - 0.8);
    let elevated = high ? Math.min(105, dist(pos, target) * 0.45 + 14) : 0;
    let from = world(eye, Math.max(h + 2.34, c.height(eye) + 1.4) + elevated);
    if (high) {
      from = world(move(pos, aim, -23), h + elevated);
      focus = world(move(pos, aim, Math.min(125, dist(pos, target) * 0.58)));
    } else {
      // Keep the ball above the control bar on both uphill and downhill lies.
      let fraction = innerHeight < 560 ? 0.19 : 0.225;
      let pitch =
        Math.atan2(from.y - h - ballRadius, 7.4) -
        Math.atan(fraction * 2 * Math.tan((camera.fov * Math.PI) / 360));
      focus.y = from.y - 37.4 * Math.tan(pitch);
    }
    markers.forEach((m, i) => {
      m.visible = teeLine != null;
      if (m.visible) {
        let point = move(pos, teeLine + Math.PI / 2, i ? 1.78 : -1.78);
        m.position.copy(world(point, c.height(point) + markerDiameter / 2));
      }
    });
    let current = world(pos, h + ballRadius);
    if (frame) {
      let [, x, z, y] = frame;
      current = V(x, y, z);
      let look = move(move([x, z], aim, -13), aim + Math.PI / 2, 4.8);
      from.lerp(world(look, Math.max(y + 6, c.height(look) + 6)), follow.chase);
      focus.lerp(V(x, y + 0.25, z), follow.focus);
    }

    skyMesh.position.copy(from);
    camera.position.copy(from);
    if (frame) frameBall(camera, focus, current);
    else camera.lookAt(focus);
    ball.position.copy(current);
    tracer(flight, sample);
    const gap = Math.max(0, current.y - c.height([current.x, current.z]));
    shadow.scale.setScalar(1 + Math.min(2, gap * .2));
    shadow.material.opacity = .65 / (1 + .075 * gap);
    shadow.position.set(
      current.x,
      c.height([current.x, current.z]) + 0.003,
      current.z,
    );
    for (let tree of trees)
      tree.visible =
        tree.position.distanceToSquared(from) < 580 ** 2 &&
        tree.position.distanceToSquared(from) > 13 ** 2;
    for (let tile of tiles)
      tile.visible = dist(tile.userData.center, [from.x, from.z]) < 860;
    time.value = clock;
    renderer.render(scene, camera);
  }
  return {
    draw,
    project,
    obstacle: treeStops(trees.map(tree => [tree.position.x, tree.position.z, tree.scale.y])),
    light: (evening) => {
      golden.value = evening ? 1 : 0;
      sun.color.setHex(evening ? 0xffc184 : 0xffefd2);
    },
  };
}
