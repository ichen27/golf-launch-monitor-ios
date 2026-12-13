#version 330
// World axes: X downrange, Y right, Z up. Distances in metres.
uniform vec2 res;
uniform vec3 eye,ball,head,shaft;
uniform mat3 view,face,turn;
uniform float seed,f,tee;
uniform int club;
uniform bool indoor;
out vec4 rgba;
const float R=.021335;
float hash(vec2 p){
    vec3 p3=fract(vec3(p.xyx)*.1031);
    p3+=dot(p3,p3.yzx+33.33);
    return fract((p3.x+p3.y)*p3.z);
}
float noise(vec2 p){
    vec2 i=floor(p),u=fract(p);u=u*u*(3.-2.*u);
    return mix(mix(hash(i),hash(i+vec2(1,0)),u.x),mix(hash(i+vec2(0,1)),hash(i+1.),u.x),u.y);
}
float sq(float x){return x*x;}
float line(float x,float w){return 1.-smoothstep(w*.5,w,abs(fract(x+.5)-.5));}
float sphere(vec3 o,vec3 d,vec3 center,float r){
    vec3 p=center-o;
    float b=dot(p,d);
    vec3 v=p-b*d;
    float h=r*r-dot(v,v);
    return h<0.||b<0.?1e4:b-sqrt(h);
}
float tube(vec3 p,vec3 d,vec3 a,vec3 u,float len,float r){
    vec3 v=p-a;
    vec3 x=d-u*dot(d,u),y=v-u*dot(v,u);
    float k=dot(x,x),b=dot(x,y),h=b*b-k*(dot(y,y)-r*r);
    if(h<0.||k<.000001)return 1e4;
    float t=(-b-sqrt(h))/k;
    float s=dot(v+t*d,u);
    return s>0.&&s<len&&t>0.?t:1e4;
}
float clubShape(vec3 p){
    if(club==0){
        // Convex crown and a flat striking face.
        vec3 q=(p+vec3(.039,0.,0.))/vec3(.062,.061,.029);
        return max((length(q)-1.)*.029,p.x);
    }
    float h=club==1?.025:.033;
    vec3 a=vec3(.010,.047,h+.005*p.y/.05);
    vec3 q=abs(p-vec3(-.010,0.,h-.012))-a+.004;
    return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.)-.004;
}
vec3 turf(vec2 p){
    float g=hash(floor(p*560.)),n=noise(p*80.);
    float shade=.83+.28*g+.16*n+.12*noise(p*2.);
    vec3 grass=mix(vec3(.11,.32,.20),vec3(.31,.49,.16),hash(vec2(seed,.8)));
    if(abs(p.y)<1.34&&abs(p.x)<.92){
        vec3 c=grass*shade;
        if(abs(p.x)>.895||abs(p.y)>1.31)c=vec3(.09,.15,.14);
        if(abs(abs(p.y)-.45)<.005&&abs(p.x)<.78)c=vec3(.70,.82,.67);
        if(abs(p.y)<.007&&p.x>.2&&p.x<.55)c=vec3(.7,.77,.62);
        if(length(p+vec2(0,.72))<.4)c*=.94;
        return c;
    }
    if(indoor)return vec3(.09,.22,.17)*shade;
    return vec3(.29,.52,.21)*(.85+.10*floor(mod(p.x/6.,2.))+.1*n+.17*g);
}
vec3 backdrop(vec3 d,inout float t){
    float a=hash(vec2(seed,12.));
    vec3 c;
    if(indoor){
        float end=2.5,wall=2.25;
        float tx=d.x>0.?(end-eye.x)/d.x:1e4;
        float ty=(sign(d.y)*wall-eye.y)/d.y;
        float tz=(3.6-eye.z)/d.z;
        t=min(tx,min(ty,d.z>0.?tz:1e4));
        vec3 p=eye+d*t;
        if(t==tx){
            vec2 uv=vec2(p.y,p.z-1.35);
            float grid=max(line(uv.x*18.,.114),line(uv.y*18.,.114));
            float ring=1.-smoothstep(.012,.018,abs(length(uv)-.42));
            float seam=max(line(uv.x*.8,.006),line(uv.y*.8,.006));
            c=mix(vec3(.11,.16,.19),vec3(.40,.43,.42),a);
            c*=.88+.1*cos(uv.x*4.)+.05*noise(uv*8.);
            c+=.038*grid+.03*seam;
            c=mix(c,vec3(.72,.76,.70),.75*ring);
            if(length(uv)<.055)c=vec3(.87,.48,.24);
            if(abs(p.y)>1.95||p.z<.09||p.z>3.25)c=vec3(.065,.088,.10);
        }else{
            vec2 uv=vec2(p.x,p.z);
            float panel=line(uv.x*1.4,.016);
            c=vec3(.12,.15,.17)*(1.-.35*panel+.11*noise(uv*6.));
            c+=vec3(.35,.75,.70)*exp(-abs(p.z-.23)*38.);
            if(p.z>2.55&&p.z<2.63)c=vec3(.85,.89,.90);
        }
    }else{
        float u=atan(d.y,d.x)+seed;
        float hill=.012+.025*noise(vec2(u*7.,1.))+.026*noise(vec2(u*18.,3.));
        float trees=hill+.021*noise(vec2(u*156.,.1))+.006*noise(vec2(u*480.,.5));
        c=mix(vec3(.85,.91,.94),vec3(.29,.59,.85),clamp(d.z*2.6,0.,1.));
        c+=.09*noise(vec2(u*12.,d.z*30.));
        if(d.z<trees)c=vec3(.11,.27,.17)*(.82+.38*noise(vec2(u*140.,d.z*175.)))+.05;
        else if(d.z<.07+.04*noise(vec2(u*5.,3.)))c=vec3(.38,.52,.51);
    }
    if(d.z<0.&&-eye.z/d.z<t){
        t=-eye.z/d.z;
        vec3 p=eye+d*t;
        c=turf(p.xy);
        vec2 v=p.xy-ball.xy-vec2(.36,.28)*ball.z;
        c*=1.-.50*exp(-dot(v,v)/(.0006+.007*ball.z)-6.*ball.z);
        v=p.xy-head.xy-vec2(.36,.28)*head.z;
        c*=1.-.46*exp(-dot(v,v)/.003-5.*head.z);
        if(!indoor){
            c=mix(c,vec3(.55,.70,.55),smoothstep(5.,100.,t)*.63);
            if(t>15.&&d.z>-.18){
                for(int i=0;i<3;i++){
                    vec2 v=p.xy-vec2(29.+float(i)*14.,(float(i)-1.)*8.);
                    float circle=length(v);
                    if(circle<4.5)c*=.8;
                    if(abs(circle-4.5)<.19||abs(circle-2.2)<.13)c=vec3(.91,.9,.77);
                }
            }
        }
    }
    return c;
}
void main(){
    vec3 d=normalize(view*vec3(gl_FragCoord.xy-.5*res,f));
    float t=1e4;
    vec3 c=backdrop(d,t);
    vec3 light=normalize(vec3(-.36,-.28,1.));
    vec3 a=head-face[1]*(club==0?.046:.041)-face[0]*.011;
    float len=club==0?1.15:.94;
    float s=tube(eye,d,a,shaft,len,.006);
    if(s<t){
        t=s;
        vec3 v=eye+d*t-a;
        vec3 n=normalize(v-shaft*dot(v,shaft));
        float z=dot(v,shaft);
        c=vec3(.24,.28,.30)+.49*pow(abs(dot(n,light)),4.);
        if(club==0)c*=.44;
        if(z>.02&&z<.055)c=vec3(.12,.14,.15);
    }
    if(tube(eye,d,a+shaft*(len-.25),shaft,.25,.014)<t){
        t=tube(eye,d,a+shaft*(len-.25),shaft,.25,.014);
        c=vec3(.06,.07,.07);
    }
    s=sphere(eye,d,head,.115);
    if(s<t){
        vec3 p;
        for(int i=0;i<48;i++){
            p=(eye+s*d-head)*face;
            float dist=clubShape(p);
            if(dist<.0001){
                t=s;
                vec2 e=vec2(.00015,0.);
                vec3 n=face*normalize(vec3(clubShape(p+e.xyy)-dist,clubShape(p+e.yxy)-dist,clubShape(p+e.yyx)-dist));
                vec3 r=reflect(d,n);
                float shine=pow(max(0.,dot(r,light)),10.);
                float env=.42+.32*r.z+.17*sin(r.z*13.);
                c=vec3(.74,.80,.84)*env+shine*.8+.05;
                if(club==0)c=vec3(.035,.065,.10)+.1*env+shine*.67;
                if(p.x>-.0005)c=vec3(.40,.46,.49)+.2*line(p.z*340.,.16);
                else if(club==0&&abs(p.y)<.002&&p.z>.016)c=vec3(.4,.84,.74);
                else if(club!=0&&p.x<-.017&&abs(p.y)<.036&&p.z>.001&&p.z<.024)
                    c=abs(p.z-.010)<.002?vec3(.04,.61,.56):vec3(.09,.15,.19);
                break;
            }
            s+=dist;
            if(s>t||length(p)>.119)break;
        }
    }
    s=tube(eye,d,vec3(0),vec3(0,0,1),tee,.0035);
    if(s<t){t=s;c=vec3(.89,.73,.45);}
    // Spare balls in the scene are distractors, never positive labels.
    for(int i=0;i<3;i++){
        vec3 extra=vec3(.32*hash(vec2(seed,i)),.56+.065*float(i),R);
        s=sphere(eye,d,extra,R);
        if(s<t){t=s;c=vec3(.66,.68,.64)*(.65+.34*dot(normalize(eye+d*t-extra),light));}
    }
    float mask=0.;
    s=sphere(eye,d,ball,R);
    if(s<t){
        vec3 n=normalize(eye+s*d-ball),rot=n*turn;
        vec2 uv=vec2(atan(rot.y,rot.x)*3.8197,asin(clamp(rot.z,-1.,1.))*3.8197);
        uv.x+=.5*mod(floor(uv.y),2.);
        vec2 q=fract(uv)-.5;
        float dimples=length(q)<.39?q.y*.11:0.;
        float shade=.73+.26*dot(n,light)+dimples;
        c=vec3(1.,1.,.975)*shade;
        if(abs(rot.z)<.046&&rot.y>.42)c*=vec3(.07,.27,.38);
        mask=1.;
    }
    c*=.91+.15*hash(vec2(seed,5.));
    rgba=vec4(c,mask);
}
