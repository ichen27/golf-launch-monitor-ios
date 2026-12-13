Shader "SwingScope/PebbleLand"
{
    Properties
    {
        _MainTex("Course", 2D) = "white" {}
        _Green("Green", 2D) = "white" {}
        _Fairway("Fairway", 2D) = "white" {}
        _Rough("Rough", 2D) = "white" {}
        _Sand("Bunker", 2D) = "white" {}
        _Practice("Practice map", Float) = 0
    }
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
            #pragma multi_compile _ _MAIN_LIGHT_SHADOWS _MAIN_LIGHT_SHADOWS_CASCADE
            #include "CoastalLight.hlsl"
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Lighting.hlsl"
            TEXTURE2D(_Green);
            TEXTURE2D(_Fairway);
            TEXTURE2D(_Rough);
            TEXTURE2D(_Sand);
            SAMPLER(sampler_Fairway);
            float _Practice;
            float4 _GolfBall;
            TEXTURE2D(_MainTex);
            SAMPLER(sampler_MainTex);
            struct Varyings
            {
                float4 position : SV_POSITION;
                float3 world : TEXCOORD0;
                float3 normal : TEXCOORD1;
                float2 uv : TEXCOORD2;
            };
            Varyings Vert(float4 p : POSITION, float3 normal : NORMAL, float2 uv : TEXCOORD0)
            {
                Varyings o;
                o.position=TransformObjectToHClip(p.xyz);
                o.world=TransformObjectToWorld(p.xyz);
                o.normal=TransformObjectToWorldNormal(normal);
                o.uv=uv;
                return o;
            }
            half4 Frag(Varyings i) : SV_Target
            {
                float3 wp=i.world;
                float2 p=wp.xz;
                float3 normal=normalize(i.normal);
                float d=distance(wp,_WorldSpaceCameraPos);
                float2 atlas=_Practice>.5?i.uv:float2(p.x/2300.,1.+p.y/2200.);
                float3 map=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,atlas).rgb;

                // The maps already encode each cut, sand, water and lettering.
                // Keep their boundaries in place and vary the fine grain in yard units.
                float2 yard=p*(_Practice>.5?1.:1.09361);
                float2 uv=yard+.33*float2(n(.67*yard),n(.73*yard+12.3));
                float3 green=SAMPLE_TEXTURE2D(_Green,sampler_Fairway,uv).rgb;
                float3 fair=SAMPLE_TEXTURE2D(_Fairway,sampler_Fairway,uv).rgb;
                float3 rough=SAMPLE_TEXTURE2D(_Rough,sampler_Fairway,uv).rgb;
                float3 bed=SAMPLE_TEXTURE2D(_Sand,sampler_Fairway,yard).rgb;
                float nearCut=1-smoothstep(4,32,d);
                float sand=smoothstep(.745,.9,map.r);
                float fringe=1-smoothstep(.49,.629,map.g);
                float putting=smoothstep(.721,.789,map.g)*(1-sand);
                float stripe=tanh(2.8*sin(dot(yard,float2(.67,.24))+.46*sin(yard.y*.042)));
                float patch=fbm(yard*.21)-.5;
                float3 fine=lerp(fair-float3(.34,.47,.21),rough-float3(.411,.428,.193),fringe);
                fine=lerp(fine,green-float3(.43,.57,.26),putting);
                fine=lerp(fine,bed-float3(.89,.82,.69),sand);
                float3 grass=map*float3(.754,.824,.855);
                grass+=float3(.035,.016,.008)*fringe;
                grass*=1+.195*patch+(.075-.052*putting)*(1-fringe)*stripe;
                float3 col=lerp(grass,map*float3(.985,1,1.054),sand);
                col+=fine*(.16+.65*nearCut)+.065*(n(yard*61)-.5)*nearCut;
                if(_Practice<.5)
                {
                    float slope=1-normal.y;
                    float rock=max(smoothstep(.095,.32,slope+.09*n(p*1.7)),1-smoothstep(2,4.8,wp.y+n(p*.37)*1.7));
                    float3 stone=lerp(float3(.19,.164,.137),float3(.71,.64,.51),fbm(p*1.6)+.19*(n(p*124.)-.5)+.28*(n(p*27.)-.5));
                    col=lerp(col,stone,rock);
                }
                else
                {
                    float water=smoothstep(.03,.185,map.b-map.r);
                    float shimmer=n(yard*float2(1.8,9.1)+_Time.y*1.43);
                    col=lerp(col,map+.16*(shimmer-.5),water);
                }
                Light sun=GetMainLight(TransformWorldToShadowCoord(wp));
                float shade=lerp(sun.shadowAttenuation,1,GetMainLightShadowFade(wp));
                float light=saturate(dot(normal,sun.direction))*shade;
                float3 noon=float3(.47,.54,.66)+light*float3(.88,.79,.57);
                float3 dusk=float3(.51,.566,.73)+float3(1.19,.86,.444)*light*(.78+.3*fbm(p*.014));
                col*=lerp(noon,dusk,_Golden);
                float3 delta=wp-_GolfBall.xyz;
                delta.xz+=sun.direction.xz*_GolfBall.w;
                col*=1-.72*exp(-dot(delta,delta)*.94/max(.0001,_GolfBall.w*_GolfBall.w));
                float3 bright=max(col-.84,0);
                col=min(col,.84)+bright/(1+bright*6.25);
                return float4(mist(col,d),1);
            }
            ENDHLSL
        }
    }
}
