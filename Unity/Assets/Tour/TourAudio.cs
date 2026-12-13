using UnityEngine;

namespace SwingScope
{
    public sealed partial class TourRange
    {
        AudioSource source;
        AudioClip strike, tap;

        // A short swish, club impact and decaying metallic overtones. No external sound bank.
        void SetupSound()
        {
            gameObject.AddComponent<AudioListener>();
            source = gameObject.AddComponent<AudioSource>();
            strike = Sound(true);
            tap = Sound(false);
        }

        static AudioClip Sound(bool hit)
        {
            const int rate = 44100;
            var data = new float[rate / 2];
            var rng = new System.Random(33);
            float filter = 0;
            for (int i = 0; i < data.Length; i++)
            {
                float t = i / (float)rate, noise = (float)(rng.NextDouble() * 2 - 1);
                filter = filter * .76f + noise * .24f;
                float phase = t * 2 * Mathf.PI;
                data[i] = hit ? .6f * noise * Mathf.Exp(-185 * t) +
                                    .4f * Mathf.Sin(phase * 315) * Mathf.Exp(-64 * t) +
                                    .22f * (Mathf.Sin(phase * 2080) + .56f * Mathf.Sin(phase * 3421)) *
                                        Mathf.Exp(-30 * t) +
                                    .3f * filter * Mathf.Exp(-11 * t)
                              : (.5f * filter + .63f * Mathf.Sin(phase * 149)) * Mathf.Exp(-49 * t);
            }
            var clip = AudioClip.Create(hit ? "Iron" : "Turf", data.Length, 1, rate, false);
            clip.SetData(data, 0);
            return clip;
        }
    }
}
