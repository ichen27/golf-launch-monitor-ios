using UnityEngine;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        bool inspecting;
        int greenIndex;
        Vector3 previousSeat;
        Quaternion previousRotation;
        float previousFov;

        void ToggleGreen()
        {
            inspecting = !inspecting;
            FitView();
            if (!inspecting)
            {
                eye.transform.SetPositionAndRotation(previousSeat, previousRotation);
                eye.fieldOfView = previousFov;
                return;
            }
            previousSeat = eye.transform.position;
            previousRotation = eye.transform.rotation;
            previousFov = eye.fieldOfView;
            greenIndex = 0;
            FrameGreen();
        }

        void FrameGreen()
        {
            var spot = model.spots[greenIndex];
            if (mode == Mode.Range)
                lanes.SetVector("_Pin", new Vector4(spot.x, spot.z, 0, 0));
            var map = mode == Mode.Pebble ? fairways : practice ? practiceGround : pinGround;
            var center = map.Course ? flag.position
                         : practice ? map.At(spot.x, spot.z)
                                    : map.At(target.x, target.z);
            // Approach along the playing corridor, looking out from the fairway.
            var approach = map.Course ? Horizontal((Hole.Pin - Hole.route[Hole.route.Length - 2]).normalized)
                                      : new Vector3(center.x, 0, center.z).normalized;
            var seat = center - approach * (map.Course ? 29 : 24);
            seat.y = Mathf.Max(center.y + 7.2f, map.At(seat.x, seat.z).y + 4);
            eye.transform.SetPositionAndRotation(seat,
                                                 Quaternion.LookRotation(center - Vector3.up * .85f - seat));
            eye.fieldOfView = 48;
        }

        bool GreenView(float width)
        {
            if (flying || pending != null || panel != Panel.None)
                return false;
            var e = Event.current;
            if (e.type == EventType.KeyDown &&
                (e.keyCode == KeyCode.G || (inspecting && e.keyCode == KeyCode.Escape)))
            {
                ToggleGreen();
                e.Use();
            }
            if (inspecting)
            {
                if (Button(new Rect(12, 12, 128, 36), "Back to shot", true))
                    ToggleGreen();
                if (mode == Mode.Range && Button(new Rect(width - 149, 12, 137, 36), "Next green  ›"))
                {
                    greenIndex = (greenIndex + 1) % model.spots.Length;
                    FrameGreen();
                }
                return true;
            }
            var rect =
                mode == Mode.Pebble ? new Rect(172, 130, 74, 29) : new Rect(practice ? 12 : 201, 61, 81, 34);
            if (Button(rect, "Green"))
            {
                ToggleGreen();
                return true;
            }
            return false;
        }
    }
}
