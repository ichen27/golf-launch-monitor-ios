Shader "SwingScope/TourFinish"
{
    Properties { _MainTex("Landscape",2D)="white"{} _Kind("Part",Float)=0 _Tint("Tint",Color)=(1,1,1,1) }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Transparent" }
        Cull Off ZWrite Off Blend SrcAlpha OneMinusSrcAlpha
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
            struct Varyings{float4 position:SV_POSITION;float2 uv:TEXCOORD0;float3 norm:TEXCOORD1;float4 color:COLOR;};
            Varyings Vert(float4 p:POSITION,float2 uv:TEXCOORD0,float3 normal:NORMAL,float4 color:COLOR)
            {
                Varyings o;
                if(_Kind==3)
                {
                    float a=uv.x*8-_Time.y*4+unity_ObjectToWorld._m03;
                    p.y+=uv.x*.14*sin(a);
                    p.z+=.08*cos(a)*uv.x;
                }
                o.position=TransformObjectToHClip(p.xyz);
                o.norm=TransformObjectToWorldNormal(normal);
                o.uv=uv;
                o.color=color;
                return o;
            }
            half4 Frag(Varyings i,bool facing:SV_IsFrontFace):SV_Target
            {
                if(_Kind==0)
                {
                    float3 c=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,i.uv).rgb;
                    // Sparkles on the water, without moving the landscape.
                    float2 p=i.uv*float2(1672,941);
                    float glitter=sin(dot(p,float2(.36,2.01))+_Time.y*2.7)*sin(p.y*.38+_Time.y*1.8);
                    float band=smoothstep(356,515,p.y)*(1-smoothstep(610,622,p.y));
                    c+=smoothstep(.05,.13,c.b-c.r)*band*pow(max(0,glitter),8)*.29;
                    return float4(c,1);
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
