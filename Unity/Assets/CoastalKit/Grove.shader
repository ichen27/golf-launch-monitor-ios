Shader "SwingScope/TourGrove"
{
    Properties
    {
        _MainTex("Surface",2D)="white"{}
        _RockNormal("Rock normals",2D)="bump"{}
        _Kind("Material",Float)=0
    }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="AlphaTest" }
        Cull Off
        HLSLINCLUDE
        #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"
        TEXTURE2D(_MainTex); SAMPLER(sampler_MainTex);
        TEXTURE2D(_RockNormal);
        float _Kind, _LinksWarmth;
        struct Varyings {
            float4 pos:SV_POSITION;
            float3 world:TEXCOORD0;
            float3 normal:TEXCOORD1;
            float2 uv:TEXCOORD2;
            half3 color:COLOR;
        };
        Varyings Vert(float4 p:POSITION,float2 uv:TEXCOORD0,float3 normal:NORMAL,float4 color:COLOR)
        {
            Varyings o;
            float wind=sin(p.z*1.4+_Time.y*1.5)+.46*sin(p.x*2.47-_Time.y*2.65);
            if (_Kind==1 || _Kind==3) p.x+=wind*uv.y*(_Kind==1?.052:.013);
            o.world=TransformObjectToWorld(p.xyz);
            if(_Kind==5)
            {
                float phase=dot(o.world.xz,float2(.68,.35))+_Time.y*1.36;
                float breeze=sin(phase)+.38*sin(phase*2.47+p.y*1.3);
                o.world.xz+=float2(.072,.025)*breeze*uv.y*uv.y;
            }
            o.pos=TransformWorldToHClip(o.world);
            o.normal=TransformObjectToWorldNormal(normal);
            o.uv=uv;
            o.color=color.rgb;
            return o;
        }
        half Spray(float2 uv)
        {
            half mask=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv).a;
            clip(mask-.28);
            return mask;
        }
        half3 Sprig(float2 uv)
        {
            half4 sampleLeaf=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv);
            clip(sampleLeaf.a-.36);
            return sampleLeaf.rgb;
        }
        ENDHLSL
        Pass
        {
            Tags {"LightMode"="UniversalForward"}
            HLSLPROGRAM
            #pragma target 3.0
            #pragma vertex Vert
            #pragma fragment Frag
            #pragma multi_compile _ _MAIN_LIGHT_SHADOWS _MAIN_LIGHT_SHADOWS_CASCADE
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Lighting.hlsl"
            float _ArcHeight;
            half4 Frag(Varyings i):SV_Target
            {
                half3 c=i.color;
                float3 n=normalize(i.normal);
                float3 p=i.world;
                float d=distance(p,_WorldSpaceCameraPos);
                Light sun=GetMainLight(TransformWorldToShadowCoord(p));
                half diffuse=saturate(dot(n,sun.direction));
                half shade=lerp(sun.shadowAttenuation,1,GetMainLightShadowFade(p));
                half3 haze=lerp(half3(.59,.72,.85),half3(.68,.66,.55),_LinksWarmth);
                float mist=1-exp(-d*(.00155-.00048*_LinksWarmth)/(1+.003*_ArcHeight));
                if(_ArcHeight>0)
                {
                    // Keep terrain and trees in the same marine air, including
                    // when the camera looks straight down at the full course.
                    haze=half3(.686,.784,.832);
                    mist=unity_OrthoParams.w>.5 ? 0 :
                        1-exp(-d*.00070/(1+.003*_ArcHeight));
                    shade=lerp(.16,1,shade);
                }
                if(_Kind==0)
                    c*=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,i.uv).rgb*1.42;
                else if(_Kind==1)
                {
                    c*=.6+.63*Spray(i.uv);
                    diffuse=.44+.52*abs(dot(n,sun.direction));
                    shade=.28+.72*shade;
                }
                else if(_Kind==5)
                {
                    half3 leaf=Sprig(i.uv);
                    half3 warm=lerp(half3(.84,.98,1.08),half3(1.19,1.05,.77),leaf.g);
                    half3 sunlit=c*warm*(.61+.83*leaf.r);
                    half back=pow(saturate(dot(normalize(p-_WorldSpaceCameraPos),sun.direction)),4);
                    half wrapped=saturate(.43+.64*dot(n,sun.direction));
                    half3 light=half3(.46,.57,.69)+half3(.81,.76,.52)*wrapped*(.26+.74*shade);
                    c=sunlit*(light+back*shade*half3(.45,.39,.12));
                    c=lerp(c,half3(.27,.22,.135)*light,leaf.b);
                    // Only sun-facing sprigs pick up the gold, leaving cool greens in the canopy.
                    half3 tint=lerp(half3(.91,.86,.77),half3(1.32,.98,.67),wrapped*shade);
                    c*=lerp(1,tint,_LinksWarmth*(_ArcHeight>0?.48:1));
                    if(_ArcHeight>0)
                        c=lerp(c,half3(.165,.278,.199),.145);
                    return half4(lerp(c,haze,mist),1);
                }
                else if(_Kind==2)
                {
                    float2 uv=float2(p.x+p.z*.36,p.y+.58*p.z)*.36;
                    float3 relief=SAMPLE_TEXTURE2D(_RockNormal,sampler_MainTex,uv).rgb*2-1;
                    n=normalize(n+float3(relief.x,relief.y,0)*.72);
                    diffuse=saturate(dot(n,sun.direction));
                    c*=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv).rgb*float3(1.92,1.87,1.81);
                    c*=lerp(.46,1,smoothstep(-22,-20.6,p.y));
                }
                else if (_Kind==4)
                    {
                    float2 uv=p.xz*.024+p.y*.018;
                    float detail=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv).r;
                    float slope=saturate(dot(n,sun.direction));
                    c*=float3(.74,.86,.99)*(.42+.78*slope+detail);
                    return half4(lerp(c,float3(.49,.68,.85),smoothstep(90,1120,d)*.58+.21),1);
                }
                else diffuse=.79;
                c*=float3(.46,.52,.60)+float3(.76,.69,.53)*diffuse*shade;
                half3 tint=half3(1.13,.88,.69);
                if(_Kind==0) tint=half3(1.46,1.03,.73); // Bark
                if(_Kind==2) tint=half3(1.15,.96,.83); // Stone
                if(_Kind==3)
                {
                    half dry=smoothstep(.84,1.12,i.color.r/max(.01,i.color.g));
                    // Clusters of russet tips among pale, sun-bleached stems.
                    half cluster=smoothstep(-.55,.65,sin(.86*p.x+.37*p.z)+.57*sin(2.43*p.z-1.75*p.x));
                    half3 straw=lerp(half3(1.06,.94,.80),half3(1.18,.71,.56),cluster);
                    tint=lerp(half3(1.015,.915,.81),straw,dry);
                }
                c*=lerp(1,tint,_LinksWarmth*(_ArcHeight>0?.5:1));
                if(_ArcHeight>0)
                {
                    half value=dot(c,half3(.29,.57,.14));
                    if(_Kind==2) c=lerp(c,value*half3(1.04,1.0,.96),.48);
                    if(_Kind==1) c=lerp(c,half3(.154,.267,.201),.18);
                    if(_Kind==3) c=lerp(c,value*half3(1.03,1.04,.91),.19);
                }
                return half4(lerp(c,haze,mist),1);
            }
            ENDHLSL
        }
        Pass
        {
            Tags {"LightMode"="ShadowCaster"}
            ColorMask 0
            Offset 1, 1
            HLSLPROGRAM
            #pragma target 3.0
            #pragma vertex Vert
            #pragma fragment Cast
            half4 Cast(Varyings i):SV_Target
            {
                if(_Kind==1) Spray(i.uv);
                if(_Kind==5) Sprig(i.uv);
                return 0;
            }
            ENDHLSL
        }
    }
}
