"""Unreal Editor material graphs for the checked Cypress Cove components.

UE uses centimetres. The capture rig has north along +X and east along +Y.
All lighting-independent colour inputs here are linear, after sRGB decoding.
"""

import unreal as u

M = u.MaterialEditingLibrary
P = u.MaterialProperty

# At distance the mipmapped yardage painting takes over from the blade texture.
TURF = """
float2 yard = float2(UV.x*200-100,(1-UV.y)*360-20);
float3 base = Texture2DSample(CourseMap, CourseMapSampler, UV).rgb;
float2 bend = .065*sin(yard*float2(7,4))+.09*sin(yard.yx*float2(3,8));
float3 blades = Texture2DSampleBias(GrassMap, GrassMapSampler, yard*.427+bend*.27,-.95).rgb;
float3 nap = Texture2DSampleBias(GrassMap, GrassMapSampler,
             float2(.88*yard.x+.475*yard.y,.88*yard.y-.475*yard.x)*1.17+bend*.49,-.65).rgb;
float nearWeight = 1-smoothstep(200,6000,Depth);
float sand = smoothstep(-.01,.04,base.r-base.g);
base *= 1+nearWeight*lerp(2.85,.72,sand)*clamp(.55*blades.g+.45*nap.g-.211,-.4,.42);
float comb = cos(39*yard.y+11*sin(.84*yard.x+.2*yard.y)+.3*sin(yard.x*5));
base *= 1+.064*comb*sand*(1-smoothstep(800,1800,Depth));
float2 mark = float2(abs(yard.x)-1.60,yard.y-.12);
base *= 1-.65*exp(-70*dot(mark,mark));
return max(.001,base);
"""
SKY = """
float3 d = -normalize(Eye.xyz);
float2 uv = float2(.5+atan2(d.y,d.x)*.159154943,.5-asin(clamp(d.z,-1,1))*.31830989);
float3 cloud = Texture2DSampleLevel(Clouds,CloudsSampler,uv,0).rgb;
return lerp(float3(1.42,.96,.55),cloud*1.25,smoothstep(-.03,.17,d.z)*.99);
"""
# Small capillary waves follow the shot clock instead of wall time. The
# reflection samples the same panoramic sky seen behind the tree line.
WATER = """
float2 p = float2(Pos.y,Pos.x)*.01093613;
float t=Seconds;
float q=dot(p,float2(.84,.27));
p+=float2(.24*sin(q*1.63-.29*t),.13*cos(p.x*1.35+t*.54)+.07*sin(p.x*2.5-p.y*.82));

float ripple=sin(3.21*q+11.7*p.y+1.75*t+.83*sin(3.1*p.x-.82*t));
float detail=sin(21.1*p.y-5.3*p.x-2.15*t+1.9*sin(2.3*q+.73*t));
float3 n=normalize(float3(.022*ripple+.009*detail,.024*sin(4.2*q+.58*t),1));
float3 r=reflect(-normalize(Eye),n);
float2 uv=float2(.5+atan2(r.y,r.x)*.159154943,.5-asin(clamp(r.z,-1,1))*.31830989);
float3 clouds=Texture2DSampleLevel(Clouds,CloudsSampler,uv,1.6).rgb;
float3 green=float3(.028,.138,.116)+.018*sin(.21*p.y+.15*q)+.009*ripple;
float3 coast=lerp(float3(.014,.112,.16),float3(.066,.177,.29),smoothstep(120,510,Depth*.01093613));
float fresnel=pow(1-saturate(dot(n,Eye)),4);
float3 color=lerp(lerp(green,coast,Sea),clouds,.18+.39*fresnel-.18*Sea);
float glint=pow(saturate(dot(r,normalize(float3(-.34,-.58,.74)))),470);
return max(.001,color+float3(1.3,1.06,.76)*glint+.01*detail);
"""


