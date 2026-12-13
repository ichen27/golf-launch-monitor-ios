Shader "SwingScope/PebbleLand"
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
                float2 p=wp.xz;
                float3 normal=normalize(i.normal);
                float slope=1.-normal.y;
                float3 albedo=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,float2(p.x/2300.,1.-p.y/2200.)).rgb;
                float d=distance(wp,cameraPos);
                float grain=n(p*124.)-.5; float detail=n(p*27.)-.5;
                float band=sin((p.x*.72+p.y*.69)*.98);
                float stripe=.056*tanh(3.*band)+.023*tanh(2.7*sin((p.x-p.y)*.75));
                float cut=smoothstep(.51,.621,albedo.g)*(1.-smoothstep(.68,.8,albedo.r));
                float turf=.22*(fbm(p*.4)-.5)+.17*(n(p*.043)-.5)+(detail*.15+grain*.19)*(.20+.57*exp(-d*.095));
                float sand=smoothstep(.745,.9,albedo.r);
                float tufts=fbm(p*2.75);
                float blades=n(float2(p.x*107.-p.y*12.,p.y*31.))-.5;
                float micro=(.175*blades+.048*grain)*(1.-smoothstep(4.,25.,d));
                albedo*=1.+turf*(1.-cut*.42)+cut*stripe+micro*(1.-.76*sand);
                albedo+=float3(.079,.052,.004)*(tufts-.4)*(1.-cut);
                albedo*=1.+sand*(.03*sin(48.*(p.x+.22*p.y+tufts*.14))+.13*detail);
                float rock=smoothstep(.095,.32,slope+.09*n(p*1.7));
                rock=max(rock,1.-smoothstep(2.,4.8,wp.y+n(p*.37)*1.7));
                float3 stone=lerp(float3(.19,.164,.137),float3(.71,.64,.51),fbm(p*1.6)+grain*.19+detail*.28);
                albedo=lerp(albedo,stone,rock);
                float light=dot(normal,normalize(float3(-.54,.76,.52)));
                float3 daylight=albedo*(.58+.53*max(.0,light));
                float lambert=max(.0,dot(normal,normalize(float3(-.42,.52,.91))));
                float clouds=smoothstep(.28,.65,fbm(p*.014));
                float3 sunset=albedo*(float3(.51,.566,.73)+float3(1.19,.86,.444)*lambert*(.78+.3*clouds));
                albedo=lerp(daylight,sunset,_Golden);
                return float4(mist(albedo,d),1.);
            }
            ENDHLSL
        }
    }
}
