using System;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    [Serializable]
    public class CoveModel
    {
        [Serializable] public class Flag
        {
            public int yd;
            public float x, z, radius;
            public string color;
            public Vector3 Center => new Vector3(x, 0, z);
        }
        [Serializable] public class Tree { public float x, y, z, h, w; }
        [Serializable] public class Spot { public float x, y, z; }
        [Serializable] public class Sample { public float t, z, y; }
        [Serializable] public class Shot
        {
            public int power;
            public string club;
            public float carry, speed, peak;
            public Sample[] points;

            public Vector3 Position(Vector3 direction, float progress)
            {
                float time = points[points.Length - 1].t * Mathf.Clamp01(progress);
                int i = 1;
                while (i < points.Length - 1 && points[i].t < time) i++;
                var a = points[i - 1];
                var b = points[i];
                float u = Mathf.InverseLerp(a.t, b.t, time);
                return direction * Mathf.Lerp(a.z, b.z, u) + Vector3.up * Mathf.Lerp(a.y, b.y, u);
            }
        }
        public Flag[] pins;
        public Tree[] trees, woods;
        public Spot[] spots;
        public float[] heights;
        public Shot[] shots;

        public int Stock(Flag pin)
        {
            int best = -1;
            for (int i = 0; i < shots.Length; i++)
            {
                if (shots[i].power != 100) continue;
                if (best < 0 || Mathf.Abs(shots[i].carry - pin.yd) < Mathf.Abs(shots[best].carry - pin.yd))
                    best = i;
            }
            if (best < 0) throw new InvalidOperationException("No stock shots.");
            return best;
        }

        public static CoveModel Load()
        {
            var data = Resources.Load<TextAsset>("Cove");
            if (!data) throw new InvalidOperationException("Missing Cove.json.");
            var model = JsonUtility.FromJson<CoveModel>(data.text);
            if (model?.pins == null || model.pins.Length == 0 || model.trees == null ||
                model.woods == null || model.spots == null ||
                model.heights == null || model.heights.Length != 101 * 181 ||
                model.shots == null || model.shots.Any(s => s.points == null || s.points.Length < 2))
                throw new InvalidOperationException("Invalid range layout or flight samples.");
            return model;
        }
    }
}
