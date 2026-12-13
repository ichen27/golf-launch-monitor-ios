import * as T from "three";
import { move, dist } from "./physics.js";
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
float hash(vec2 p){vec3 a=fract(p.xyx*vec3(.1031,.103,.0973));a+=dot(a,a.yzx+33.33);return fract((a.x+a.y)*a.z);}
float n(vec2 p){
 vec2 a=floor(p),u=fract(p);u=u*u*(3.-2.*u);
 return mix(mix(hash(a),hash(a+vec2(1,0)),u.x),mix(hash(a+vec2(0,1)),hash(a+vec2(1)),u.x),u.y);
}
float fbm(vec2 p){return .54*n(p)+.28*n(p*2.14)+.13*n(p*4.48)+.05*n(p*9.1);}
vec3 mist(vec3 rgb,float d){return mix(rgb,vec3(.82,.89,.90),1.-exp(-d*.00091));}
`;
function sky(scene) {
  let obj = mesh(
    new T.SphereGeometry(4800, 40, 30),
    new T.ShaderMaterial({
      side: T.BackSide,
      depthWrite: false,
      vertexShader: vertex,
      fragmentShader:
        noise +
        `
 void main(){
 vec3 ray=normalize(wp-cameraPosition); float y=max(0.,ray.y);
 vec3 col=mix(vec3(.94,.945,.89),vec3(.135,.455,.76),pow(smoothstep(0.,.54,y),.39));
 float sun=max(0.,dot(ray,normalize(vec3(-.54,.35,.75))));
 col+=vec3(1.,.78,.46)*(.34*pow(sun,12.)+.73*pow(sun,300.));
 vec2 uv=ray.xz/(y+.045);
 float cloud=fbm(uv*1.4+fbm(uv*3.))+fbm(uv*6.)*.16;
 col=mix(col,vec3(1.,.989,.971),smoothstep(.53,.87,cloud)*.81*smoothstep(0.,.16,y));
 float a=atan(ray.z,ray.x);
 float ridge=(.008+.044*fbm(vec2(a*8.,7.))+.005*fbm(vec2(a*58.,38.)))*smoothstep(-.15,.48,ray.x+.48*ray.z);
 if(ray.y<ridge)col=mix(vec3(.84,.89,.9),vec3(.62,.724,.78),smoothstep(.0,.045,ridge+.5*ray.y));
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
      uniforms: { time, shore },
      vertexShader: vertex,
      fragmentShader:
        noise +
        `
 uniform float time;
 uniform sampler2D shore;
 void main(){
 vec2 p=wp.xz;vec3 v=normalize(cameraPosition-wp);float d=length(wp-cameraPosition);
 vec2 q=p*vec2(.42,1.6);float swell=fbm(p*.09+time*.13);
 float wave=fbm(q+vec2(time*.6,time*.25)+swell*3.);
 float edge=texture2D(shore,p/vec2(2300.,2200.)).r;
 vec3 deep=mix(vec3(.027,.215,.344),vec3(.043,.42,.53),swell);
 vec3 base=mix(deep,vec3(.06,.615,.59),edge*.87);
 base+=vec3(.45,.54,.52)*(wave-.47)*(.75+.4*edge);
 float foam=smoothstep(.58,.88,edge*.8+wave*.42+.07*sin(32.*edge+time*1.6+6.*swell));
 base=mix(base,vec3(.92,.987,.958),foam*.93);
 base+=smoothstep(.686,.845,wave)*vec3(1.,1.,.98)*(.3+max(0.,-.7*v.z-.45*v.x));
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
  rough: "#798b3f",
  fairway: "#82ac48",
  bunker: "#f1d79f",
  green: "#95ca59",
  tee: "#8fbd50",
};
function maps(c) {
  const canvas = document.createElement("canvas");
  canvas.width = c.w * 2;
  canvas.height = c.h * 2;
  const ctx = canvas.getContext("2d");
  ctx.scale(2, 2);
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
    uniforms: { atlas: { value: tex } },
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
 float stripe=.04*tanh(3.*band)+.013*sin((p.x-p.y)*.75);
 float cut=smoothstep(.564,.67,albedo.g)*(1.-smoothstep(.68,.8,albedo.r));
 float turf=.22*(fbm(p*.4)-.5)+.17*(n(p*.043)-.5)+(detail*.15+grain*.19)*(.28+.72*exp(-d*.095));
 albedo*=1.+turf*(1.-cut*.46)+cut*stripe;
 float rock=smoothstep(.095,.32,slope+.09*n(p*1.7));
 rock=max(rock,1.-smoothstep(2.,4.8,wp.y+n(p*.37)*1.7));
 vec3 stone=mix(vec3(.19,.164,.137),vec3(.71,.64,.51),fbm(p*1.6)+grain*.19+detail*.28);
 albedo=mix(albedo,stone,rock);
 float light=dot(normal,normalize(vec3(-.54,.76,.52)));
 albedo*=.58+.53*max(.0,light);
 gl_FragColor=vec4(mist(albedo,d),1.);
 }`,
  });
  // Culled tiles retain full DEM spacing on the playing corridor.
  for (let z = 0; z < c.h; z += 100)
    for (let x = 0; x < c.w; x += 100) {
      let center = [x + 50, z + 50],
        fine = c.paths.some((path) => path.some((v) => dist(v, center) < 240));
      let segments = fine ? 100 : 20;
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
function treeImage(seed) {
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
  for (let i = 0; i < 14000; i++) {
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
    ctx.fillStyle = "rgba(17,43,28,.32)";
    ctx.beginPath();
    ctx.ellipse(x + 3, z - 3, size * 0.6, size * 0.25, -0.74, 0, Math.PI * 2);
    ctx.fill();
  }
  const rocks = new T.InstancedMesh(
    new T.DodecahedronGeometry(1, 0),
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
    let s = 0.4 + rand() ** 2 * 2.35;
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
      new T.SphereGeometry(0.042, 24, 16),
      new T.MeshStandardMaterial({ color: 0xffffff }),
    );
  const pole = mesh(new T.CylinderGeometry(0.022, 0.022, 2.45), flat(0xffffff));
  pole.position.y = 1.225;
  const flag = mesh(new T.BoxGeometry(0.85, 0.5, 0.035), flat(0xff4627));
  flag.position.set(0.42, 2.2, 0);
  pin.add(pole, flag);
  scene.add(pin, ball);
  const markers = [-1, 1].map(() =>
    mesh(
      new T.SphereGeometry(0.105, 16, 10),
      new T.MeshStandardMaterial({ color: 0x1755a9 }),
    ),
  );
  scene.add(...markers);
  let shadow = mesh(
    new T.CircleGeometry(0.071, 24),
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
    renderer.setPixelRatio(Math.min(1.6, devicePixelRatio, 2000 / w));
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.fov = w / h < 1 ? 66 : 46;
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
  function draw({ pos, aim, target, teeLine, high, frame, clock }) {
    const h = c.height(pos);
    pin.position.copy(world(target));
    pin.rotation.y = -aim - Math.PI / 2;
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
      let fraction = innerHeight < 560 ? 0.14 : 0.207;
      let pitch =
        Math.atan2(from.y - h - 0.055, 7.4) -
        Math.atan(fraction * 2 * Math.tan((camera.fov * Math.PI) / 360));
      focus.y = from.y - 37.4 * Math.tan(pitch);
    }
    markers.forEach((m, i) => {
      m.visible = teeLine != null;
      if (m.visible) {
        let point = move(pos, teeLine + Math.PI / 2, i ? 1.72 : -1.72);
        m.position.copy(world(point, c.height(point) + 0.055));
      }
    });
    let current = world(pos, h + 0.055);
    if (frame) {
      let [t, x, z, y] = frame;
      current = V(x, y + 0.036, z);
      let weight = T.MathUtils.smoothstep(t, 0.8, 2.55);
      let look = move(move([x, z], aim, -13), aim + Math.PI / 2, 4.8);
      from.lerp(world(look, Math.max(y + 6, c.height(look) + 6)), weight);
      focus.lerp(V(x, y + 0.25, z), T.MathUtils.smoothstep(t, 0.08, 0.94));
    }

    skyMesh.position.copy(from);
    camera.position.copy(from);
    camera.lookAt(focus);
    ball.position.copy(current);
    ball.scale.setScalar(
      Math.max(1, camera.position.distanceTo(current) * 0.006),
    );
    shadow.position.set(
      current.x,
      c.height([current.x, current.z]) + 0.018,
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
  return { draw, project };
}
