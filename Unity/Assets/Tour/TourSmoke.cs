#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
using System;
using System.Collections;
using System.IO;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        IEnumerator Start()
        {
            if (!testing)
                yield break;
            Application.runInBackground = true;
            muted = true;
            var folder = Path.Combine(Application.temporaryCachePath, "TourChecks");
            Directory.CreateDirectory(folder);
            Debug.Log("Tour frames at " + folder);
            IEnumerator Capture(string name)
            {
                yield return new WaitForEndOfFrame();
                var frameTexture = new Texture2D(Screen.width, Screen.height, TextureFormat.RGB24, false);
                frameTexture.ReadPixels(new Rect(0, 0, Screen.width, Screen.height), 0, 0);
                File.WriteAllBytes(Path.Combine(folder, name + ".png"), frameTexture.EncodeToPNG());
                Destroy(frameTexture);
            }
            yield return new WaitForSeconds(.45f);
            yield return Capture("tee");
            bool ok = bag.Length == 13;
            for (int i = 0; i < greens.Length; i++)
            {
                Choose(i);
                var shot = Strike();
                Debug.Log(
                    $"Target {Pin.yards} yd: {bag[club].name}, {power}% carry {shot.carry:F2}, miss {shot.miss:F2}");
                ok &= shot.hit &&
                      Vector2.Distance(Project(new Vector3(Pin.pos.x, 0, Pin.pos.y)), Pin.pixel) < .02f;
            }
            Choose(2);
            float carry = Strike().carry;
            ChangePower(-15);
            ok &= Strike().carry < carry;
            ChangePower(15);
            shape = 1;
            float left = Strike().side;
            shape = 2;
            float right = Strike().side;
            ok &= left < Pin.pos.x && right > Pin.pos.x;
            shape = 0;
            wind = 1;
            ok &= Strike().side > Pin.pos.x;
            wind = 0;
            ok &= Mathf.Abs(carry - 159.85f) < .1f;
            Hit();
            yield return new WaitForSeconds(1.27f);
            yield return Capture("flight");
            while (live && !approach)
                yield return null;
            yield return new WaitForSeconds(.74f);
            yield return Capture("follow");
            while (live && shots.Count == 0)
                yield return null;
            yield return Capture("landing");
            while (live)
                yield return null;
            yield return Capture("result");
            menu = Menu.Club;
            yield return Capture("clubs");
            menu = Menu.None;
            follow = false;
            Hit(true);
            while (live)
                yield return null;
            ok &= shots.Count == 1 && last.hit && average == last.carry;
            ResetRun();
            ok &= shots.Count == 0 && average == 0 && last == null;
            Debug.Log($"Straight {carry:F1} yd, draw {left:F1} yd, fade {right:F1} yd lateral");
            Debug.Log(ok ? "Tour checks passed" : "Tour checks failed");
            Application.Quit(ok ? 0 : 1);
        }
    }
}
#endif
