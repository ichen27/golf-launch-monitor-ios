using UnityEngine;

namespace SwingScope
{
    // The map and hit tests share a single, tee-oriented orthographic projection.
    // Only draw the scenery when changing layout. The live markers are drawn in the HUD.
    internal sealed class LinksMap
    {
        Camera camera;
        RenderTexture image;
        int lastKey = -1;
        Vector3 centre, forward, right;
        float span;
        public RenderTexture Image => image;
        public bool Ready => image && image.IsCreated();
        public Vector2 Plot(Rect rect, Vector3 world)
        {
            var delta = world - centre;
            return rect.center +
                   new Vector2(Vector3.Dot(delta, right), -Vector3.Dot(delta, forward)) * (rect.height / span);
        }
        public Vector3 Point(Rect rect, Vector2 pixel)
        {
            var shift = (pixel - rect.center) * (span / rect.height);
            return centre + right * shift.x - forward * shift.y;
        }

        public void Update(Transform owner, int key, Vector3 origin, Vector3 direction, float height,
                           bool practice = false, bool embeddedCourse = false)
        {
            if (!camera)
            {
                camera = new GameObject("Yardage camera").AddComponent<Camera>();
                camera.transform.SetParent(owner, false);
                camera.orthographic = true;
                camera.clearFlags = CameraClearFlags.SolidColor;
                camera.backgroundColor = new Color(.06f, .29f, .39f);
                camera.depth = -20;
                camera.allowHDR = camera.allowMSAA = false;
                camera.farClipPlane = 330;
            }
            camera.enabled = false;
            // Match the host canvas so the same distance spans the same pixels on both axes.
            int width = embeddedCourse ? 408 : practice ? 500 : 450;
            int pixelsHigh = embeddedCourse ? 700 : 900;
            if (key == lastKey && Ready && image.width == width)
                return;
            lastKey = key;
            centre = origin;
            forward = direction;
            right = Vector3.Cross(Vector3.up, forward);
            span = height;
            if (!image || image.width != width)
            {
                Release();
                image = new RenderTexture(width, pixelsHigh, 24, RenderTextureFormat.ARGB32);
                image.name = "Course overhead";
                image.wrapMode = TextureWrapMode.Clamp;
                image.useMipMap = image.autoGenerateMips = true;
                camera.targetTexture = image;
            }
            camera.aspect = (float)width / pixelsHigh;
            camera.orthographicSize = span * .5f;
            camera.transform.SetPositionAndRotation(centre + Vector3.up * 186,
                                                    Quaternion.LookRotation(Vector3.down, forward));
            camera.enabled = true;
        }

#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
        internal void Check(Vector3 point)
        {
            if (!Ready)
                throw new System.InvalidOperationException("No overhead image");
            var rect = new Rect(0, 0, image.width, image.height);
            var pixel = Plot(rect, point);
            var world = Point(rect, pixel);
            if (!rect.Contains(pixel) ||
                Vector2.Distance(new Vector2(world.x, world.z), new Vector2(point.x, point.z)) > .01f)
                throw new System.InvalidOperationException($"Map coordinate mismatch at {point}");
            // Read the actual target neighbourhood from the cached image. This catches
            // an empty render or a flipped chart even if forward and inverse maths agree.
            var previous = RenderTexture.active;
            var sample = new Texture2D(9, 9, TextureFormat.RGB24, false);
            try
            {
                RenderTexture.active = image;
                sample.ReadPixels(
                    new Rect(Mathf.Round(pixel.x) - 4, Mathf.Round(rect.height - pixel.y) - 4, 9, 9), 0, 0,
                    false);
                int green = 0;
                foreach (var c in sample.GetPixels32())
                    if (c.g > c.r && c.g > c.b && c.g > 105)
                        green++;
                if (green < 20)
                    throw new System.InvalidOperationException($"Missing green at {point} on map {lastKey}");
            }
            finally
            {
                RenderTexture.active = previous;
                Object.Destroy(sample);
            }
        }
#endif

        public void Release()
        {
            if (!image)
                return;
            if (camera)
                camera.targetTexture = null;
            image.Release();
            Object.Destroy(image);
            image = null;
        }
    }
}
