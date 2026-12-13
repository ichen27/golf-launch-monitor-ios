// Shared procedural lighting for the sky, ocean and terrain.
#include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"
float _Golden;
static const float3 sunVec=float3(-.21,.108,.962);
float hash(float2 p){float3 a=frac(p.xyx*float3(.1031,.103,.0973));a+=dot(a,a.yzx+33.33);return frac((a.x+a.y)*a.z);}
float n(float2 p){
float2 a=floor(p),u=frac(p);u=u*u*(3.-2.*u);
return lerp(lerp(hash(a),hash(a+float2(1,0)),u.x),lerp(hash(a+float2(0,1)),hash(a+float2(1,1)),u.x),u.y);
}
float fbm(float2 p){return .54*n(p)+.28*n(p*2.14)+.13*n(p*4.48)+.05*n(p*9.1);}
float3 mist(float3 rgb,float d){
return lerp(rgb,lerp(float3(.82,.89,.90),float3(.97,.798,.634),_Golden),1.-exp(-d*.00084));
}
