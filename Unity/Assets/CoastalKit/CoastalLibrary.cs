using UnityEngine;
namespace SwingScope.Coastal
{
    public sealed class CoastalLibrary : ScriptableObject
    {
        public Texture2D green, fairway, rough, sand, needles;
        public GameObject greenTile, fairwayTile, roughTile, sandTile;
        public GameObject pot, crescent, pine, cypress, willow, fescue, lupine, broom;
        public GameObject sky, ocean, ball;
        public GameObject[] Items =>
            new[] { greenTile, fairwayTile, roughTile, sandTile, pot, crescent, pine, cypress,
                    willow,    fescue,      lupine,    broom,    sky, ocean,    ball };
    }
}
