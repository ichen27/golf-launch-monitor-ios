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
            struct Varyings {float4 position:SV_POSITION;float2 uv:TEXCOORD0;float3 normal:TEXCOORD1;float3 world:TEXCOORD2;};
            Varyings Vert(float4 p:POSITION,float2 uv:TEXCOORD0,float3 n:NORMAL)
            {
                Varyings o;
                o.position=TransformObjectToHClip(p.xyz);
                o.uv=uv; o.normal=n; o.world=p.xyz;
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
                float2 patch=abs(frac(p*.037+wash*.15)*2-1);
                float3 detail=SAMPLE_TEXTURE2D(_Grass,sampler_Grass,.29+patch*.42).rgb;
                float dist=distance(i.world,_WorldSpaceCameraPos);
                float3 textureGrass=SAMPLE_TEXTURE2D(_Grass,sampler_Grass,.31+.38*abs(frac(p*.116+tufts*.012+.24)*2-1)).rgb;
                float3 sun=normalize(float3(-.69,.68,.28));
                float light=dot(normalize(i.normal),sun);
                float edge=abs(p.x+sin(p.y*.059)*6)-lerp(2.9,38,smoothstep(1,100,p.y));
                // Blend greener fescue into dry patches along the coast.
                float3 rough=lerp(float3(.36,.47,.207),float3(.61,.555,.30),smoothstep(-.43,.29,wash));
                float3 fair=float3(.237,.473,.207);
                float mowing=sin((p.x-.25*p.y+3*sin(p.y*.05))*.61);
                float tee=1-smoothstep(2.38,2.58,length(p*float2(.87,.66)));
                float3 base=lerp(fair,rough,smoothstep(-2,3,edge+wash*4));
                base=lerp(base,float3(.288,.516,.215),tee);
                float cut=lerp(.046*mowing,.02*cos(p.x*4+p.y*1.7),tee);
                float contrast=1+(detail.g-.5)*.16+(textureGrass.g-.52)*.19*(1-smoothstep(3,13,dist))+.146*wash+.068*tufts+cut;
                float3 grassColor=base*contrast +.088*grain*(1-smoothstep(4,15,dist));
                float skyShade=field(.037*p+float2(.8,_Time.y*.006));
                grassColor*=1-.09*smoothstep(.55,.86,skyShade);
                float canopy=length((p-float2(-3,3.7))*float2(.16,.34));
                float dapple=field(p*.96-_Time.y*.024)+tufts*.3;
                grassColor*=1-float3(.44,.35,.20)*(1-smoothstep(.48,1.22,canopy+dapple*.46));
                grassColor+=.046*(field(p*float2(107,61))-.5)*(1-smoothstep(6,15,dist));
                grassColor*=1-.17*(1-smoothstep(.6,1.13,abs(p.x)*.34+tufts*.27))*
                    smoothstep(1.9,2.9,p.y)*(1-smoothstep(2.9,3.8,p.y));
                if (_Overview<.5) col=grassColor;
                float brush=field(p*float2(124,54))-.5;
                lawn=lerp(float3(.445,.658,.285),lawn,.28);
                float blades=1-smoothstep(12,52,dist);
                lawn+=float3(.014,.012,.04)+(.065*grain+.055*brush)*blades+.066*wash+.017*sin(delta.x*1.51+delta.y*.42);
                float rim=1-smoothstep(1.015,1.125,green+.05*wash);
                col*=1-.18*(1-smoothstep(1.1,1.19,green+.05*wash));
                col=lerp(col,lawn,rim);
                float d=sand+.035*tufts+.024*grain;
                col*=1-.42*(1-smoothstep(1,1.085,d));
                float3 bunker=float3(.89,.833,.706)*(1+.18*grain+.06*tufts-.31*smoothstep(.78,1,d));
                bunker*=.94+.06*detail.g+.016*cos(p.y*81+tufts);
                col=lerp(col,bunker,1-smoothstep(.972,1.01,d));
                float2 lean=float2(4.6,-2.15);
                float t=saturate(dot(delta,lean)/dot(lean,lean));
                float post=length(delta-t*lean);
                float2 flag=delta-lean;
                float flutter=(sin(flag.x*6-_Time.y*4)+1)*.023*flag.x;
                float width=flag.x+2.14*flag.y;
                float shade=(1-smoothstep(.035,.11+dist*.0021,post))*.38;
                shade=max(shade,.48*(1-smoothstep(.65,.78,abs(width-.56)))*
                    (1-smoothstep(.27,.37,abs(flag.y-.29+flutter))));
                col*=1-shade;
                col*=.24+.76*smoothstep(.08,.11,length(delta));
                float2 s=p-_Shadow.xy;
                col*=1-.54*exp(-dot(s,s)*122)*_Shadow.z;
                if(_Overview<.5)
                {
                    // Warm direct light on the slopes, with less gain on pale sand.
                    float3 daylight=float3(.56,.61,.69)+saturate(light)*float3(.86,.78,.52);
                    col*=lerp(daylight,1,smoothstep(.62,.98,col.r)*.85);
                    float rock=1-smoothstep(-21,-17,i.world.y);
                    col=lerp(col,float3(.44,.419,.39)*(.78+.39*light+.14*tufts),rock);
                    // Keep the far targets distinct through the sea air.
                    col=lerp(col,float3(.61,.78,.90),1-exp(-dist*.00068));
                }
                else
                {
                    float z=p.y;
                    float shore=5+46*smoothstep(10,100,z)+3*sin(.089*z)+2*sin(.22*z);
                    float ocean=smoothstep(-1,4,max(p.x-shore,p.y-326+7*sin(p.x*.14)));
                    col=lerp(lerp(grassColor,col,.54),float3(.26,.45,.54),ocean);
                }
                return float4(col,1);
            }
            ENDHLSL
        }
    }
}
