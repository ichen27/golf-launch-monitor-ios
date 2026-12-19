#version 330
uniform vec3 eye, sun;
uniform mat4 light;
uniform sampler2D sky, fair, detail, grain;
uniform sampler2DShadow shade;
uniform float seconds;
uniform int kind;
in vec3 tint, pos, normal;
out vec4 color;
vec3 dome(vec3 d) {
    vec2 uv = vec2(.5+atan(d.x,d.z)*.15915494,.5+asin(clamp(d.y,-1.,1.))*.31831);
    vec3 skyColor=textureLod(sky,uv,0.).rgb;
    return mix(vec3(.98,.891,.728),skyColor,smoothstep(-.025,.153,d.y)*.91);
}
float shadow(vec3 n) {
    vec3 p=(light*vec4(pos+.021*n,1.)).xyz*.5+.5;
    if(min(p.x,p.y)<.002||max(p.x,p.y)>.998)return 1.;
    p.z-=.00013+.00016*(1.-clamp(dot(n,sun),0.,1.));
    float s=0.;
    for(int i=-1;i<=1;i++)for(int j=-1;j<=1;j++)
        s+=texture(shade,p+vec3(float(i),float(j),0.)/4096.);
    return s/9.;
}
void main(){
    vec3 dir=normalize(pos-eye), n=normalize(normal);
    float dist=length(eye-pos);
    if(kind==5){color=vec4(tint,1);return;}
    if(kind==4){color=vec4(dome(dir),1);return;}
    if(dot(n,dir)>0.)n=-n;
    float vis=shadow(n);
    vec3 base=tint;
    vec2 uv=pos.xz;
    if(kind==1) {
        base=texture(fair,(uv+vec2(100,20))/vec2(200,360)).rgb;
        vec2 offset=.072*sin(uv*vec2(7.,4.))+.09*sin(uv.yx*vec2(3.,8.));
        vec3 blades=texture(detail,uv*1.32+offset).rgb*.54+texture(detail,mat2(.88,-.475,.475,.88)*uv*2.11+offset).rgb*.46;
        vec3 spots=texture(grain,uv*.146).rgb;
        vec3 fiber=texture(grain,uv*2.5).rgb;
        float m=clamp(1.-dist/62.,0.,1.);
        base*=1.+.24*(spots.r-.5)+.15*(fiber.g-.5)*m;
        base+=vec3(.65,.7,.52)*(blades.g-.44)*m*.38;
        base*=.98+.08*clamp(dot(n,-dir),0.,1.);
        if (base.r>base.g)base*=.96+.047*cos(39.*uv.y+11.*sin(uv.x*.84+uv.y*.2)+.3*sin(5.*uv.x))*(1.-smoothstep(8.,18.,dist));
        float mark = length(vec2(abs(uv.x)-1.60,uv.y-.12));
        base*=1.-.32*exp(-85.*mark*mark);
        n=normalize(n+vec3(fiber.r-.5,0.,fiber.g-.5)*m*.25);
    }
    if(kind==2) {
        vec2 a=vec2(.14*uv.x+.046*uv.y,.52*uv.y);
        float r=texture(grain,.10*a+vec2(.02*seconds,.12*seconds)).r;
        float w=texture(grain,.054*a+vec2(-.038*seconds,.079*seconds)).g;
        n=normalize(vec3(.125*(w-.5),1.,.145*(r-.5)+.023*sin(3.*uv.x+17.*uv.y+2.*seconds)));
        vec3 refl=reflect(dir,n);
        float fres=pow(1.-max(0.,dot(-dir,n)),4.);
        vec3 sr=mix(dome(refl),vec3(.21,.35,.29),1.-smoothstep(-.06,.11,refl.y));
        vec3 surface=mix(vec3(.075,.277,.277),vec3(.22,.46,.43),.5+.4*sin(.19*uv.y+.16*uv.x)+.16*r);
        base=mix(surface,sr,.18+.62*fres)+vec3(.9,.83,.68)*pow(max(dot(refl,sun),0.),350.);
    }
    float cosSun=dot(n,sun);
    if(kind==3)cosSun=.3+.65*abs(cosSun);
    vec3 fill=mix(vec3(.36,.33,.26),vec3(.42,.51,.64),.5+.5*n.y);
    vec3 radiance=fill*.56+vec3(1.046,.965,.79)*vis*max(0.,cosSun);
    vec3 rgb=base*sqrt(max(radiance,0.));
    if(kind==2)rgb=base*(.72+.28*vis);
    if(kind==3)rgb+=vec3(.058,.058,.019)*pow(max(0.,dot(dir,sun)),3.)*vis;
    if(kind==6)rgb+=.28*pow(max(0.,dot(reflect(dir,n),sun)),42.);
    if(kind==7){
        float sw=texture(grain,vec2(.002,.04)*uv+vec2(0,seconds*.011)).b;
        rgb=mix(vec3(.12,.344,.408),vec3(.29,.477,.59),smoothstep(110.,550.,dist))+.083*(sw-.5);
    }
    float fog=1.-exp(-dist*(kind==7?.00083:.0011));
    rgb=mix(rgb,vec3(.745,.817,.88),fog);
    color=vec4(clamp(rgb,0.,1.),1.);
}
