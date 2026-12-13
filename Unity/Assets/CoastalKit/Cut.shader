Shader "SwingScope/Coastal Cut"
{
    Properties { _MainTex("Surface",2D)="white"{} _Kind("Cut",Float)=0 }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Geometry" }
        Cull Off
        Pass
        {
            HLSLPROGRAM
            #pragma vertex Vert
            #pragma fragment Frag
            #pragma multi_compile _ _MAIN_LIGHT_SHADOWS _MAIN_LIGHT_SHADOWS_CASCADE
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Lighting.hlsl"
            TEXTURE2D(_MainTex); SAMPLER(sampler_MainTex);
            float _Kind;
            struct V { float4 pos:SV_POSITION; float3 world:TEXCOORD0; float3 n:TEXCOORD1; float2 uv:TEXCOORD2; half3 color:COLOR; };
            V Vert(float4 p:POSITION,float2 uv:TEXCOORD0,float3 n:NORMAL,float4 color:COLOR)
            {
                V o;
                o.world=TransformObjectToWorld(p.xyz);
                o.pos=TransformWorldToHClip(o.world);
                o.n=TransformObjectToWorldNormal(n);
                o.uv=uv;
                o.color=color.rgb;
                return o;
            }
            half4 Frag(V i):SV_Target
            {
                half3 grass=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,i.uv).rgb;
                Light sun=GetMainLight(TransformWorldToShadowCoord(i.world));
                half amount=saturate(dot(normalize(i.n),sun.direction))*sun.shadowAttenuation;
                return half4(grass*i.color*(half3(.43,.48,.55)+amount*half3(.89,.77,.58)),1);
            }
            ENDHLSL
        }
    }
}
