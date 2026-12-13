Shader "SwingScope/PebbleSky"
{
    Properties { _MainTex("Course", 2D) = "white" {} }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Background" }
        Cull Off ZWrite Off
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
                o.world=p.xyz;
                o.normal=normal*float3(1,1,-1);
                o.depth=uv.x;
                return o;
            }
            half4 Frag(Varyings i) : SV_Target
            {
                float3 wp=i.world*float3(1,1,-1);
                float3 cameraPos=_WorldSpaceCameraPos*float3(1,1,-1);
                float3 ray=normalize(wp); float y=max(0.,ray.y);
                float altitude=pow(smoothstep(0.,.56,y),.47);
                float3 noon=lerp(float3(.925,.956,.975),float3(.116,.397,.695),altitude);
                float3 dusk=lerp(float3(1.,.721,.474),float3(.18,.363,.615),altitude);
                float3 col=lerp(noon,dusk,_Golden);
                float3 sunDir=normalize(lerp(float3(-.54,.35,.75),sunVec,_Golden));
                float sun=max(0.,dot(ray,sunDir));
                col+=float3(1.,.64,.295)*(.31*pow(sun,12.)+.59*pow(sun,230.));
                float2 uv=ray.xz/(y+.057);
                float cloud=fbm(uv*1.1+fbm(uv*2.3))+.16*n(uv*8.);
                float density=smoothstep(.552,.88,cloud)*smoothstep(.015,.13,y);
                float3 cloudcolor=lerp(float3(1.,1.,1.),lerp(float3(1.,.852,.667),float3(.41,.405,.53),smoothstep(.58,.98,cloud)),_Golden);
                col=lerp(col,cloudcolor,density*.83);
                col+=float3(1.,.89,.62)*(smoothstep(.99981,.99989,sun)+.5*pow(sun,1460.));
                if(_Golden<.5)
                {
                    float2 skyUV=float2(frac(.802+atan2(ray.x,ray.z)*.159155),.506+asin(clamp(ray.y,-1.,1.))*.36);
                    skyUV.x+=.002*sin(_Time.y*.019)*smoothstep(.51,.62,skyUV.y);
                    float3 sky=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,skyUV).rgb*float3(.81,1.03,1.14);
                    sky=lerp(sky,1,smoothstep(.6,.92,sky.r)*.44);
                    col=lerp(float3(.69,.8,.87),sky,smoothstep(-.01,.068,ray.y));
                }
                float a=atan2(ray.z,ray.x);
                float land=smoothstep(-.39,.54,ray.x+.57*ray.z);
                for(int j=0;j<3;j++){
                float f=float(j);
                float ridge=(.016+.089*fbm(float2(a*6.+f*15.,12.))+.014*fbm(float2(a*39.,f*4.)))*land*(1.-.26*f);
                float depth=smoothstep(-.005,.051,ridge-y);
                float3 mountains=lerp(float3(.43,.576,.665),float3(.416,.357,.398),_Golden);
                float3 wash=lerp(float3(.85,.908,.924),float3(1.,.788,.615),_Golden);
                float3 profile=lerp(wash,mountains,.38+.21*f-.22*depth);
                col=lerp(col,profile,1.-smoothstep(ridge-.0014,ridge+.0014,y));
                }
                return float4(col,1.);
            }
            ENDHLSL
        }
    }
}