def prop(obj, **attrs):
    for name, value in attrs.items():
        obj.set_editor_property(name, value)
    return obj


def texture(root, filename):
    path = "/Game/Cove/" + filename.split(".")[0]
    if not u.EditorAssetLibrary.does_asset_exist(path):
        task = prop(
            u.AssetImportTask(),
            automated=True,
            save=True,
            destination_path="/Game/Cove",
            filename=str(root / filename),
        )
        u.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    tex = u.load_asset(path)
    if not tex:
        raise RuntimeError("Texture import failed for " + filename)
    prop(tex, never_stream=True)
    return tex


def graph(name, code, nodes, unlit=False, ambient=0.36):
    path = "/Game/Cove/" + name
    if u.EditorAssetLibrary.does_asset_exist(path):
        mat = u.load_asset(path)
        M.delete_all_material_expressions(mat)
    else:
        mat = u.AssetToolsHelpers.get_asset_tools().create_asset(
            name, "/Game/Cove", u.Material, u.MaterialFactoryNew()
        )
    prop(mat, two_sided=True)
    if unlit:
        prop(mat, shading_model=u.MaterialShadingModel.MSM_UNLIT)

    def node(kind, x, y, **values):
        cls = getattr(u, "MaterialExpression" + kind)
        return prop(M.create_material_expression(mat, cls, x, y), **values)

    def wire(source, dest, pin):
        if not M.connect_material_expressions(source, "", dest, pin):
            raise RuntimeError("Could not wire " + name + " input " + pin)

    def output(source, pin):
        if not M.connect_material_property(source, "", pin):
            raise RuntimeError("Could not set " + name + " output " + str(pin))

    if code:
        inputs = [prop(u.CustomInput(), input_name=pin) for pin in nodes]
        base = node(
            "Custom",
            -635,
            0,
            code=code,
            inputs=inputs,
            output_type=u.CustomMaterialOutputType.CMOT_FLOAT3,
        )
        for i, (pin, (kind, values)) in enumerate(nodes.items()):
            wire(node(kind, -1030, 230 * i, **values), base, pin)
    else:
        base = node("VertexColor", -635, 0)
    if unlit:
        output(base, P.MP_EMISSIVE_COLOR)
    else:
        output(base, P.MP_BASE_COLOR)
        bounce = node("Multiply", -330, 280, const_b=ambient)
        wire(base, bounce, "A")
        output(bounce, P.MP_EMISSIVE_COLOR)
        output(node("Constant", -330, 110, r=0.87), P.MP_ROUGHNESS)
        output(node("Constant", -330, -80, r=0.16), P.MP_SPECULAR)
    M.recompile_material(mat)
    u.EditorAssetLibrary.save_loaded_asset(mat)
    return mat


def build(root):
    def tex(filename):
        return ("TextureObject", dict(texture=texture(root, filename)))

    sky = tex("Sky.jpg")
    eye = ("CameraVectorWS", {})
    depth = ("PixelDepth", {})
    result = {}
    result["sky"] = graph("Clouds", SKY, dict(Eye=eye, Clouds=sky), True)
    result["ground"] = graph(
        "Links",
        TURF,
        dict(
            UV=("TextureCoordinate", {}),
            CourseMap=tex("Ground.jpg"),
            GrassMap=tex("Ryegrass.png"),
            Depth=depth,
        ),
    )
    result["color"] = graph("Orchard", None, None, ambient=0.74)
    for part in ["water", "ocean"]:
        result[part] = graph(
            "Atlantic" if part == "ocean" else "Pond",
            WATER,
            dict(
                Pos=("WorldPosition", {}),
                Eye=eye,
                Depth=depth,
                Clouds=sky,
                Seconds=(
                    "ScalarParameter",
                    dict(parameter_name="ShotTime", default_value=0.0),
                ),
                Sea=("Constant", dict(r=float(part == "ocean"))),
            ),
            True,
        )
    return result
