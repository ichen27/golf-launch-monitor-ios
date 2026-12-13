Shader "SwingScope/TourFinish"
{
    Properties { _Depth("Depth",Float)=0  _MainTex("Landscape",2D)="white"{} _Kind("Part",Float)=0 _Tint("Tint",Color)=(1,1,1,1) }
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
            float _Kind;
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
                    return float4(lerp(float3(.69,.8,.87),sky,smoothstep(-.01,.068,ray.y)),1);
                }
                if(_Kind==6)
                {
                    float2 p=i.world.xz;
                    float2 drift=float2(_Time.y*.4,_Time.y*.17);
                    float swell=noise2(p*.095+drift*.38);
                    float ripple=noise2(p*float2(.29,1.06)+swell*2+drift);
                    float wave=ripple*.65+noise2(p*float2(1.1,4.5)+drift*2)*.35;
                    float shore=5+46*smoothstep(10,100,p.y)+3*sin(.089*p.y)+2*sin(.22*p.y);
                    float edge=max(p.x-shore,p.y-326+7*sin(p.x*.14));
                    float shallow=1-smoothstep(4,54,edge+18*swell);
                    float3 sea=lerp(float3(.027,.235,.384),float3(.043,.526,.554),shallow);
                    float fresnel=pow(1-saturate(-normalize(ray).y),4);
                    sea=lerp(sea,float3(.35,.58,.77),fresnel*.73);
                    sea+=(.25*(wave-.5)+.11*(swell-.5)+smoothstep(.7,.94,wave)*.52)*(1-smoothstep(180,500,distanceToEye));
                    float breaker=sin(edge*1.03+_Time.y*1.66+4*swell+p.y*.21);
                    float foam=(1-smoothstep(7,24,edge+4*breaker))*smoothstep(.38,.81,wave+.22*breaker);
                    sea=lerp(sea,float3(.88,.94,.96),foam);
                    return float4(lerp(sea,float3(.69,.8,.87),smoothstep(290,1880,distanceToEye)),1);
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
                    float2 p=i.uv*float2(32,17);
                    p.x+=.5*fmod(floor(p.y),2.);
                    float2 hole=frac(p)-.5;
                    float dim=(1-smoothstep(.23,.43,length(hole)))*hole.y;
                    float l=saturate(dot(n,_MainLightPosition.xyz)*.88+.32+dim*.5);
                    float3 c=lerp(float3(.45,.52,.62),float3(1,.993,.941),l);
                    return float4(c,1);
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
