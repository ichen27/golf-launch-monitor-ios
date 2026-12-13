Shader "SwingScope/PebbleSea"
{
    Properties { _MainTex("Course", 2D) = "white" {} }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Geometry" }
        Cull Back
        Pass
        {
            HLSLPROGRAM
            #pragma target 3.0
            #pragma vertex Vert
            #pragma fragment Frag
            #include "CoastalLight.hlsl"
            TEXTURE2D(_MainTex);
            SAMPLER(sampler_MainTex);
            struct Varyings
            {
                float4 position : SV_POSITION;
                float3 world : TEXCOORD0;
                float3 normal : TEXCOORD1;
                float depth : TEXCOORD2;
            };
            Varyings Vert(float4 p : POSITION, float3 normal : NORMAL, float2 uv : TEXCOORD0)
            {
                Varyings o;
                o.position=TransformObjectToHClip(p.xyz);
                o.world=TransformObjectToWorld(p.xyz);
                o.normal=normal*float3(1,1,-1);
                o.depth=uv.x;
                return o;
            }
            half4 Frag(Varyings i) : SV_Target
            {
                float3 wp=i.world*float3(1,1,-1);
                float3 cameraPos=_WorldSpaceCameraPos*float3(1,1,-1);
                float2 p=wp.xz;float3 v=normalize(cameraPos-wp);float d=length(wp-cameraPos);
                float2 q=p*float2(.32,1.8);float swell=fbm(p*.063+_Time.y*.13);
                q.y+=.34*sin(p.x*.79+_Time.y*.44);
                float wave=fbm(q+float2(_Time.y*.6,_Time.y*.25)+swell*3.);
                float edge=saturate(1.-i.depth*.28);
                float3 deep=lerp(float3(.027,.215,.344),float3(.043,.42,.53),swell);
                float3 base=lerp(deep,float3(.06,.615,.59),edge*.87);
                base+=float3(.45,.54,.52)*(wave-.47)*(.75+.4*edge);
                float foam=smoothstep(.58,.88,edge*.8+wave*.42+.07*sin(32.*edge+_Time.y*1.6+6.*swell));
                base=lerp(base,float3(.92,.987,.958),foam*.93);
                float shine=smoothstep(.603,.779,wave);
                float reflected=pow(max(0.,dot(normalize(-v.xz),normalize(sunVec.xz))),56.);
                base=lerp(base,base*float3(.86,.80,.85)+float3(.127,.056,.029),_Golden);
                base+=float3(.75,.82,.90)*shine*.55;
                base+=_Golden*float3(1.,.62,.24)*reflected*(.25+1.25*shine+.38*(wave-.4));
                base+=float3(.16,.18,.22)*smoothstep(48.,480.,d);
                return float4(mist(base,d),1.);
            }
            ENDHLSL
        }
    }
}
