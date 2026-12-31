uniform bool cached;
uniform sampler2D cacheTex;
float raydist(vec3 d, vec3 pt) {
    vec3 v=pt-eye;
    vec3 delta=v-max(0.,dot(v,d))*d;
    return length(delta);
}
bool nearMotion(vec3 d) {
    float dh=max(distance(heads[1],heads[0]),distance(heads[1],heads[2]));
    float db=max(distance(centers[1],centers[0]),distance(centers[1],centers[2]));
    if(raydist(d,centers[1])<R+.004+db || raydist(d,heads[1])<.12+dh) return true;
    vec3 a=heads[1]-faces[1][1]*(club==0?.046:.041)-faces[1][0]*.011;
    vec3 u=axes[1]-d*dot(axes[1],d);
    float s=clamp(dot(eye-a,u)/max(.0000001,dot(u,u)),0.,max(shaftLength,1.14));
    if (raydist(d,a+s*axes[1])<.02+dh*1.1) return true;
    if (d.z<0.) {
        vec2 g=eye.xy-d.xy*(eye.z/d.z);
        if(distance(g,heads[1].xy+vec2(.36,.28)*heads[1].z)<.188+1.12*dh) return true;
        if(distance(g,centers[1].xy+vec2(.36,.28)*centers[1].z)<.19+1.12*db) return true;
    }
    return false;
}
