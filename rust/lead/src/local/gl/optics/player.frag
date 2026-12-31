#version 330
in vec3 n,color,pos;
in float cloth;
uniform vec3 eye;
uniform bool shadow;
out vec4 rgba;
void main(){
    if(shadow){rgba=vec4(0.,0.,0.,-1.);return;}
    vec3 normal=normalize(n),v=normalize(eye-pos);
    if(dot(normal,v)<0.)normal=-normal;
    vec3 sun=normalize(vec3(-.36,-.28,1.));
    float fill=.72+.29*dot(normal,sun)+.10*max(normal.z,0.);
    float fold=sin(pos.z*96.+normal.x*3.+pos.y*15.)+.4*sin(pos.z*253.+pos.x*7.);
    float rim=pow(1.-max(0.,dot(normal,v)),3.);
    vec3 c=color*(fill+cloth*.024*fold)+vec3(.08,.106,.12)*rim;
    c+=.056*pow(max(0.,dot(normal,normalize(v+sun))),22.);
    rgba=vec4(c,length(eye-pos));
}
