import * as T from "three";

// Joined rings in world space. Each ring has the original sample time, so
// a seek or a skipped frame cannot change the shape or reveal future flight.
const sides = 10;
function tube(points, trace) {
  const centers = [], normals = [], times = [], indices = [];
  const axis = new T.Vector3(0, 1, 0);
  const tangent = new T.Vector3(), across = new T.Vector3();
  points.forEach((p, i) => {
    tangent.subVectors(points[i + 1] ?? p, points[i - 1] ?? p).normalize();
    if (!tangent.lengthSq()) tangent.set(0, 0, 1);
    if (Math.abs(axis.dot(tangent)) > 0.9999) {
      if (Math.abs(tangent.x) < 0.9) axis.set(1, 0, 0);
      else axis.set(0, 1, 0);
    }
    across.crossVectors(tangent, axis).normalize();
    axis.crossVectors(across, tangent);
    for (let k = 0; k < sides; k++) {
      const angle = k * Math.PI * 2 / sides;
      centers.push(p.x, p.y, p.z);
      normals.push(...axis.clone().multiplyScalar(Math.cos(angle))
        .addScaledVector(across, Math.sin(angle)).toArray());
      times.push(trace[i][0]);
      if (i) {
        const a = i * sides + k, b = i * sides + (k + 1) % sides;
        indices.push(a - sides, b - sides, a, b - sides, b, a);
      }
    }
  });
  const geometry = new T.BufferGeometry();
  geometry.setAttribute("position", new T.Float32BufferAttribute(centers, 3));
  geometry.setAttribute("normal", new T.Float32BufferAttribute(normals, 3));
  geometry.setAttribute("stamp", new T.Float32BufferAttribute(times, 1));
  geometry.setIndex(indices);
  return geometry;
}

export function createTracer(scene, ball, camera, toWorld) {
  const uniforms = {
    tip: {value: new T.Vector3()}, now: {value: 0}, contact: {value: 0},
  };
  const material = new T.ShaderMaterial({
    uniforms,
    vertexShader: `
      attribute float stamp;
      uniform float now, contact;
      uniform vec3 tip;
      varying vec3 shade;
      void main() {
        // Only the final, partially played segment needs interpolation.
        vec3 center = stamp > now ? tip : position;
        vec3 view = cameraPosition - center;
        float distanceToEye = length(view);
        float age = max(0., now - stamp);
        float air = 1. - smoothstep(contact, contact + .12, stamp);
        float width = mix(.48, 1., air) * mix(1., .42, smoothstep(.14, 2.2, age));
        width *= mix(.55, 1., smoothstep(.0, .08, age));
        // Retain some perspective at distance while keeping the line readable.
        float radius = min(.085 + .0036 * distanceToEye, .008 * distanceToEye) * width;
        float facing = max(dot(normal, normalize(view)), 0.);
        vec3 rim = mix(vec3(.84, .20, .065), vec3(1., .69, .14), exp(-age * 3.));
        vec3 core = mix(vec3(1., .44, .09), vec3(1., .91, .56), exp(-age * 2.8));
        shade = mix(rim, core, smoothstep(.03, .80, facing));
        gl_Position = projectionMatrix * viewMatrix * vec4(center + radius * normal, 1.);
      }`,
    fragmentShader: `
      varying vec3 shade;
      void main() { gl_FragColor = vec4(shade, 1.); }`,
  });
  const mesh = new T.Mesh(new T.BufferGeometry(), material);
  mesh.visible = false;
  scene.add(mesh);
  let active;
  return (flight, sample) => {
    mesh.visible = !!flight && sample.frame[0] > 0;
    ball.material.emissive.setHex(flight ? 0xaaaaaa : 0x000000);
    if (!flight) return;
    if (active !== flight) {
      active = flight;
      mesh.geometry.dispose();
      mesh.geometry = tube(flight.trace.map(toWorld), flight.trace);
      uniforms.contact.value = flight.hang;
    }
    const rings = Math.min(sample.index + 1, flight.trace.length - 1);
    mesh.geometry.setDrawRange(0, rings * sides * 6);
    uniforms.tip.value.copy(ball.position);
    uniforms.now.value = sample.frame[0];
    // A lit sphere with a minimum angular size instead of a screen-space dot.
    const radius = Math.max(.1, camera.position.distanceTo(ball.position) * .0135);
    ball.scale.setScalar(radius / ball.geometry.parameters.radius);
  };
}
