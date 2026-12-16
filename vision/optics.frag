#version 330
// World axes: X downrange, Y right, Z up. Distances in metres.
uniform vec2 res,offset;
#ifdef WHOLE
uniform sampler2D bodyMap;
#endif
uniform bool sideways;
// Training only. RGB stays identical and the default alpha still labels the ball.
uniform bool labelHead;
uniform int marking;
uniform int markerCount;
uniform vec4 markerCaps[34];
uniform vec3 spinAxis;
uniform float spinStep,spinStart;
uniform vec3 eye,centers[3],heads[3],axes[3];
uniform mat3 view,faces[3],spins[3];
uniform float scan,shutter,middle,k1;
uniform int count;
vec3 ball,head,shaft;
mat3 face,turn;
uniform float seed,f,tee;
uniform int club;
uniform bool indoor;
// Zero values keep the published benchmark renderer unchanged.
uniform int venue, surfaceKind, clutterMode;
uniform float netDistance;
uniform bool usePlate;
uniform sampler2D plate;
// Unset uniforms preserve the original white-ball scenes.
uniform vec3 paint, matGain, illuminant;
uniform float shadeEdge;
// Ball-tracking scenarios can adjust the shaft and compact wood profile.
uniform float shaftLength, woodScale;
uniform bool putter;
out vec4 rgba;
uniform float R;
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
// Ellipsoids provide solid, depth-tested foreground occluders.
float oval(vec3 d, vec3 center, vec3 radius) {
    vec3 ray=d/radius;
    float t=sphere(eye/radius,normalize(ray),center/radius,1.);
    return t>=1e4?1e4:t/length(ray);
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
    if(putter){
        vec3 q=abs(p+vec3(.015,0.,0.))-vec3(.015,.053,.013);
        return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.);
    }
    if(club==0){
        // Convex crown and a flat striking face.
        float size=woodScale>0.?woodScale:1.;
        vec3 q=(p+vec3(.041*size,0.,0.))/(vec3(.064,.062,.030)*size);
        return max((length(q)-1.)*.029,p.x);
    }
    // Wider sole and a thinner top line. Raise the toe and round the corners.
    float h=club==1?.024:.029;
    float thick=mix(.010,.0035,smoothstep(-.008,.032,p.z));
    float toe=clamp(p.y/.045,-1.,1.);
    h+=.0045*toe;
    vec3 a=vec3(thick,.046-.004*toe*toe,h);
    vec3 q=abs(p-vec3(-thick,0.,h-.010))-a+.0034;
    return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.)-.0034;
}
vec3 turf(vec2 p){
    float g=hash(floor(p*560.)),n=noise(p*80.);
    float shade=.83+.28*g+.16*n+.12*noise(p*2.);
    vec3 grass=mix(vec3(.11,.32,.20),vec3(.31,.49,.16),hash(vec2(seed,.8)));
    if(surfaceKind==2) return grass*shade*(.94+.06*sign(sin(p.x*1.4)));
    if(surfaceKind==3) return vec3(.18,.33,.09)*shade*(.7+.55*noise(p*190.));
    if(surfaceKind==4) return vec3(.81,.68,.46)*shade*(.92+.08*noise(p*15.));
    if(surfaceKind==5) return vec3(.34,.32,.31)*(.85+.25*g+.1*line(p.y*210.,.4));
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
        float end=venue==0?2.5:5.1,wall=3.45;
        float tx=((d.x>0.?end:-4.0)-eye.x)/d.x;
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
            c*=.85+.09*cos(uv.x*4.)+.08*noise(uv*8.)+.06*noise(uv*1.5);
            c*=.92+.08*sin(uv.x*28.+sin(uv.y*2.))*smoothstep(.8,1.95,abs(p.y));
            c+=.038*grid+.03*seam;
            c=mix(c,vec3(.72,.76,.70),.75*ring);
            if(length(uv)<.055)c=vec3(.87,.48,.24);
            if(venue==1){
                c=vec3(.49,.45,.40)*(.95+.07*noise(uv*13.));
                if(p.z<.18)c*=.42;
                if(p.z>1.2 && p.z<2.6 && abs(p.y-1.3)<.65)
                    c=mix(vec3(.8,.92,.99),vec3(.3),line(p.y*2.,.045));
            }
            if(venue==2){
                float horizon=1.51+.09*sin(4.*p.y);
                c=p.z>horizon?vec3(.55,.74,.84):mix(vec3(.15,.34,.14),vec3(.36,.6,.22),smoothstep(0.,.5,1.-abs(p.y)));
                c*=.95+.09*noise(uv*30.);
            }
            if(abs(p.y)>1.95||p.z<.09||p.z>3.25)c=vec3(.065,.088,.10);
        }else{
            vec2 uv=vec2(p.x,p.z);
            float panel=line(uv.x*1.4,.016);
            c=vec3(.12,.15,.17)*(1.-.35*panel+.11*noise(uv*6.));
            c*=.74+.34*exp(-sq(p.z-1.)*.75)+.10*cos(p.x*5.);
            if(p.z<.09)c*=.45;
            if(p.z>.8&&p.z<2.3&&p.x>.4&&p.x<1.5){
                c=vec3(.045,.054,.064)+.12*noise(uv*1.9);
                if(abs(p.x-.95)<.50&&abs(p.z-1.55)<.68)c+=.11;
            }
            if(p.z>2.55&&p.z<2.63)c=vec3(.85,.89,.90);
        }
    }else{
        float u=atan(d.y,d.x)+17.*hash(vec2(seed,4.));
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
        if(matGain.g>0.) c*=mix(matGain,vec3(1.),smoothstep(1.,2.,length(p.xy)));
        c*=1.-.36*exp(-sq((p.y+.64)*3.)-sq((abs(p.x)-.26)*7.));
        // Diffuse occlusion under spare balls and directional cast shadows.
        for(int i=0;i<3;i++){
            if(clutterMode==1)break;
            vec2 q=p.xy-vec2(.32*hash(vec2(seed,i)),.56+.065*float(i));
            c*=1.-.48*exp(-dot(q,q)/.00058);
        }
        c*=.89+.12*noise(p.xy*.72+seed);
        if(indoor)c*=.77+.30*exp(-.29*dot(p.xy,p.xy));
        vec2 v=p.xy-ball.xy-vec2(.36,.28)*ball.z;
        c*=1.-.50*exp(-dot(v,v)/(.0006+.007*ball.z)-6.*ball.z);
        v=p.xy-head.xy-vec2(.36,.28)*head.z;
        c*=1.-.46*exp(-dot(v,v)/.003-5.*head.z);
        if(!indoor){
            c=mix(c,vec3(.55,.70,.55),smoothstep(5.,100.,t)*.63);
            if(venue==3 && t>4.){
                float bend=p.y-3.*sin(p.x*.08);
                if(abs(bend)>5.)c*=.72;
                if(length((p.xy-vec2(19.,-4.))/vec2(3.,1.8))<1.) c=vec3(.81,.74,.56);
            }
            if(venue!=3 && t>15.&&d.z>-.18){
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
vec4 trace(vec3 d){
    float t=1e4;
    vec3 c=backdrop(d,t);
    vec3 light=normalize(vec3(-.36,-.28,1.));
    if(!indoor && venue!=3 && d.x>0.1){
        for(int i=0;i<3;i++){
            vec3 pole=vec3(29.+float(i)*14.,(float(i)-1.)*8.,0.);
            vec2 q=(eye+d*(pole.x-eye.x)/d.x-pole).yz;
            if((pole.x-eye.x)/d.x<t && q.y>0.&&q.y<2.3){
                if(abs(q.x)<.030)c=vec3(.9,.88,.8);
                if(q.x>0.&&q.x<.82&&q.y>1.81+.27*q.x)c=vec3(.89,.24,.11);
            }
        }
    }
    if(netDistance>0. && d.x>.01){
        float dist=(netDistance-eye.x)/d.x;
        vec2 q=(eye+dist*d).yz;
        if(dist<t && abs(q.x)<3.3 && q.y<3.45 && q.y>0.){
            float mesh=max(line(q.x*16.,.11),line(q.y*16.,.11));
            if(abs(q.x)>3.26 || q.y>3.41)mesh=1.;
            c=mix(c,vec3(.035,.054,.05),mesh*.8);
        }
    }
    if(usePlate){
        // Private empty scene in sensor coordinates. Retain the modeled
        // ground depth for occlusion, then draw the player, club and ball.
        vec2 pixel=(gl_FragCoord.xy+offset)/res;
        c=texture(plate,vec2(pixel.x,1.-pixel.y)).rgb;
    }
    float s;
#ifdef WHOLE
    vec4 body=texelFetch(bodyMap,ivec2(gl_FragCoord.xy),0);
    if(body.a<0.) c*=indoor?.83:.66;
    if(body.a>0. && body.a<t){t=body.a;c=body.rgb;}
#else
    // Stance proxy at the golfer side of the mat. The camera arcs on
    // the opposite side. Clothes and shoes can occlude flight and club.
    vec3 cloth=mix(vec3(.065,.084,.11),vec3(.61,.58,.51),hash(vec2(seed,6.)));
    float stance=.22+.09*hash(vec2(seed,7.));
    for(int i=-1;i<=1;i+=2){
        float x=stance*float(i);
        vec3 foot=vec3(x,-.735,.055);
        s=oval(d,foot,vec3(.063,.145,.061));
        if(s<t){
            t=s;
            vec3 q=(eye+d*t-foot)/vec3(.063,.145,.061);
            c=vec3(.79,.81,.80)*(.83+.17*q.z);
            if(q.z<-.35||abs(q.y+.27)<.07||abs(q.y+.52)<.07)c*=.25;
        }
        vec3 ankle=vec3(x,-.78,.066);
        vec3 knee=vec3(.84*x,-.72,.52);
        vec3 hip=vec3(.38*x,-.85,.96);
        for(int k=0;k<2;k++){
            vec3 a=k==0?ankle:knee;
            vec3 b=k==0?knee:hip;
            vec3 u=normalize(b-a);
            s=tube(eye,d,a,u,length(b-a),k==0?.077:.10);
            s=min(s,sphere(eye,d,b,k==0?.098:.101));
            if(s<t){
                t=s;
                vec3 v=eye+d*t-a;
                vec3 n=normalize(v-u*dot(u,v));
                c=cloth*(.74+.25*dot(n,light)+.045*sin(v.z*98.+3.*n.x));
            }
        }
    }
    s=oval(d,vec3(0,-.79,1.2),vec3(.239,.174,.405));
    if(s<t){t=s;c=vec3(.11,.27,.36)*(.8+.19*noise((eye+t*d).xz*22.));}
#endif
    vec3 a=head-face[1]*(club==0?.046:.041)-face[0]*.011;
    float len=shaftLength>0.?shaftLength:(club==0?1.135:(club==1?.916:.885));
    s=tube(eye,d,a,shaft,len,.005);
    if(s<t){
        t=s;
        vec3 v=eye+d*t-a;
        vec3 n=normalize(v-shaft*dot(v,shaft));
        float z=dot(v,shaft);
        c=vec3(.24,.28,.30)+.49*pow(abs(dot(n,light)),4.);
        if(club==0)c*=.44;
        if(z>.02&&z<.055)c=vec3(.12,.14,.15);
    }
    s=tube(eye,d,a,shaft,.066,.0074);
    if(s<t){
        t=s;
        vec3 v=eye+d*t-a;
        float h=dot(v,shaft);
        vec3 n=normalize(v-h*shaft);
        c=h>.053?vec3(.065,.07,.08):vec3(.29,.32,.34)+.54*pow(abs(dot(n,light)),5.);
    }
    if(tube(eye,d,a+shaft*(len-.25),shaft,.25,.014)<t){
        t=tube(eye,d,a+shaft*(len-.25),shaft,.25,.014);
        c=vec3(.06,.07,.07);
    }
    float headDepth=-1.;
    s=sphere(eye,d,head,.115);
    if(s<t){
        vec3 p;
        for(int i=0;i<48;i++){
            p=(eye+s*d-head)*face;
            float dist=clubShape(p);
            if(dist<.0001){
                headDepth=s;
                t=s;
                vec2 e=vec2(.00015,0.);
                vec3 n=face*normalize(vec3(clubShape(p+e.xyy)-dist,clubShape(p+e.yxy)-dist,clubShape(p+e.yyx)-dist));
                vec3 r=reflect(d,n);
                float shine=pow(max(0.,dot(r,light)),10.);
                float env=.42+.32*r.z+.17*sin(r.z*13.);
                c=vec3(.74,.80,.84)*env+shine*.8+.05;
                if(club==0)c=vec3(.035,.065,.10)+.1*env+shine*.67;
                if(p.x>-.0005)c=vec3(.50,.56,.59)+.14*env-.26*line(p.z*310.,.14)*float(abs(p.y)<.033);
                else if(club==0&&abs(p.y)<.002&&p.z>.016)c=vec3(.4,.84,.74);
                else if(club!=0&&p.x<-.006&&abs(p.y)<.036&&p.z>.001&&p.z<.024)
                    c=abs(p.z-.010)<.002?vec3(.04,.61,.56):vec3(.09,.15,.19);
                break;
            }
            s+=dist;
            if(s>t||length(p)>.119)break;
        }
    }
    s=tube(eye,d,vec3(0),vec3(0,0,1),tee,.0035);
    if(s<t){t=s;c=vec3(.89,.73,.45);}
    if(clutterMode==2){
        // A ball basket and alignment rods on the far side of the hitting area.
        s=oval(d,vec3(.53,.62,.18),vec3(.16,.16,.22));
        if(s<t){t=s;c=vec3(.17,.21,.23)+.23*line((eye+s*d).z*27.,.25);}
        for(int i=0;i<3;i++){
            s=tube(eye,d,vec3(.55,.62,.08),normalize(vec3(float(i)*.12-.12,.07,.9)),1.2,.012);
            if(s<t){t=s;c=vec3(.9,.52,.09);}
        }
    }
    // Spare balls in the scene are distractors, never positive labels.
    for(int i=0;i<3;i++){
        if(clutterMode==1)break;
        vec3 extra=vec3(.32*hash(vec2(seed,i)),.56+.065*float(i),R);
        s=sphere(eye,d,extra,R);
        if(s<t){
            t=s;
            vec3 spare=(paint.r>0. && i==0)?paint:vec3(.66,.68,.64);
            c=spare*(.65+.34*dot(normalize(eye+d*t-extra),light));
        }
    }
    float mask=labelHead && headDepth==t ? 1. : 0.;
    s=sphere(eye,d,ball,R);
    if(s<t){
        vec3 n=normalize(eye+s*d-ball),rot=n*turn;
        // 18 latitude bands, 194 dimples per hemisphere. Approximate
        // the indentations with perturbed normals, leaving silhouette intact.
        float rows[9]=float[9](34.,33.,31.,28.,24.,19.,14.,8.,3.);
        float lat=asin(clamp(abs(rot.z),0.,1.));
        float row=clamp(floor(lat*5.729578),0.,8.);
        float stepAngle=6.2831853/rows[int(row)];
        float lon=atan(rot.y,rot.x);
        vec2 q=vec2((fract(lon/stepAngle+.5*row)-.5)*stepAngle*cos(lat),
                    lat-(row+.5)*.17453293);
        vec3 u=normalize(vec3(-rot.y,rot.x,0.));
        vec3 v=cross(rot,u)*sign(rot.z);
        vec3 bump=turn*(q.x*u+q.y*v);
        vec3 normal=normalize(n-2.9*bump*(1.-smoothstep(.071,.084,length(q))));
        if(marking==5) normal=n; // Smooth foam, without dimples or ink.
        float shade=.71+.285*dot(normal,light)+.14*pow(max(0.,dot(reflect(d,normal),light)),38.);
        c=(paint.r>0.?paint:vec3(1.,1.,.975))*shade;
        // Separate textures for optical spin trials. Zero retains the original replay.
        if(marking==1 && rot.y>.93 && abs(rot.z)<.06 && sin(50.*rot.x)>.0)c*=.16;
        if(marking==4){
            for(int k=0;k<markerCount;k++){
                if(dot(rot,markerCaps[k].xyz)>markerCaps[k].w)c*=.13;
            }
        }
        if(marking==3){
            // Aperiodic spiral of large ink dots with two different diameters.
            for(int k=0;k<34;k++){
                float z=1.-(float(k)+.5)/17.;
                float phi=2.39996323*float(k);
                vec3 dotPos=vec3(sqrt(1.-z*z)*vec2(cos(phi),sin(phi)),z);
                if(dot(rot,dotPos)>(k%3==1?.977:.988))c*=.06;
            }
        }
        if((marking==0 || marking==2) && abs(rot.z)<.037&&rot.y>.50)c*=vec3(.09,.21,.31);
        if((marking==0 || marking==2) && abs(abs(rot.z)-.067)<.009&&rot.y>.68)c*=vec3(.23,.42,.6);
        mask=labelHead ? 0. : 1.;
    }
    c*=.91+.15*hash(vec2(seed,5.));
    if(illuminant.g>0.){
        c*=illuminant;
        if(shadeEdge!=0.) c*=mix(.57,1.12,smoothstep(-.12,.12,(eye+t*d).x-shadeEdge));
    }
    return vec4(c,mask);
}
void main(){
    vec2 sensor=gl_FragCoord.xy+offset;
    vec2 uv=(sensor-.5*res)/f;
    vec2 raw=uv;
    for(int i=0;i<3;i++)uv=raw/(1.+k1*dot(uv,uv));
    vec3 d=normalize(view*vec3(uv,1.));
    float rowTime=scan*(.5-sensor.y/res.y);
    // A clockwise turn puts the last native scan row on the display's left.
    if(sideways)rowTime=scan*(.5-sensor.x/res.x);
    float halfSpan=(abs(scan)+shutter)*.5;
    rgba=vec4(0.);
    for(int j=0;j<count;j++){
        float dt=rowTime+shutter*((float(j)+.5)/float(count)-.5);
        int i=dt<middle?0:1;
        float w=i==0?(dt+halfSpan)/max(.0000001,halfSpan+middle):
                       (dt-middle)/max(.0000001,halfSpan-middle);
        ball=mix(centers[i],centers[i+1],w);
        head=mix(heads[i],heads[i+1],w);
        shaft=normalize(mix(axes[i],axes[i+1],w));
        face=faces[i]*(1.-w)+faces[i+1]*w;
        turn=spins[i]*(1.-w)+spins[i+1]*w;
        if(marking>0){
            // Interpolating spinning matrices can shrink the printed pattern.
            float a=spinStep*(max(0.,dt+spinStart)-max(0.,spinStart));
            mat3 K=mat3(0.,spinAxis.z,-spinAxis.y,-spinAxis.z,0.,spinAxis.x,spinAxis.y,-spinAxis.x,0.);
            turn=(mat3(1.)+sin(a)*K+(1.-cos(a))*K*K)*spins[1];
        }
        vec4 color=trace(d);
        rgba+=vec4(color.rgb*color.rgb,color.a);
    }
    rgba/=float(count);
    rgba.rgb=sqrt(rgba.rgb)*(1.-.31*dot(uv,uv));
}
