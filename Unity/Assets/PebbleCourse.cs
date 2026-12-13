using System;
using System.IO;
using System.IO.Compression;
using UnityEngine;

namespace SwingScope
{
    // East and south in metres. Only the renderer negates south for Unity's Z axis.
    [Serializable]
    public sealed class PebbleCourse
    {
        public const float Yard = .9144f, Foot = .3048f;
        [Serializable]
        public class Club
        {
            public string name;
            public float speed, loft, spin;
        }
        [Serializable]
        public class Hole
        {
            public Vector2[] route;
            public int par, yards;
            public float[] carries;
            public Vector2 Tee => route[0];
            public Vector2 Pin => route[route.Length - 1];
            public Vector2 Direction => (Pin - Tee).normalized;
            public float MapSize => Mathf.Max((Pin - Tee).magnitude * 1.25f, 154);
        }
        [Serializable]
        public class Ring
        {
            public Vector2[] points;
            public bool Contains(Vector2 p)
            {
                bool inside = false;
                var a = points[points.Length - 1];
                foreach (var b in points)
                {
                    if ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x)
                        inside = !inside;
                    a = b;
                }
                return inside;
            }
        }
        [Serializable]
        public class Area
        {
            public string type;
            public float left, right, top, bottom;
            public Ring[] rings;
            public bool Contains(Vector2 p)
            {
                if (p.x < left || p.x > right || p.y < top || p.y > bottom || !rings[0].Contains(p))
                    return false;
                for (int i = 1; i < rings.Length; i++)
                    if (rings[i].Contains(p))
                        return false;
                return true;
            }
        }

        public int width, height;
        public Hole[] holes;
        public Club[] clubs;
        public Area[] areas;
        public CoveModel.Tree[] trees;
        ushort[] grid;

        public static PebbleCourse Load()
        {
            var c = JsonUtility.FromJson<PebbleCourse>(Resources.Load<TextAsset>("Pebble").text);
            var bytes = new byte[checked(2 * c.width * c.height)];
            using (var input = new MemoryStream(Resources.Load<TextAsset>("PebbleDEM").bytes)) using (
                var gzip = new GZipStream(input, CompressionMode.Decompress))
            {
                int count = 0;
                while (count < bytes.Length)
                {
                    int n = gzip.Read(bytes, count, bytes.Length - count);
                    if (n == 0)
                        throw new InvalidDataException("Incomplete elevation grid.");
                    count += n;
                }
            }
            c.grid = new ushort[bytes.Length / 2];
            Buffer.BlockCopy(bytes, 0, c.grid, 0, bytes.Length);
            return c;
        }

        public float Elevation(Vector2 p)
        {
            float x = p.x - .5f, y = p.y - .5f;
            if (x < 0 || y < 0 || x >= width - 1 || y >= height - 1)
                return 0;
            int i = (int)x + (int)y * width;
            float u = x - (int)x, v = y - (int)y;
            return Mathf.Lerp(Mathf.Lerp(grid[i], grid[i + 1], u),
                              Mathf.Lerp(grid[i + width], grid[i + width + 1], u), v) *
                   .05f;
        }

        public string Surface(Vector2 p)
        {
            if (p.x < 1 || p.y < 1 || p.x > width - 2 || p.y > height - 2)
                return "out";
            if (Elevation(p) < 1.05f)
                return "water";
            foreach (var a in areas)
                if (a.Contains(p))
                    return a.type;
            return "rough";
        }
        public Vector3 Ground(Vector2 p) => new Vector3(p.x, Elevation(p), -p.y);
        public static Vector2 Right(Vector2 d) => new Vector2(-d.y, d.x);
        public static Vector2 Turn(Vector2 d, float degrees)
        {
            float a = degrees * Mathf.Deg2Rad;
            return d * Mathf.Cos(a) + Right(d) * Mathf.Sin(a);
        }
    }
}
