Shader "SwingScope/TourLinks"
{
    Properties
    {
        _Grass("Putting surface",2D)="white"{}
        _Layout("Course layout",Float)=0
        _GreenCut("Green",2D)="white"{}
        _FairwayCut("Fairway",2D)="white"{}
        _RoughCut("Rough",2D)="white"{}
        _SandCut("Bunker",2D)="white"{}
        _RoughNormal("Fescue relief",2D)="bump"{}
        _SandNormal("Raked sand relief",2D)="bump"{}
        _SandBed("Sand bed",2D)="white"{}
        _Rough("Fescue",2D)="white"{}
        _Cliff("Rock",2D)="white"{}
    }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Geometry" }
        Cull Off
        Pass
        {
            HLSLPROGRAM
            #pragma target 3.0
            #pragma vertex Vert
            #pragma fragment Frag
            #pragma multi_compile _ _MAIN_LIGHT_SHADOWS _MAIN_LIGHT_SHADOWS_CASCADE
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Lighting.hlsl"
            TEXTURE2D(_Rough); SAMPLER(sampler_Rough);
            TEXTURE2D(_RoughNormal);
            TEXTURE2D(_GreenCut);
            TEXTURE2D(_FairwayCut); SAMPLER(sampler_FairwayCut);
            TEXTURE2D(_RoughCut);
            TEXTURE2D(_SandCut);
            TEXTURE2D(_Cliff);
            TEXTURE2D(_SandBed);
            TEXTURE2D(_SandNormal);
            TEXTURE2D(_Grass);
            SAMPLER(sampler_Grass);
            float4 _Green[5], _Sand[7];
            float _Layout, _Dusk, _LinksWarmth, _ArcRange, _ArcHeight;
            TEXTURE2D(_ArcCuts); SAMPLER(sampler_ArcCuts);
            float4 _ArcScale;
            float4 _GolfBall, _Tee, _Pin, _PinSize;
            float4 _Shadow;
            struct Varyings {float4 position:SV_POSITION;float2 uv:TEXCOORD0;float3 normal:TEXCOORD1;float3 world:TEXCOORD2;float3 cover:TEXCOORD3;float4 cuts:TEXCOORD4;};
            Varyings Vert(float4 p:POSITION,float2 uv:TEXCOORD0,float3 n:NORMAL,float3 cover:TEXCOORD1,float4 cuts:TEXCOORD2)
            {
                Varyings o;
                o.position=TransformObjectToHClip(p.xyz);
                o.cuts=cuts; o.cover=cover; o.uv=uv; o.normal=n; o.world=p.xyz;
                return o;
            }
            float hash21(float2 p)
            {
                float3 a=frac(p.xyx*float3(.1031,.103,.0973));
                a+=dot(a,a.yzx+33.33);
                return frac((a.x+a.y)*a.z);
            }
            float field(float2 p)
            {
                float2 a=floor(p),u=frac(p);
                u=u*u*(3.-2.*u);
                return lerp(lerp(hash21(a),hash21(a+float2(1,0)),u.x),
                    lerp(hash21(a+float2(0,1)),hash21(a+1),u.x),u.y);
            }
            half4 Frag(Varyings i):SV_Target
            {
                float2 p=i.uv*float2(200,400)-float2(100,28);
                bool mapped=_Layout>.5;
                bool course=_Layout>2.5;
                if(mapped) p=i.world.xz*(course?1.09361:1);
                bool overhead=unity_OrthoParams.w>.5;
                if (course && _ArcScale.x>0)
                    i.cuts=(SAMPLE_TEXTURE2D(_ArcCuts,sampler_ArcCuts,i.world.xz*_ArcScale.xy)*255-128)/32;
                // The explorer can climb from the putting surface to the full
                // survey. Fade detail as its wavelength falls below one pixel.
                bool explorer=_ArcHeight>0;
                bool practiceView=mapped && !course && !overhead && !explorer;
                float footprint=length(fwidth(p));
                float fine=explorer ? 1-smoothstep(.009,.034,footprint) : 1;
                float medium=explorer ? 1-smoothstep(.27,.82,footprint) : 1;
                float grain=(field(p*34)-.5)*fine;
                float rawTufts=field(p*1.3)-.5;
                float tufts=rawTufts*medium;
                float wash=field(p*.13)-.5;
                float green=1e5, sand=1e5;
                float2 local=0, delta=0;
                // Headland defines contours analytically. Other courses carry
                // distances to real map boundaries in mesh UV channel 3.
                if(mapped)
                {
                    green=1+i.cuts.x*.1;
                    sand=1+i.cuts.y*.22;
                    local=frac(p*.031)-.5;
                    delta=(i.world.xz-_Pin.xy)*(course?1.09361:1);
                }
                else
                {
                    for(int j=0;j<5;j++)
                    {
                        float2 relative=p-_Green[j].xy;
                        float2 q=relative/_Green[j].z;
                        float bend=.14*sin(3*q.y+_Green[j].x)*q.y;
                        float contour=length((q+float2(bend,0))*sqrt(float2(.88,1.14)))+
                            .105*sin(4*q.x+2*q.y+_Green[j].x)*sin(3*q.y-1.7*q.x);
                        if(contour<green)
                        {
                            green=contour;
                            local=q;
                            delta=relative;
                        }
                    }
                    for(int k=0;k<7;k++)
                    {
                        float2 q=(p-_Sand[k].xy)/_Sand[k].zw;
                        float lip=.11*sin(q.x*5+q.y*3)+.07*sin(q.y*6-2*q.x)+.05*cos(7*q.x-4*q.y);
                        sand=min(sand,length(q)-lip);
                    }
                }
                float3 lawn=SAMPLE_TEXTURE2D(_Grass,sampler_Grass,saturate(.5+local*.44)).rgb;
                float2 patch=abs(frac(p*.037+wash*.15)*2-1);
                float3 detail=SAMPLE_TEXTURE2D(_Grass,sampler_Grass,.29+patch*.42).rgb;
                float dist=distance(i.world,_WorldSpaceCameraPos);
                // The close grass pattern contributes nothing beyond 13 scene
                // units. Gradients must be evaluated before the distance branch.
                float2 grassUV=.31+.38*abs(frac(p*.116+rawTufts*.012+.24)*2-1);
                float2 grassX=ddx(grassUV), grassY=ddy(grassUV);
                float grassDetail=0;
                UNITY_BRANCH if(dist<13 && !overhead)
                {
                    float blade=SAMPLE_TEXTURE2D_GRAD(_Grass,sampler_Grass,grassUV,grassX,grassY).g;
                    grassDetail=(blade-.52)*.28*(1-smoothstep(3,13,dist));
                }
                Light sun=GetMainLight(TransformWorldToShadowCoord(i.world));
                float farShade=smoothstep(.12,.63,i.cover.x+.18*tufts)*.75;
                float shadow=lerp(sun.shadowAttenuation,1-farShade,GetMainLightShadowFade(i.world));
                if(explorer)
                {
                    // The real-time shadow atlas hands off to the baked canopy
                    // field. Let a little diffuse sky through both at midday.
                    shadow=lerp(.16,1,shadow);
                    farShade*=.8;
                }
                float3 normal=normalize(i.normal);
                float edge=abs(p.x+sin(p.y*.059)*6)-lerp(2.9,38,smoothstep(1,100,p.y));
                float2 detailUV=p*.29;
                float3 dry=SAMPLE_TEXTURE2D(_Rough,sampler_Rough,detailUV).rgb;
                float3 rough=lerp(float3(.33,.43,.168),float3(.61,.546,.27),smoothstep(-.33,.34,wash));
                // Copper seed heads break up dry banks without tinting the shorter playing surfaces.
                float copper=smoothstep(.78,1.08,rough.r/max(.01,rough.g));
                rough+=_LinksWarmth*copper*float3(.061,-.028,-.032)*(.59+.78*wash);
                rough*=.52+1.45*dry.g;
                float3 fair=float3(.274,.453,.213)+float3(.054,.037,.008)*wash;
                float mowing=tanh(2.6*sin((p.x-.19*p.y+3*sin(p.y*.05))*.68));
                float tee=1-smoothstep(2.38,2.58,length(p*float2(.87,.66)));
                float verge=0, deep=0, meadow=0;
                float fringe=smoothstep(-.45,.85,edge+wash*4+tufts*.73);
                if(mapped)
                {
                    float2 rel=i.world.xz-_Tee.xy;
                    float2 onTee=float2(dot(rel,float2(_Tee.w,-_Tee.z)),dot(rel,_Tee.zw));
                    float width=2.42+.33*max(onTee.y,0);
                    float margin=abs(onTee.x)-width;
                    float approach=smoothstep(11,28,onTee.y);
                    float apron=lerp(margin,i.cuts.z,approach);
                    // Keep the surveyed course cuts all the way to the tee.
                    if(onTee.y < -4 || (course && explorer)) apron=i.cuts.z;
                    tee=1-smoothstep(2.38,2.64,length(onTee*float2(.87,.66)));
                    if(course) tee=max(tee,1-smoothstep(-.32,.23,i.cuts.w));
                    // A maintained band follows the fairway, including the flared
                    // tee apron. A green in the rough gets its own shoulder.
                    float transition=clamp(.85*footprint,.07,.36);
                    float boundary=apron+.14*tufts+.04*grain;
                    fringe=smoothstep(-transition,transition,boundary)*(1-tee);
                    float outer=min(boundary-1.65,i.cuts.x-2.8);
                    verge=smoothstep(-.18-transition,.18+transition,outer+.25*wash);
                    // Baked horizontal distance extends beyond the signed contour
                    // channel. Keep a feathered change into the uncut meadow.
                    float outside=max(i.cover.z,apron);
                    deep=smoothstep(5.25,6.75,outside+1.2*wash+.35*tufts);
                    meadow=smoothstep(11,15,outside+5.5*wash+1.7*tufts);
                    fringe*=smoothstep(1.1,1.45,i.cuts.x);
                    mowing=tanh(2.6*sin((onTee.x-.23*onTee.y+2*sin(onTee.y*.043))*.68));
                }
                if(explorer)
                {
                    // Long, alternating mower passes stay fixed to the land
                    // when another pin is selected. Match the angle of the cut
                    // to the practice lane, and cross-mow the coastal fairways.
                    float lane=course ? dot(p,float2(.80,.60)) : p.x-.13*p.y;
                    float swath=lane*.86+.27*sin(p.y*.058);
                    float lay=tanh(3.6*sin(swath));
                    float crossLay=tanh(2.7*sin(dot(p,float2(-.52,.77))));
                    mowing=(lay*.77+crossLay*(course?.48:.20))*(1-smoothstep(1.0,4.5,footprint));
                    // Cooler irrigated grass in the course explorer.
                    float moisture=field(p*.032+wash*.08);
                    fair=float3(.304,.489,.291)+float3(.044,.048,.026)*(moisture-.5)
                        +float3(.037,.027,.003)*wash;
                }
                if(mapped)
                {
                    // Short, cool rye on the outer pass, then thicker blue-green
                    // rough, darker tangled grass and finally dry seed heads.
                    float variation=wash+.34*tufts;
                    float3 second=float3(.228,.401,.205)+variation*float3(.045,.036,.012);
                    float3 thick=lerp(float3(.201,.339,.149),float3(.148,.267,.137),deep);
                    thick+=float3(.085,.064,.024)*variation;
                    thick*=1+(.48+.50*deep)*(dry.g-.32);
                    float3 straw=lerp(float3(.308,.366,.184),float3(.565,.498,.291),
                                      smoothstep(-.4,.35,variation));
                    straw+=_LinksWarmth*float3(.038,-.020,-.026);
                    straw*=.70+.89*dry.g;
                    rough=lerp(second,lerp(thick,straw,meadow),verge);
                }
                float3 base=lerp(fair,rough,fringe);
                // Fine variations in moisture break up the broad stripes toward the landing area.
                float rawMottling=field(p*float2(1.32,.85)+float2(.44,.36)*wash)-.5;
                float mottling=rawMottling*medium;
                float dryEdge=fringe*smoothstep(.02,.39,mottling+.28*wash+.10*tufts);
                base+=float3(.048,.021,-.014)*dryEdge*(mapped?verge:1);
                float turfGrain=practiceView ? grain*(1-smoothstep(.012,.036,footprint)) : grain;
                base*=1+.117*mottling+.041*turfGrain;
                base=lerp(base,explorer ? float3(.305,.501,.296) : float3(.283,.476,.219),tee);
                // Rise above the practice fairway into quieter mowing bands.
                // Leave the approach at its full contrast as the camera descends.
                float flight=practiceView ? smoothstep(9,20,_WorldSpaceCameraPos.y-i.world.y) : 0;
                float cut=lerp(.084*(1-.25*flight)*mowing,.033*cos(p.x*4+p.y*1.7)*medium,tee)*(1-fringe);
                float thatch=field(p*float2(75,139)+tufts)-.5;
                float wear=field(p*float2(10,5)+thatch*.27);
                // Filter the grass by its projected size. Keep the tee wear and
                // the independent grain used for the bunker lip intact.
                if(practiceView)
                    thatch*=1-smoothstep(.006,.021,footprint);
                if(explorer || practiceView)
                {
                    thatch*=fine;
                    wear=lerp(wear,.5,smoothstep(.035,.13,footprint));
                }
                base+=(.065*thatch+.074*(wear-.5))*(1-smoothstep(4,14,dist));
                base=lerp(base,float3(.48,.351,.167),smoothstep(.877,.978,wear)*tee*.84);
                float contrast=1+(detail.g-.5)*.27+grassDetail+.17*wash+.085*tufts+cut+.066*(field(.56*p)-.5);
                float3 grassColor=base*contrast+.123*(dry.g-.32)+.065*turfGrain*(1-smoothstep(4,15,dist));
                // Use ryegrass's own 8x filtering at the shallow angle of the landing camera.
                float2 cutUV=p+float2(field(.73*p),field(.67*p+23))*.32;
                float3 shortCut=SAMPLE_TEXTURE2D(_FairwayCut,sampler_FairwayCut,cutUV).rgb;
                float3 longCut=SAMPLE_TEXTURE2D(_RoughCut,sampler_Rough,cutUV).rgb;
                float close=1-smoothstep(5,38,dist);
                float3 bladeColor=lerp(shortCut-float3(.33,.45,.19),longCut-float3(.36,.40,.18),fringe);
                grassColor+=bladeColor*(.20+.59*close);
                // Keep the weave fixed in yards. The camera and ball affect only
                // contrast, so the same clumps stay in place throughout the roll.
                float yardsPerUnit=course?1.09361:1;
                float focus=1-smoothstep(16,44,dist*yardsPerUnit);
                if(mapped && !explorer && _GolfBall.w>0)
                {
                    float toBall=distance(i.world,_GolfBall.xyz)*yardsPerUnit;
                    focus=lerp(focus,1,.45*(1-smoothstep(0,18,toBall)));
                }
                // A second, oblique scale carries small patches of grass past
                // the distance at which individual blades disappear into a mip.
                float visible=focus*(1-smoothstep(.075,.205,footprint));
                // Take gradients before branching. Keep the fwidth-based fade out of the UVs.
                float2 napUV=float2(.158*p.x+.074*p.y,.14*p.y-.065*p.x)+.045*float2(rawTufts,rawMottling);
                float2 napX=ddx(napUV), napY=ddy(napUV);
                UNITY_BRANCH if(!overhead && visible>0)
                {
                    float nap=SAMPLE_TEXTURE2D_GRAD(_FairwayCut,sampler_FairwayCut,napUV,napX,napY).g;
                    // Mean green channel of the ryegrass tile in each color space.
                    #if defined(UNITY_COLORSPACE_GAMMA)
                        const float ryeMean=.482;
                    #else
                        const float ryeMean=.208;
                    #endif
                    float clump=field(p*float2(6.4,4.7)+float2(wash,tufts)*.74)-.5;
                    float fibre=(shortCut.g-ryeMean)*(1-smoothstep(.018,.055,footprint));
                    grassColor*=1+visible*(1.13*(nap-ryeMean)+.135*clump+.44*fibre);
                }
                // A narrow band of longer, lighter leaves around the tee.
                float edgeCut=4*tee*(1-tee);
                grassColor*=1+.09*edgeCut-.052*tee+.064*thatch*close;
                float skyShade=field(.023*p+float2(.8,_Time.y*.013));
                grassColor*=1-.11*smoothstep(.52,.86,skyShade);
                // A fine step at the edge of the cut and two mowing directions on short turf.
                float border=4*fringe*(1-fringe);
                float crossCut=sin(dot(p,float2(.27,.52))+.62*wash);
                grassColor*=1-.105*border+.031*crossCut*(1-fringe)+.04*tee;
                if(mapped)
                {
                    // Break the lay across each cut. The second pass follows the
                    // boundary while crossed clumps blend into the deeper grass.
                    float second=fringe*(1-verge);
                    float longGrass=fringe*verge;
                    float lay=sin(5.1*i.cuts.z+tufts*.35);
                    grassColor*=1+second*(.037*lay+.024*tufts)*medium;
                    grassColor*=1+longGrass*(.12+.13*deep)*mottling;
                    grassColor*=1+longGrass*(.15*tufts+.10*grain*close);
                }
                float3 col=grassColor;
                float brush=(field(p*float2(124,54))-.5)*fine;
                if(mapped) brush*=1-smoothstep(.005,.015,footprint);
                lawn=lerp(float3(.441,.609,.284),lawn,.28);
                float blades=1-smoothstep(12,52,dist);
                float2 mowOrigin=explorer ? p : delta;
                lawn+=float3(.014,.012,.04)+(.065*grain+.055*brush)*blades+.066*wash+.017*medium*sin(mowOrigin.x*1.51+mowOrigin.y*.42);
                lawn+=(.23+.30*close)*(SAMPLE_TEXTURE2D(_GreenCut,sampler_Rough,cutUV).rgb-float3(.46,.59,.28));
                if(explorer)
                {
                    // Alternating light on short bentgrass, with fixed direction
                    // throughout target changes and less yellow in direct sun.
                    lawn=lawn*float3(.95,.985,1.19)+float3(.004,.006,.022);
                    lawn*=1+.025*medium*tanh(2.7*sin(dot(p,float2(-1.09,1.44))));
                }
                float rim=1-smoothstep(.994,1.012,green+.017*wash);
                float collar=1-smoothstep(1.065,1.084,green+.025*wash);
                if(mapped)
                {
                    // A 1.3-unit surround falls between the fine bentgrass and
                    // fairway. Both outer lines track the same authored contour.
                    float distanceToGreen=i.cuts.x+.06*tufts;
                    float blend=clamp(.72*footprint,.038,.26);
                    rim=1-smoothstep(-blend,blend,distanceToGreen);
                    collar=1-smoothstep(1.30-blend,1.30+blend,distanceToGreen);
                    float collarLay=sin(4.8*distanceToGreen+.11*tufts);
                    float3 surround=lerp(grassColor,lawn*float3(.72,.81,.83),.58);
                    surround*=1+.046*collarLay*medium+.046*tufts+.08*turfGrain;
                    col=lerp(col,surround,collar);
                    // Softer green, a fine diagonal double cut and a narrow lip.
                    float lay=tanh(2.3*sin(dot(p,float2(1.16,-.83))));
                    // A fine crossed grain stays anchored on the green, even
                    // where a single sample would turn short stems into dots.
                    float grainLay=close*(.13*brush+.064*thatch+.046*turfGrain);
                    lawn*=float3(.929,1.005,1.10)*(1+.054*lay*medium+.045*tufts+grainLay);
                    col*=1-.064*(4*collar*(1-collar));
                }
                else
                {
                    col=lerp(col,lawn*float3(.68,.79,.74),collar);
                    col*=1-.09*(1-smoothstep(1.07,1.10,green+.025*wash));
                    float ring=smoothstep(1.01,1.03,green)*(1-smoothstep(1.045,1.065,green));
                    col*=1+.12*ring;
                }
                lawn*=1+.029*medium*tanh(2.3*sin(mowOrigin.x*.84+mowOrigin.y*.46))+.025*tufts;
                col=lerp(col,lawn,rim);
                float d=sand+.035*tufts+.024*grain;
                float bed=1-smoothstep(.98,1.008,d);
                float lip=smoothstep(.94,1,d)*(1-smoothstep(1,1.055,d));
                col=lerp(col,float3(.29,.195,.095)+.12*tufts,lip);
                float3 sandTexture=SAMPLE_TEXTURE2D(_SandBed,sampler_Rough,p*.35).rgb;
                float rake=sin(118*p.x+8*sin(p.y*1.6))*(1-smoothstep(8,26,dist));
                float3 bunker=float3(.91,.844,.699)*(.66+.52*sandTexture.g+.087*grain+.022*rake);
                bunker+=.48*(SAMPLE_TEXTURE2D(_SandCut,sampler_Rough,p).rgb-float3(.89,.824,.69));
                bunker*=1-.26*smoothstep(.79,1,d);
                float rimWear=smoothstep(.91,.99,d)*(1-smoothstep(1.0,1.04,d));
                bunker*=1-.17*rimWear;
                if(explorer)
                {
                    // Rounded wet edges stay darker than the dry raked centre.
                    // Use the signed bunker contour, without moving the boundary.
                    float damp=smoothstep(.60,1.0,d);
                    bunker*=float3(.894,.930,.985)*(1-.068*damp+.072*wash);
                    bunker+=float3(.025,.026,.017)*medium*tufts;
                }
                col=lerp(col,bunker,bed);
                // Small occlusion directly under both tee markers.
                float2 marker=p;
                if(mapped)
                {
                    float2 rel=i.world.xz-_Tee.xy;
                    marker=float2(dot(rel,float2(_Tee.w,-_Tee.z)),dot(rel,_Tee.zw));
                }
                marker+=sun.direction.xz*.061;
                marker.x=abs(marker.x)-(mapped?(course?1.78:1.6):1.94);
                marker.y-=.12;
                // Pin practice rotates the mat with every aim change. Its markers
                // use their own real-time shadows instead of a fixed contact patch.
                if (_Layout != 2) col*=1-.67*exp(-dot(marker,marker)*92);
                float2 lean=-_PinSize.x*sun.direction.xz/max(.1,sun.direction.y);
                float t=saturate(dot(delta,lean)/dot(lean,lean));
                float post=length(delta-t*lean);
                float2 flag=delta-lean;
                float flutter=(sin(flag.x*6-_Time.y*4)+1)*.023*flag.x;
                float2 drop=-lean*(_PinSize.z/_PinSize.x);
                float down=(flag.y+flutter)*sign(drop.y)/max(.001,abs(drop.y));
                float width=(flag.x-drop.x*down)/_PinSize.y;
                float shade=(1-smoothstep(.006,.014+dist*.001,post))*.38;
                shade=max(shade,.48*(1-smoothstep(.45,.55,abs(width-.5)))*
                    (1-smoothstep(.43,.57,abs(down-.5))));
                col*=1-shade;
                col*=.24+.76*smoothstep(.95,1.05,length(delta)/_PinSize.w);
                float2 s=p-_Shadow.xy;
                col*=1-.54*exp(-dot(s,s)*900)*_Shadow.z;
                if(mapped)
                {
                    float3 contact=i.world-_GolfBall.xyz;
                    float radius2=max(.0001,_GolfBall.w*_GolfBall.w);
                    float touch=1-smoothstep(1.1,2.1,abs(contact.y)/max(.001,_GolfBall.w));
                    col*=1-.54*touch*exp(-1.58*dot(contact.xz,contact.xz)/radius2);
                    contact.xz+=sun.direction.xz*_GolfBall.w;
                    col*=1-.74*exp(-dot(contact,contact)*.94/radius2);
                }
                if(!overhead)
                {
                    float2 relief=SAMPLE_TEXTURE2D(_RoughNormal,sampler_Rough,detailUV).xy*2-1;
                    float2 rakeNormal=SAMPLE_TEXTURE2D(_SandNormal,sampler_Rough,p*.35).xy*2-1;
                    float roughness=mapped ? lerp(.36,.84,verge) : .78;
                    relief=lerp(relief*lerp(.17,roughness,fringe)*(1-.8*rim),rakeNormal*.69,bed);
                    normal=normalize(normal+float3(relief.x,0,relief.y));
                    // Bounce a little sky light into broad practice-green shade.
                    // Leave the flag, cup and sand contact marks dark.
                    float fill=0;
                    if(practiceView)
                    {
                        float putting=1-smoothstep(1,1.19,green);
                        float contact=smoothstep(.07,.24,length(delta))*(1-saturate(shade*3));
                        fill=putting*contact*(1-bed)*(1-lip);
                        shadow=lerp(shadow,1,.16*fill);
                    }
                    float light=saturate(dot(normal,sun.direction))*shadow;
                    float3 daylight=float3(.46,.54,.64)+light*float3(.98,.85,.60);
                    // A lower amber key and cool, deep fill keep the mown stripes legible.
                    float3 afternoon=float3(.405,.475,.505)+light*float3(1.30,.915,.585);
                    daylight=lerp(daylight,afternoon,_LinksWarmth);
                    float rock=1-smoothstep(-21,-17,i.world.y);
                    if(mapped)
                    {
                        float water=course?1:(_Layout>1.5?-13:-9);
                        rock=max(1-smoothstep(water+.34,water+1.35,i.world.y+.24*tufts),
                                 smoothstep(.077,.22,1-i.normal.y+.07*wash));
                        rock*=1-bed;
                        daylight=lerp(daylight,float3(.49,.49,.66)+light*float3(1.26,.83,.44),_Dusk);
                    }
                    float3 cliff=SAMPLE_TEXTURE2D(_Cliff,sampler_Rough,float2(i.world.x*.28+p.y*.19,i.world.y*.24)).rgb;
                    col=lerp(col,cliff*1.6,rock);
                    if(course) col*=1-.054*smoothstep(2,4,i.cuts.z)*fringe;
                    float3 turf=lerp(float3(.883,.948,.935),float3(.838,.94,.966),rim);
                    float3 mineral=lerp(float3(1.07,.97,.86),float3(.978,.967,.965),bed);
                    col*=lerp(1,lerp(turf,mineral,max(bed,rock)),_LinksWarmth);
                    if(explorer)
                    {
                        // Less amber direct light and cooler reflected skylight
                        // around the cliffs, without changing the sun direction.
                        daylight=lerp(daylight,float3(.46,.52,.59)+light*float3(.98,.91,.76),.72);
                        float stone=dot(col,float3(.29,.57,.14));
                        col=lerp(col,stone*float3(1.03,1.0,.97),rock*.46);
                    }
                    float canopy=explorer ? .32 : .42-.10*fill;
                    col*=daylight*(1-canopy*i.cover.y);
                    // Roll the brightest sand grains into white.
                    float3 peak=max(col-.84,0);
                    col=min(col,.84)+peak/(1+peak*6.25);
                    // Keep the far targets distinct through the sea air.
                    float3 haze=lerp(float3(.61,.78,.90),float3(.96,.68,.49),_Dusk);
                    haze+=_LinksWarmth*float3(.12,-.035,-.184);
                    if(explorer) haze=float3(.686,.784,.832);
                    float air=dist/(1+.003*_ArcHeight);
                    col=lerp(col,haze,1-exp(-air*(.00089-.00019*_LinksWarmth)));
                    // Soften repeating turf beyond the tree line of the extended Web range.
                    if (_ArcRange > .5)
                    {
                        float beyond=max(abs(i.world.x)-82, max(i.world.z-310,-i.world.z-22));
                        float3 coast=lerp(float3(.32,.42,.29),float3(.60,.71,.74),smoothstep(130,580,dist));
                        col=lerp(col,coast,smoothstep(0,105,beyond)*smoothstep(15,170,dist)*.96);
                    }
                }
                else
                {
                    // Read the same course mesh from above without atmospheric haze.
                    float light=.69+.61*saturate(dot(normal,sun.direction));
                    float3 mown=lerp(float3(.35,.565,.22),float3(.263,.416,.157),fringe);
                    float3 ground=mown*(1+cut*1.04+.145*wash+.098*tufts+.12*mottling);
                    ground=lerp(ground,float3(.31,.47,.16),collar);
                    ground=lerp(ground,float3(.624,.782,.33),rim);
                    if(explorer)
                    {
                        float3 overheadTurf=lerp(float3(.337,.536,.319),float3(.221,.361,.218),fringe);
                        ground=overheadTurf*(1+cut+.106*wash+.043*tufts+.09*mottling);
                        ground=lerp(ground,float3(.309,.485,.27),collar);
                        ground=lerp(ground,float3(.556,.71,.389)*(1+.05*wash),rim);
                    }
                    if(mapped)
                    {
                        float3 longCutMap=lerp(float3(.21,.36,.17),float3(.16,.29,.15),deep);
                        longCutMap=lerp(longCutMap,float3(.5,.46,.23),meadow);
                        ground=lerp(ground,longCutMap*(1+.10*wash),fringe*verge*(1-collar));
                    }
                    ground=lerp(ground,bunker*1.09,bed);
                    float stone=smoothstep(.075,.29,1-normal.y)*(1-bed);
                    ground=lerp(ground,float3(.49,.412,.31)+.16*wash,stone);
                    col=ground*light*(1-.45*farShade)*(1-.23*i.cover.y);
                }
                return float4(col,1);
            }
            ENDHLSL
        }
    }
}
