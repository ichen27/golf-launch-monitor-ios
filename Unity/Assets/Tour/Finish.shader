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
                if(_Kind==7)
                    p.x+=uv.x*(sin(_Time.y*1.75+p.z*.72)+.45*sin(p.x*1.6-_Time.y*3.1));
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
                float3 mist=float3(.56,.73,.86);
                if(_Kind==0)
                {
                    // Only the distant mountains and sky, sampled by direction across the horizon.
                    ray=normalize(ray);
                    float yaw=atan2(ray.x,ray.z);
                    float2 uv=float2(.651+asin(sin(yaw*1.44))*.204, .656+ray.y*1.59);
                    uv.x+=.008*sin(.09*_Time.y)*smoothstep(.73,.9,uv.y);
                    float3 sky=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv).rgb;
                    sky=lerp(sky,float3(.33,.645,.915),smoothstep(.89,1.07,uv.y));
                    sky=lerp(float3(.28,.52,.70),sky,smoothstep(.632,.658,uv.y));
                    // Deepen clear sky while keeping cloud highlights neutral.
                    float clear=smoothstep(.04,.35,sky.b-sky.r)*smoothstep(.69,.79,uv.y);
                    sky=lerp(sky,sky*float3(.72,.98,1.04),clear);
                    sky=lerp(sky,float3(.115,.36,.72),smoothstep(.22,.72,ray.y));
                    return float4(lerp(sky,mist,.14*(1-smoothstep(.64,.74,uv.y))),1);
                }
                if(_Kind==6)
                {
                    float2 p=i.world.xz;
                    float2 drift=float2(_Time.y*.47,_Time.y*.18);
                    float swell=noise2(p*.12+drift*.3);
                    float ripple=noise2(p*float2(.42,1.5)+swell*2+drift);
                    float wave=ripple*.65+noise2(p*float2(1.5,5)+drift*2)*.35;
                    float3 sea=lerp(float3(.025,.24,.45),float3(.085,.52,.69),swell);
                    float shore=5+46*smoothstep(10,100,p.y)+3*sin(.089*p.y)+2*sin(.22*p.y);
                    float edge=max(p.x-shore,p.y-326+7*sin(p.x*.14));
                    // Turquoise shallows give way to deeper blue offshore.
                    float shallow=1-smoothstep(6,75,edge+12*swell);
                    sea+=float3(.015,.22,.095)*shallow;
                    sea+=.18*(wave-.5)+smoothstep(.68,.94,wave)*.43;
                    float foam=1-smoothstep(6,15,edge+sin(_Time.y*1.28+p.y*.48)*2);
                    sea=lerp(sea,float3(.81,.88,.87),foam*smoothstep(.36,.75,wave)*.87);
                    return float4(lerp(sea,float3(.30,.54,.73),smoothstep(110,950,distanceToEye)*.86),1);
                }
                if(_Kind==7)
                {
                    float3 col=i.color.rgb;
                    float detail=noise2(i.world.xy*8+i.world.z)+.55*noise2(i.world.xy*29+i.world.z*1.15);
                    if(i.uv.x>.025 && i.uv.x<.063) clip(detail-.36);
                    col*=(.79+.275*detail)*float3(1.15,1.11,1.03);
                    return float4(lerp(col,mist,1-exp(-distanceToEye*.0012)),1);
                }
                if(_Kind==8)
                {
                    float3 n=normalize(i.norm);
                    float3 l=normalize(float3(-.61,.74,-.36));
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
                    float l=saturate(dot(n,normalize(float3(-.74,.72,-.38)))*.88+.32+dim*.5);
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
