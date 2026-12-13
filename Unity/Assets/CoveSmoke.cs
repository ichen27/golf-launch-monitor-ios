#if UNITY_STANDALONE_OSX && !UNITY_EDITOR
using System;
using System.Collections;
using System.IO;
using System.Linq;
using UnityEngine;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        // Opt-in checks run in the shipped Mac player with the actual shaders and assets.
        IEnumerator Start()
        {
            if (!Environment.GetCommandLineArgs().Contains("-rangeSmoke")) yield break;
            Application.runInBackground = true;
            var folder = Path.Combine(Application.temporaryCachePath, "RangeChecks");
            Directory.CreateDirectory(folder);
            Debug.Log($"Range checks at {folder}");
            yield return new WaitForSeconds(.5f);
            yield return Capture(folder, "tee");
            aim = -1;
            StartCoroutine(Play());
            yield return new WaitForSeconds(1.3f);
            yield return Capture(folder, "flight");
            while (flying) yield return null;
            yield return Capture(folder, "landing");
            bool passed = attempts == 1 && Mathf.Abs(totalCarry - 159.9f) < .1f
                && Mathf.Abs(marks[0].x + 2.8f) < .1f;
            Debug.Log($"Range check: {result}");
            SetMode(false);
            Select(model.pins.First(p => p.yd == 175));
            yield return Capture(folder, "pin");
            yield return Play();
            passed &= hits == 1 && attempts == 1 && marks.Count == 1;
            Debug.Log($"Pin check: {result}");
            SetMode(true);
            passed &= attempts == 0 && marks.Count == 0 && Shot.club == "7 iron";
            Debug.Log(passed ? "Range checks passed" : "Range checks failed");
            Application.Quit(passed ? 0 : 1);
        }

        IEnumerator Capture(string folder, string name)
        {
            yield return new WaitForEndOfFrame();
            var frame = new Texture2D(Screen.width, Screen.height, TextureFormat.RGB24, false);
            frame.ReadPixels(new Rect(0, 0, Screen.width, Screen.height), 0, 0);
            File.WriteAllBytes(Path.Combine(folder, name + ".png"), frame.EncodeToPNG());
            Destroy(frame);
        }
    }
}
#endif
