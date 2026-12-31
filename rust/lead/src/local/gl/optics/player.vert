#version 330
layout(location=0) in vec3 point;
layout(location=1) in vec3 normal;
layout(location=2) in vec3 paint;
layout(location=3) in float material;
uniform vec3 eye;
uniform mat3 camera;
uniform vec2 scale;
uniform bool shadow;
out vec3 n,color,pos;
out float cloth;
void main(){
    pos=point;
    color=paint;
    n=normal;
    cloth=material;
    vec3 q=pos;
    if(shadow)q=vec3(q.xy+q.z*vec2(.36,.28),.001);
    vec3 local=camera*(q-eye);
    gl_Position=vec4(scale*local.xy,local.z-.1,local.z);
}
