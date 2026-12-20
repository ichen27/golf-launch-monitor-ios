#if !UNITY_WEBGL || UNITY_EDITOR
using System;
using System.Collections.Generic;
using UnityEngine;

namespace SwingScope
{
    // One snapshot per rendered grid. Positions are in world units. The four
    // visual cuts are in yards (green, sand, fairway, clearance from water).
    // Neither the lie calculator nor the ball's elevation reads these values.
    internal sealed class TurfSurface
    {
        readonly Axis east, south;
        readonly Vector2[] samples;
        readonly Func<float, float, Vector4> cuts;
        public readonly float water, yard;

        // The two practice grounds have uniform half-yard spacing. Pebble
        // coarsens away from the active hole. Reuse the last interval while
        // walking many neighbouring roots in the same triangle pair.
        sealed class Axis
        {
            readonly float[] points;
            readonly float reciprocal;
            int last;
            public int Count => points.Length;
            public Axis(List<float> values)
            {
                points = values.ToArray();
                float step = points[1] - points[0];
                bool uniform = true;
                for (int i = 1; i < points.Length; ++i)
                {
                    if (points[i] <= points[i - 1])
                        throw new ArgumentException("Turf positions must increase.");
                    uniform &= points[i] - points[i - 1] == step;
                }
                reciprocal = uniform ? 1 / step : 0;
            }
            public bool Contains(float p, float margin) =>
                p >= points[0] + margin && p <= points[points.Length - 1] - margin;

            public int Lower(float p, out float fraction)
            {
                if (reciprocal > 0)
                {
                    float u = (p - points[0]) * reciprocal;
                    int i = Mathf.Clamp((int)u, 0, points.Length - 2);
                    fraction = Mathf.Clamp01(u - i);
                    return i;
                }
                if (p < points[last] || p > points[last + 1])
                {
                    int k = Array.BinarySearch(points, p);
                    last = Mathf.Clamp(k < 0 ? ~k - 1 : k, 0, points.Length - 2);
                }
                fraction = Mathf.InverseLerp(points[last], points[last + 1], p);
                return last;
            }
        }

        public TurfSurface(List<float> xs, List<float> souths, Vector3[] grid, Vector3[] cover,
                           Func<float, float, Vector4> cuts, float water, float yard)
        {
            if (xs.Count < 2 || souths.Count < 2 || grid.Length != xs.Count * souths.Count ||
                cover.Length != grid.Length || cuts == null || !(yard > 0))
                throw new ArgumentException("Incomplete turf grid.");
            east = new Axis(xs);
            south = new Axis(souths);
            this.cuts = cuts;
            this.water = water;
            this.yard = yard;
            samples = new Vector2[grid.Length];
            for (int i = 0; i < grid.Length; ++i)
                samples[i] = new Vector2(grid[i].y, cover[i].z / yard);
        }

        public bool Contains(float x, float z, float margin) =>
            east.Contains(x, margin) && south.Contains(-z, margin);

        public Vector4 Cuts(float x, float z) => cuts(x, z);

        // Return world elevation and rough distance in yards. Use the same
        // diagonal as the rendered triangles, even for the variable coastal grid.
        public Vector2 Sample(float x, float z)
        {
            int col = east.Lower(x, out float u), row = south.Lower(-z, out float v);
            int w = east.Count, i = col + row * w;
            Vector2 a = samples[i], b = samples[i + 1], c = samples[i + w], d = samples[i + w + 1];
            return u + v <= 1 ? a + (b - a) * u + (c - a) * v : d + (c - d) * (1 - u) + (b - d) * (1 - v);
        }
    }
}
#endif
