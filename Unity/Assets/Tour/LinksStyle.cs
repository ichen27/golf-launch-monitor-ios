using UnityEngine;
using SwingScope.Coastal;

namespace SwingScope
{
    // The same authored materials and lighting are used by both playable scenes.
    public sealed class LinksStyle : ScriptableObject
    {
        public CoastalLibrary library;
        [Range(0, 1)]
        public float daylightWarmth = 1;
        public Shader surface, grove, finish;
        public Texture2D grass, cliff, cliffNormal, bark, sandBed, sandNormal, fescue, fescueNormal;

        public enum Layout
        {
            Headland,
            Range,
            Pins,
            Course
        }

        public Material Land(Layout layout)
        {
            var land = new Material(surface);
            land.SetFloat("_Layout", (int)layout);
            // Links.shader measures offsets from the pin in yards in every scene.
            land.SetVector("_PinSize", new Vector4(GolfScale.PoleHeight, GolfScale.FlagWidth,
                                                  GolfScale.FlagHeight, GolfScale.CupRadius) / PebbleCourse.Yard);
            land.SetTexture("_Grass", grass);
            land.SetTexture("_GreenCut", library.green);
            land.SetTexture("_FairwayCut", library.fairway);
            land.SetTexture("_RoughCut", library.rough);
            land.SetTexture("_SandCut", library.sand);
            land.SetTexture("_Rough", fescue);
            land.SetTexture("_RoughNormal", fescueNormal);
            land.SetTexture("_SandBed", sandBed);
            land.SetTexture("_SandNormal", sandNormal);
            land.SetTexture("_Cliff", cliff);
            return land;
        }

        internal Material CloseGrassMaterial()
        {
            var material = new Material(grove);
            material.SetFloat("_Kind", 7);
            return material;
        }

        public Material Sea(bool headland)
        {
            var ocean = new Material(library.ocean.GetComponent<MeshRenderer>().sharedMaterial);
            ocean.SetFloat("_Coast", headland ? 1 : 2);
            return ocean;
        }

        public Vector3 DaylightRay => new Vector3(.86f, -.87f + .14f * Mathf.Clamp01(daylightWarmth), -.38f);

        public void Sunlight(Light sun, bool sunset)
        {
            // One active sun for both scenes. Sunset already supplies its own amber light.
            float warmth = sunset ? 0 : Mathf.Clamp01(daylightWarmth);
            Shader.SetGlobalFloat("_LinksWarmth", warmth);
            RenderSettings.sun = sun;
            sun.type = LightType.Directional;
            sun.shadows = LightShadows.Hard;
            sun.transform.rotation =
                Quaternion.LookRotation(sunset ? new Vector3(.42f, -.52f, .91f) : DaylightRay);
            sun.color =
                sunset ? new Color(1, .81f, .61f) : Color.Lerp(Color.white, new Color(1, .94f, .80f), warmth);
        }

        static float Blend(float a, float b, float x) => Mathf.SmoothStep(0, 1, Mathf.InverseLerp(a, b, x));
        public static float Bunker(float depth, float x, float z)
        {
            float lip = Blend(.85f, 1.03f, depth) * (1 - Blend(1.03f, 1.45f, depth));
            return lip * (.28f + .14f * Mathf.Sin(x * .84f + z * .45f)) -
                   .91f * (1 - Blend(.58f, 1.02f, depth));
        }
    }
}
