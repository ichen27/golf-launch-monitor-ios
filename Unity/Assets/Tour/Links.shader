Shader "SwingScope/TourLinks"
{
    Properties
    {
        _MainTex("Coast",2D)="white"{}
        _Grass("Putting surface",2D)="white"{}
    }
    SubShader
    {
        Tags { "RenderPipeline"="UniversalPipeline" "Queue"="Geometry" }
        Cull Off
        Pass
        {
            HLSLPROGRAM
            #pragma target 3.0
            #pragma vertex Vert
            #pragma fragment Frag
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"
            TEXTURE2D(_MainTex);
            SAMPLER(sampler_MainTex);
            TEXTURE2D(_Grass);
            SAMPLER(sampler_Grass);
            float4 _Green[5], _Sand[7];
            float _Overview;
            float4 _Shadow;
            struct Varyings {float4 position:SV_POSITION;float2 uv:TEXCOORD0;};
            Varyings Vert(float4 p:POSITION,float2 uv:TEXCOORD0)
            {
                Varyings o;
                o.position=TransformObjectToHClip(p.xyz);
                o.uv=uv;
                return o;
            }
            float hash21(float2 p)
            {
                float3 a=frac(p.xyx*float3(.1031,.103,.0973));
                a+=dot(a,a.yzx+33.33);
                return frac((a.x+a.y)*a.z);
            }
            float field(float2 p)
            {
                float2 a=floor(p),u=frac(p);
                u=u*u*(3.-2.*u);
                return lerp(lerp(hash21(a),hash21(a+float2(1,0)),u.x),
                    lerp(hash21(a+float2(0,1)),hash21(a+1),u.x),u.y);
            }
            half4 Frag(Varyings i):SV_Target
            {
                float2 p=i.uv*float2(200,400)-float2(100,28);
                float2 uv=saturate(i.uv);
                float3 col=SAMPLE_TEXTURE2D(_MainTex,sampler_MainTex,uv).rgb;
                float grain=field(p*34)-.5;
                float tufts=field(p*1.3)-.5;
                float wash=field(p*.13)-.5;
                float green=1e5, sand=1e5;
                float2 local=0, delta=0;
                for(int j=0;j<5;j++)
                {
                    float2 relative=p-_Green[j].xy;
                    float2 q=relative/_Green[j].z;
                    if(length(q)<green)
                    {
                        green=length(q);
                        local=q;
                        delta=relative;
                    }
                }
                for(int k=0;k<7;k++)
                {
                    float2 q=(p-_Sand[k].xy)/_Sand[k].zw;
                    float lip=.11*sin(q.x*5+q.y*3)+.07*sin(q.y*6-2*q.x)+.05*cos(7*q.x-4*q.y);
                    sand=min(sand,length(q)-lip);
                }
                float3 lawn=SAMPLE_TEXTURE2D(_Grass,sampler_Grass,saturate(.5+local*.44)).rgb;
                float2 patch=abs(frac(p*.067)*2-1);
                float3 detail=SAMPLE_TEXTURE2D(_Grass,sampler_Grass,.23+patch*.54).rgb;
                col*=.87+.28*detail.g+wash*.14+tufts*.09+grain*.16;
                float brush=field(p*float2(124,54))-.5;
                lawn*=float3(.97,.994,1.18);
                lawn+=float3(.014,.012,.04)+.088*grain+.08*brush+.085*wash;
                float rim=1-smoothstep(1.05,1.23,green+.06*wash);
                col=lerp(col,lawn,rim);
                float d=sand+.035*tufts+.024*grain;
                col*=1-.42*(1-smoothstep(1,1.085,d));
                float3 bunker=float3(.95,.825,.64)*(1+.18*grain+.06*tufts-.31*smoothstep(.78,1,d));
                bunker*=.94+.06*detail.g+.016*cos(p.y*81+tufts);
                col=lerp(col,bunker,1-smoothstep(.972,1.01,d));
                float2 lean=float2(4.6,-2.15);
                float t=saturate(dot(delta,lean)/dot(lean,lean));
                float post=length(delta-t*lean);
                float2 flag=delta-lean;
                float flutter=(sin(flag.x*6-_Time.y*4)+1)*.023*flag.x;
                float width=flag.x+2.14*flag.y;
                float shade=(1-smoothstep(.06,.11,post))*0.51;
                shade=max(shade,.48*(1-smoothstep(.65,.78,abs(width-.56)))*
                    (1-smoothstep(.27,.37,abs(flag.y-.29+flutter))));
                col*=1-shade;
                col*=.24+.76*smoothstep(.08,.11,length(delta));
                float2 s=p-_Shadow.xy;
                col*=1-.65*exp(-dot(s,s)*9)*_Shadow.z;
                if(_Overview<.5) col=lerp(col,float3(.64,.74,.77),smoothstep(80,320,i.position.w)*.45);
                return float4(col,1);
            }
            ENDHLSL
        }
    }
}
