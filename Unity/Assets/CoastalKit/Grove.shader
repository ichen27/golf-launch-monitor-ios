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
        float _Kind;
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
            half4 Frag(Varyings i):SV_Target
            {
                half3 c=i.color;
                float3 n=normalize(i.normal);
                float3 p=i.world;
                float d=distance(p,_WorldSpaceCameraPos);
                Light sun=GetMainLight(TransformWorldToShadowCoord(p));
                half diffuse=saturate(dot(n,sun.direction));
                half shade=lerp(sun.shadowAttenuation,1,GetMainLightShadowFade(p));
                if(_Kind==0)
                    c*=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,i.uv).rgb*1.42;
                else if(_Kind==1)
                {
                    c*=.6+.63*Spray(i.uv);
                    diffuse=.44+.52*abs(dot(n,sun.direction));
                    shade=.28+.72*shade;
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
                return half4(lerp(c,float3(.59,.72,.85),1-exp(-d*.00155)),1);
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
                return 0;
            }
            ENDHLSL
        }
    }
}
