using System.Collections;
using System.Linq;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace SwingScope
{
    public sealed partial class CoveRange
    {
        bool changingScene;
        TourRange tour;

        // Leave the current round, wind, practice results and aim intact behind Tour.
        IEnumerator EnterTour()
        {
            if (changingScene || flying || pending != null || tour)
                yield break;
            changingScene = true;
            yield return SceneManager.LoadSceneAsync("TourRange", LoadSceneMode.Additive);
            var scene = SceneManager.GetSceneByName("TourRange");
            tour = scene.GetRootGameObjects().Select(go => go.GetComponent<TourRange>()).First(t => t != null);
            SceneManager.SetActiveScene(scene);
            world.gameObject.SetActive(false);
            tour.ReturnToGame = () => StartCoroutine(LeaveTour());
            tour.Initialize();
        }

        IEnumerator LeaveTour()
        {
            var scene = tour.gameObject.scene;
            tour.ReturnToGame = null;
            SceneManager.SetActiveScene(gameObject.scene);
            yield return SceneManager.UnloadSceneAsync(scene);
            tour = null;
            world.gameObject.SetActive(true);
            ApplyLight();
            changingScene = false;
        }

        void ApplyLight()
        {
            bool sunset = mode == Mode.Pebble && !daylight;
            RenderSettings.skybox = coastSky;
            RenderSettings.sun = sun;
            sun.transform.rotation = Quaternion.LookRotation(sunset ? new Vector3(.42f, -.52f, .91f)
                                                                    : new Vector3(.86f, -.87f, -.38f));
            sun.color = Tint(sunset ? "#ffcf9c" : "#fff5df");
            Shader.SetGlobalFloat("_Golden", sunset ? 1 : 0);
        }
    }
}
