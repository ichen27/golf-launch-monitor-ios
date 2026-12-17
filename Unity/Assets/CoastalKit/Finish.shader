Shader "SwingScope/TourFinish"
{
    Properties { _Coast("Headland surf",Float)=0  _Depth("Depth",Float)=0  _MainTex("Landscape",2D)="white"{} _Kind("Part",Float)=0 _Tint("Tint",Color)=(1,1,1,1) }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Transparent" }
        Cull Off ZWrite [_Depth] Blend SrcAlpha OneMinusSrcAlpha
        Pass
        {
            HLSLPROGRAM
            #pragma target 3.0
            #pragma vertex Vert
            #pragma fragment Frag
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"
            TEXTURE2D(_MainTex);
            SAMPLER(sampler_MainTex);
            float _Kind, _Coast, _Dusk, _LinksWarmth;
            float4 _Tint;
            struct Varyings{float4 position:SV_POSITION;float2 uv:TEXCOORD0;float3 norm:TEXCOORD1;float4 color:COLOR;float3 world:TEXCOORD2;};
            Varyings Vert(float4 p:POSITION,float2 uv:TEXCOORD0,float3 normal:NORMAL,float4 color:COLOR)
            {
                Varyings o;
                if(_Kind==3)
                {
                    float a=uv.x*8-_Time.y*4+unity_ObjectToWorld._m03;
                    p.y+=uv.x*.14*sin(a);
                    p.z+=.08*cos(a)*uv.x;
                }
                o.world=TransformObjectToWorld(p.xyz);
                o.position=TransformObjectToHClip(p.xyz);
                o.norm=TransformObjectToWorldNormal(normal);
                o.uv=uv;
                o.color=color;
                return o;
            }
            float waveHash(float2 p)
            {
                float3 a=frac(p.xyx*float3(.1031,.103,.0973));
                a+=dot(a,a.yzx+33.33);
                return frac((a.x+a.y)*a.z);
            }
            float noise2(float2 p)
            {
                float2 a=floor(p),u=frac(p);
                u=u*u*(3.-2.*u);
                return lerp(lerp(waveHash(a),waveHash(a+float2(1,0)),u.x),
                    lerp(waveHash(a+float2(0,1)),waveHash(a+1),u.x),u.y);
            }
            float _ArcHeight, _ArcPractice;
            half4 Frag(Varyings i,bool facing:SV_IsFrontFace):SV_Target
            {
                float3 ray=i.world-_WorldSpaceCameraPos;
                float distanceToEye=length(ray);
                if(_Kind==0)
                {
                    ray=normalize(ray);
                    float yaw=atan2(ray.x,ray.z)*.159155;
                    float2 uv=float2(.802+yaw,.506+asin(ray.y)*.36);
                    uv.x+=.002*sin(_Time.y*.019)*smoothstep(.51,.62,uv.y);
                    float3 sky=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv).rgb;
                    sky*=float3(.81,1.03,1.14);
                    sky=lerp(sky,1,smoothstep(.6,.92,sky.r)*.44);
                    float gold=.74*_LinksWarmth*(1-smoothstep(0,.42,ray.y));
                    sky=lerp(sky,sky*float3(1.06,.975,.88)+float3(.15,.023,.0),gold);
                    float3 horizon=lerp(float3(.69,.8,.87),float3(.97,.838,.666),gold);
                    return float4(lerp(horizon,sky,smoothstep(-.01,.068+.047*_LinksWarmth,ray.y)),1);
                }
                if(_Kind==6)
                {
                    float2 p=i.world.xz;
                    float footprint=length(fwidth(p));
                    float2 drift=float2(_Time.y*.4,_Time.y*.17);
                    float swell=noise2(p*.095+drift*.38);
                    float ripple=noise2(p*float2(.29,1.06)+swell*2+drift);
                    float wave=ripple*.65+noise2(p*float2(1.1,4.5)+drift*2)*.35;
                    float shore=5+46*smoothstep(10,100,p.y)+3*sin(.089*p.y)+2*sin(.22*p.y);
                    float edge=max(p.x-shore,p.y-326+7*sin(p.x*.14));
                    // Surveyed coasts and ponds use the mesh distance to shore.
                    if(_Coast>1.5) edge=i.uv.x;
                    // Only the Web course sets _ArcHeight. Outside the mapped
                    // grid the last sea triangles extend to the horizon. Their
                    // interpolated shoreline distance must not spread foam.
                    if(_ArcHeight>0)
                    {
                        float2 grid=float2(p.x,-p.y);
                        float2 margin=min(grid,float2(2300,2200)-grid);
                        if(_ArcPractice>0)
                        {
                            grid=float2(100+p.x,340-p.y);
                            margin=min(grid,float2(200,360)-grid);
                        }
                        edge=lerp(40,edge,smoothstep(0,20,min(margin.x,margin.y)));
                        // The Range and Pins planes are at -9 and -13 yards.
                        // The Range has one enclosed pond inside the field.
                        // Its actual boundary is the intersection with terrain.
                        bool pond=_ArcPractice>0 && abs(i.world.y+9)<.01 && min(margin.x,margin.y)>0;
                        float glancing=unity_OrthoParams.w>.5 ? 0 : 1-saturate(-normalize(ray).y);
                        float reflection=glancing*glancing*glancing;
                        if(pond)
                        {
                            float shelf=1-smoothstep(1,12,edge);
                            float3 still=lerp(float3(.132,.315,.322),float3(.178,.281,.211),shelf);
                            float breeze=noise2(p*float2(.32,2.2)+swell+drift*.52)-.5;
                            still+=.042*(swell-.5)+.075*breeze*(1-smoothstep(.12,.48,footprint));
                            return float4(lerp(still,float3(.52,.641,.695),reflection),1);
                        }
                        if(unity_OrthoParams.w>.5)
                        {
                            // Use broad, slow swells at chart scale to avoid
                            // undersampling capillary ripples and whitecaps.
                            float tide=noise2(p*float2(.008,.013)+drift*.045);
                            float shallows=1-smoothstep(3,27,edge);
                            float3 blue=lerp(float3(.055,.225,.312),float3(.079,.46,.492),shallows);
                            return float4(blue+.035*(tide-.5),1);
                        }
                        // At altitude subpixel capillary waves become an even
                        // sky reflection. Only the closest ripples catch light.
                        float resolved=1-smoothstep(.035,.27,footprint);
                        float swellBand=noise2(p*float2(.026,.080)+drift*.19);
                        float softWave=lerp(swellBand,ripple,1-smoothstep(.19,.82,footprint));
                        float crest=lerp(softWave,wave,resolved);
                        float shoal=1-smoothstep(1,32,edge+7*(swell-.5));
                        float3 ocean=lerp(float3(.069,.258,.339),float3(.133,.439,.450),shoal);
                        ocean+=float3(.047,.089,.098)*(swellBand-.5)+.11*(crest-.5);
                        ocean=lerp(ocean,float3(.539,.677,.745),reflection*.85);
                        float3 halfAngle=normalize(_MainLightPosition.xyz-normalize(ray));
                        float3 waveNormal=normalize(float3(.27*(swell-.5),1,.51*(crest-.5)));
                        float specular=pow(saturate(dot(halfAngle,waveNormal)),88);
                        ocean+=specular*float3(.42,.40,.35)*(.2+.8*resolved);
                        // Keep the wash broken over shallow rock instead of
                        // outlining every triangle of the shoreline mesh.
                        float wash=sin(.79*edge+1.12*_Time.y+4.1*swell+.08*p.y);
                        float surf=(1-smoothstep(2,19,edge+5*wash+10*(swellBand-.5)))*
                            smoothstep(.33,.84,.61*crest+.39*swell+.16*wash);
                        ocean=lerp(ocean,float3(.807,.887,.873),surf*.88);
                        float air=distanceToEye/(1+.003*_ArcHeight);
                        return float4(lerp(ocean,float3(.686,.784,.832),smoothstep(170,1600,air)),1);
                    }
                    float shallow=lerp(.35+.28*swell,1-smoothstep(4,54,edge+18*swell),saturate(_Coast));
                    float3 sea=lerp(float3(.027,.235,.384),float3(.043,.526,.554),shallow);
                    float fresnel=pow(1-saturate(-normalize(ray).y),4);
                    sea=lerp(sea,float3(.35,.58,.77),fresnel*.73);
                    sea+=(.25*(wave-.5)+.11*(swell-.5)+smoothstep(.7,.94,wave)*.52)*(1-smoothstep(180,500,distanceToEye));
                    // Crosswind and short capillary waves break the highlights into flecks.
                    if(distanceToEye<110)
                    {
                        float2 q=p*float2(3.8,9.6)+drift*2.3;
                        float chop=noise2(q+float2(1.4*ripple,2*swell));
                        float grain=noise2(q*2.4+float2(chop,3*ripple)-drift*5);
                        float detail=.62*chop+.38*grain;
                        float glint=smoothstep(.66,.9,detail+.28*(wave-.5));
                        float3 n=normalize(float3(.36*(grain-.5),1,.67*(chop-.5)));
                        float3 reflection=reflect(normalize(ray),n);
                        float surface=pow(1-saturate(reflection.y),3);
                        float3 light=float3(.38,.71,.92)*surface*.34;
                        sea+=(light+.56*glint+.21*(detail-.5))*(1-smoothstep(26,110,distanceToEye));
                    }
                    float breaker=sin(edge*1.03+_Time.y*1.66+4*swell+p.y*.21);
                    float foam=(1-smoothstep(7,24,edge+4*breaker))*smoothstep(.38,.81,wave+.22*breaker);
                    sea=lerp(sea,float3(.88,.94,.96),foam*saturate(_Coast));
                    sea=lerp(sea,sea*float3(.94,.73,.75)+float3(.16,.044,.025)*fresnel,_Dusk);
                    return float4(lerp(sea,float3(.69,.8,.87),smoothstep(290,1880,distanceToEye/(1+.003*_ArcHeight))),1);
                }
                if(_Kind==8)
                {
                    float3 n=normalize(i.norm);
                    float3 l=_MainLightPosition.xyz;
                    float shine=pow(saturate(dot(n,normalize(l-normalize(ray)))),29);
                    return float4(_Tint.rgb*(.62+.46*dot(n,l))+.36*shine+.07,1);
                }
                if(_Kind==1)
                {
                    float3 n=normalize(i.norm);
                    if(!facing) discard;
                    float3 sun=_MainLightPosition.xyz;
                    float3 v=-normalize(ray);
                    float diffuse=saturate(dot(n,sun)*.87+.29);
                    float shine=pow(saturate(dot(n,normalize(sun+v))),74);
                    float3 shell=lerp(float3(.40,.48,.58),float3(.98,.965,.91),diffuse);
                    return float4(shell*i.color.rgb+.20*shine,1);
                }
                if(_Kind==2)
                {
                    float2 p=i.uv-.5;
                    return float4(.04,.065,.025,saturate(.93-3.8*dot(p,p))*.86);
                }
                if(_Kind==3) return _Tint*(.91+.085*sin(i.uv.x*8-_Time.y*4));
                if(_Kind==4) return i.color*_Tint;
                return _Tint;
            }
            ENDHLSL
        }
    }
}
