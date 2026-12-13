Shader "SwingScope/CoveSky"
{
    SubShader
    {
        Tags { "Queue"="Background" "RenderType"="Background" "RenderPipeline"="UniversalPipeline" "PreviewType"="Skybox" }
        Cull Off ZWrite Off
        Pass
        {
            HLSLPROGRAM
            #pragma vertex Vert
            #pragma fragment Frag
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"
            struct Varyings { float4 position : SV_POSITION; float3 ray : TEXCOORD0; };
            Varyings Vert(float4 p : POSITION)
            {
                Varyings o;
                o.position = TransformObjectToHClip(p.xyz);
                o.ray = p.xyz;
                return o;
            }

            float hash(float n) { return frac(sin(n * 125.17) * 4713.53); }
            float noise(float x)
            {
                float n = floor(x);
                return lerp(hash(n), hash(n+1), smoothstep(0.,1.,frac(x)));
            }

            half4 Frag(Varyings i) : SV_Target
            {
                float3 ray = normalize(i.ray);
                float y = max(0,ray.y);
                float3 hue = lerp(float3(1,.79,.61),float3(.23,.46,.7),pow(saturate(y*1.9),.64));
                float light = saturate(dot(ray,normalize(float3(.088,.091,1))));
                hue += float3(.48,.33,.17) * (pow(light,22.) + pow(light,550.) * 1.3);
                hue = lerp(hue,float3(1.,1.,.87),smoothstep(.99979,.99984,light));
                float a = atan2(ray.x,ray.z);
                // Three progressively warmer ridgelines fade into the late sun.
                for (int j=0;j<3;j++)
                {
                    float u = a*8. + j*29.;
                    float ridge = .015 + .072*noise(u) + .014*noise(u*5.) + .004*noise(u*21.);
                    ridge *= 1.-j*.27;
                    float3 land = lerp(float3(.81,.64,.53),float3(.30,.42,.425),j*.50);
                    land += float3(.23,.15,.09) * pow(light,35.) + .065*saturate((ridge-y)*26.);
                    hue = lerp(hue,land,1.-smoothstep(ridge-.001,ridge+.001,ray.y));
                }
                return half4(saturate(hue),1);
            }
            ENDHLSL
        }
    }
}
