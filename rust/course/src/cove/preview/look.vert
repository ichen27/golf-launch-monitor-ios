#version 330
uniform mat4 projection;
layout(location=0) in vec3 xyz;
layout(location=1) in vec3 col;
layout(location=2) in vec3 norm;
layout(location=3) in mat4 model;
out vec3 tint, pos, normal;
void main(){
    pos=(model*vec4(xyz,1.)).xyz;
    normal=mat3(model)*norm;
    tint=col;
    gl_Position=projection * vec4(pos,1.);
}
