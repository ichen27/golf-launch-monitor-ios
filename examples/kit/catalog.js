// Refresh with python3 examples/kit/pack.py --update
const pieces = [
  {
    "name": "Putting Green",
    "category": "Ground",
    "description": "Bentgrass · Fine cut with a tight grain.",
    "use": "Tile one square yard at a time, or use its repeating map with the Tour terrain shader.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Putting Green.prefab",
    "views": [
      "kit/views/Putting Green-0.jpg",
      "kit/views/Putting Green-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Surfaces.cs"
    ],
    "dependencies": [
      "CoastalKit/Cut.shader",
      "CoastalKit/Generated/Materials/Putting green.mat",
      "CoastalKit/Generated/Textures/Bentgrass.png"
    ],
    "revision": "2c73fe2026bb",
    "guid": "bc8b57dd3d00c448b9371328521ab298"
  },
  {
    "name": "Fairway",
    "category": "Ground",
    "description": "Ryegrass · Mid-length blades with a directional lay.",
    "use": "Tile one square yard at a time, or use its repeating map with the Tour terrain shader.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Fairway.prefab",
    "views": [
      "kit/views/Fairway-0.jpg",
      "kit/views/Fairway-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Surfaces.cs"
    ],
    "dependencies": [
      "CoastalKit/Cut.shader",
      "CoastalKit/Generated/Materials/Fairway.mat",
      "CoastalKit/Generated/Textures/Ryegrass.png"
    ],
    "revision": "e6fba61d4dd8",
    "guid": "39038366f8a5c4558be9daacea529c64"
  },
  {
    "name": "Rough",
    "category": "Ground",
    "description": "Tall fescue · Mixed straw and green blades.",
    "use": "Tile one square yard at a time, or use its repeating map with the Tour terrain shader.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Rough.prefab",
    "views": [
      "kit/views/Rough-0.jpg",
      "kit/views/Rough-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Surfaces.cs"
    ],
    "dependencies": [
      "CoastalKit/Cut.shader",
      "CoastalKit/Generated/Materials/Rough.mat",
      "CoastalKit/Generated/Textures/Tall fescue.png"
    ],
    "revision": "43496564d5a2",
    "guid": "d9d06cc613a244af69eb67e0c1166511"
  },
  {
    "name": "Raked Sand",
    "category": "Ground",
    "description": "Shell sand · Fine grains and curved rake marks.",
    "use": "Tile one square yard at a time, or use its repeating map with the Tour terrain shader.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Raked Sand.prefab",
    "views": [
      "kit/views/Raked Sand-0.jpg",
      "kit/views/Raked Sand-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Surfaces.cs"
    ],
    "dependencies": [
      "CoastalKit/Cut.shader",
      "CoastalKit/Generated/Materials/Bunker floor.mat",
      "CoastalKit/Generated/Textures/Shell sand.png"
    ],
    "revision": "3c8fb17bdc06",
    "guid": "a55003a5e8c3248afba2d8b69169e8dc"
  },
  {
    "name": "Pot Bunker",
    "category": "Bunkers",
    "description": "Deep bowl with a raised grass lip. Cut an opening in terrain before placing.",
    "use": "Fit the turf collar to the surrounding grade. Add collision and lie rules separately.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Pot Bunker.prefab",
    "views": [
      "kit/views/Pot Bunker-0.jpg",
      "kit/views/Pot Bunker-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Surfaces.cs"
    ],
    "dependencies": [
      "CoastalKit/Cut.shader",
      "CoastalKit/Generated/Materials/Bunker floor.mat",
      "CoastalKit/Generated/Materials/Rough.mat",
      "CoastalKit/Generated/Meshes/Pot Bunker Lip.asset",
      "CoastalKit/Generated/Meshes/Pot Bunker Sand.asset",
      "CoastalKit/Generated/Textures/Shell sand.png",
      "CoastalKit/Generated/Textures/Tall fescue.png"
    ],
    "revision": "5ec715fe2a5b",
    "guid": "02fd17c0ab0d84ed1abacc26476765bc"
  },
  {
    "name": "Crescent Bunker",
    "category": "Bunkers",
    "description": "A sweeping sand face with a separate turf collar. Cut an opening in terrain before placing.",
    "use": "Fit the turf collar to the surrounding grade. Add collision and lie rules separately.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Crescent Bunker.prefab",
    "views": [
      "kit/views/Crescent Bunker-0.jpg",
      "kit/views/Crescent Bunker-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Surfaces.cs"
    ],
    "dependencies": [
      "CoastalKit/Cut.shader",
      "CoastalKit/Generated/Materials/Bunker floor.mat",
      "CoastalKit/Generated/Materials/Rough.mat",
      "CoastalKit/Generated/Meshes/Crescent Bunker Lip.asset",
      "CoastalKit/Generated/Meshes/Crescent Bunker Sand.asset",
      "CoastalKit/Generated/Textures/Shell sand.png",
      "CoastalKit/Generated/Textures/Tall fescue.png"
    ],
    "revision": "f3f059d3c62e",
    "guid": "317d40ce19a6a452b8d6cd05f4a7ee3d"
  },
  {
    "name": "Shore Pine",
    "category": "Trees",
    "description": "Open whorls of needles on a tapered, curved trunk.",
    "use": "Place the root at ground height. Rotate and vary the scale. Keep the crown clear of shots.",
    "baseline": true,
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Shore Pine.prefab",
    "views": [
      "kit/views/Shore Pine-0.jpg",
      "kit/views/Shore Pine-1.jpg"
    ],
    "previous": [
      "kit/views/previous/Shore Pine-0.jpg",
      "kit/views/previous/Shore Pine-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Trees.cs",
      "CoastalKit/Editor/Foliage.cs"
    ],
    "dependencies": [
      "CoastalKit/Bark.jpg",
      "CoastalKit/Generated/Materials/Evergreen.mat",
      "CoastalKit/Generated/Materials/Pine bark.mat",
      "CoastalKit/Generated/Meshes/Shore Pine Crown.asset",
      "CoastalKit/Generated/Meshes/Shore Pine Trunk.asset",
      "CoastalKit/Generated/Textures/Pine sprig.png",
      "CoastalKit/Grove.shader"
    ],
    "revision": "b816c906db7b",
    "guid": "c4e0221be3d94462782274425af42b21"
  },
  {
    "name": "Wind Cypress",
    "category": "Trees",
    "description": "A leaning trunk with staggered forks and flattened fans of foliage.",
    "use": "Place the root at ground height. Rotate and vary the scale. Keep the crown clear of shots.",
    "baseline": true,
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Wind Cypress.prefab",
    "views": [
      "kit/views/Wind Cypress-0.jpg",
      "kit/views/Wind Cypress-1.jpg"
    ],
    "previous": [
      "kit/views/previous/Wind Cypress-0.jpg",
      "kit/views/previous/Wind Cypress-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Trees.cs",
      "CoastalKit/Editor/Foliage.cs"
    ],
    "dependencies": [
      "CoastalKit/Bark.jpg",
      "CoastalKit/Generated/Materials/Cypress fans.mat",
      "CoastalKit/Generated/Materials/Pine bark.mat",
      "CoastalKit/Generated/Meshes/Wind Cypress Crown.asset",
      "CoastalKit/Generated/Meshes/Wind Cypress Trunk.asset",
      "CoastalKit/Generated/Textures/Cypress sprig.png",
      "CoastalKit/Grove.shader"
    ],
    "revision": "38f38d9faca1",
    "guid": "bfa112d2566894b2c9fdaf2c64cf0763"
  },
  {
    "name": "Weeping Willow",
    "category": "Trees",
    "description": "Hanging branchlets with long leaves and a light, open crown.",
    "use": "Place the root at ground height. Rotate and vary the scale. Keep the crown clear of shots.",
    "baseline": true,
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Weeping Willow.prefab",
    "views": [
      "kit/views/Weeping Willow-0.jpg",
      "kit/views/Weeping Willow-1.jpg"
    ],
    "previous": [
      "kit/views/previous/Weeping Willow-0.jpg",
      "kit/views/previous/Weeping Willow-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Trees.cs",
      "CoastalKit/Editor/Foliage.cs"
    ],
    "dependencies": [
      "CoastalKit/Bark.jpg",
      "CoastalKit/Generated/Materials/Pine bark.mat",
      "CoastalKit/Generated/Materials/Willow leaves.mat",
      "CoastalKit/Generated/Meshes/Weeping Willow Crown.asset",
      "CoastalKit/Generated/Meshes/Weeping Willow Trunk.asset",
      "CoastalKit/Generated/Textures/Willow sprig.png",
      "CoastalKit/Grove.shader"
    ],
    "revision": "cf497e17b21c",
    "guid": "63f04669fe3b74113bc4f438a9459fbc"
  },
  {
    "name": "Golden Fescue",
    "category": "Plants",
    "description": "Arching blades and oat-colored seed heads.",
    "use": "Plant several at different angles on rough edges. Keep the short grass open.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Golden Fescue.prefab",
    "views": [
      "kit/views/Golden Fescue-0.jpg",
      "kit/views/Golden Fescue-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Plants.cs"
    ],
    "dependencies": [
      "CoastalKit/Generated/Materials/Meadow.mat",
      "CoastalKit/Generated/Meshes/Golden Fescue Stems.asset",
      "CoastalKit/Grove.shader"
    ],
    "revision": "f46835170b7c",
    "guid": "e28bd1b9b167c42af900dcfa52ba1875"
  },
  {
    "name": "Blue Lupine",
    "category": "Plants",
    "description": "Blue and lavender flower spikes.",
    "use": "Plant several at different angles on rough edges. Keep the short grass open.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Blue Lupine.prefab",
    "views": [
      "kit/views/Blue Lupine-0.jpg",
      "kit/views/Blue Lupine-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Plants.cs"
    ],
    "dependencies": [
      "CoastalKit/Generated/Materials/Meadow.mat",
      "CoastalKit/Generated/Meshes/Blue Lupine Stems.asset",
      "CoastalKit/Grove.shader"
    ],
    "revision": "868a6ba59ea4",
    "guid": "9303fe61174974f139a2d4b3548b7d9e"
  },
  {
    "name": "Dune Broom",
    "category": "Plants",
    "description": "Low golden flowers for the edge of the rough.",
    "use": "Plant several at different angles on rough edges. Keep the short grass open.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Dune Broom.prefab",
    "views": [
      "kit/views/Dune Broom-0.jpg",
      "kit/views/Dune Broom-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Plants.cs"
    ],
    "dependencies": [
      "CoastalKit/Generated/Materials/Meadow.mat",
      "CoastalKit/Generated/Meshes/Dune Broom Stems.asset",
      "CoastalKit/Grove.shader"
    ],
    "revision": "8a310b9c7895",
    "guid": "136935502eeed4935aa495e2cd256e4e"
  },
  {
    "name": "Pacific Sky",
    "category": "Environment",
    "description": "Panoramic dome · Set the camera far clip above 1,500 units.",
    "use": "Parent to the camera at local zero. Set the far clip above 1,500 units.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Pacific Sky.prefab",
    "views": [
      "kit/views/Pacific Sky-0.jpg",
      "kit/views/Pacific Sky-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/KitBuilder.cs"
    ],
    "dependencies": [
      "CoastalKit/Finish.shader",
      "CoastalKit/Generated/Materials/Daylight.mat",
      "CoastalKit/SkyDome.jpg"
    ],
    "revision": "b5ec19a73fea",
    "guid": "b0644c6999456492bb82e42142bdfe4b"
  },
  {
    "name": "Open Water",
    "category": "Environment",
    "description": "Animated swell, ripples and highlights. The coastal range adds surf.",
    "use": "Place at sea level. Use LinksStyle.Sea for the course-specific surf settings.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Open Water.prefab",
    "views": [
      "kit/views/Open Water-0.jpg",
      "kit/views/Open Water-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/KitBuilder.cs"
    ],
    "dependencies": [
      "CoastalKit/Finish.shader",
      "CoastalKit/Generated/Materials/Swell.mat"
    ],
    "revision": "a21b602cfade",
    "guid": "fc9e5b5cebf0640a0aea5ecf3a966d58"
  },
  {
    "name": "Pearl Ball",
    "category": "Equipment",
    "description": "362 modeled dimples · 42.67 mm across from address through rollout.",
    "use": "Set the centre 0.02333 yards above level turf. Scale the parent by 0.9144 in metre scenes.",
    "kind": "Prefab",
    "source": "CoastalKit/Generated/Prefabs/Pearl Ball.prefab",
    "views": [
      "kit/views/Pearl Ball-0.jpg",
      "kit/views/Pearl Ball-1.jpg"
    ],
    "related": [
      "CoastalKit/Editor/Ball.cs"
    ],
    "dependencies": [
      "CoastalKit/Finish.shader",
      "CoastalKit/Generated/Materials/Pearl.mat",
      "CoastalKit/Generated/Meshes/Pearl Ball Shell.asset"
    ],
    "revision": "7e122f42b9c7",
    "guid": "7f9998482f5004301ad5d5eeed19cde6"
  },
  {
    "name": "Tour lighting",
    "category": "Rendering",
    "source": "Tour/LinksStyle.asset",
    "description": "Warm daylight with deeper turf, amber fescue, copper bark and a warm horizon. Sunset has its own lighting.",
    "use": "Set Daylight Warmth on LinksStyle before entering Play mode. Use 0 for the original palette or 1 for warm daylight. Call style.Sunlight with the scene light and sunset flag.",
    "views": [
      "tour/address.png",
      "pebble/unity/first.png"
    ],
    "related": [
      "Tour/LinksStyle.cs",
      "GolfScenes.cs",
      "Resources/PebbleSky.shader",
      "Resources/CoastalLight.hlsl",
      "Tour/Links.shader",
      "CoastalKit/Grove.shader",
      "CoastalKit/Finish.shader"
    ],
    "kind": "Component",
    "revision": "b8dec2b94f9d",
    "guid": "30b0fa8dd9504c2a82356a8e0809f634"
  },
  {
    "name": "Turf and sand shading",
    "category": "Rendering",
    "source": "Tour/Links.shader",
    "description": "A fine double cut on the green, a darker surround and distinct bands from fairway through deep rough into fescue. Distant turf uses filtered grain.",
    "use": "Use LinksStyle.Land with a LinksTerrain mesh. UV2.z extends the distance to maintained ground and UV3 supplies the original signed cuts. Set _GolfBall in scene units for contact shading and the second ryegrass layer.",
    "views": [
      "range/cuts/after/approach.jpg",
      "range/cuts/after/edge.jpg"
    ],
    "related": [
      "Tour/LinksStyle.cs",
      "CoastalKit/Generated/Textures/Ryegrass.png",
      "CoastalKit/Generated/Textures/Bentgrass.png",
      "CoastalKit/Generated/Textures/Tall fescue.png",
      "Tour/Grass.png",
      "Tour/Fescue.jpg",
      "Tour/FescueNormal.jpg",
      "Tour/SandBed.jpg",
      "Tour/SandNormal.jpg"
    ],
    "kind": "Component",
    "revision": "0c2832ca1908",
    "guid": "d24f2f1a5cd84519a47a4f7be4629904"
  },
  {
    "name": "Grass around the ball",
    "category": "Landscapes",
    "source": "CloseGrass.cs",
    "description": "Individual blades near the ball blend into three overlapping layers of clumps on the native range. The outer layer tapers off by 13.2 yards.",
    "use": "Use CoveRange with the half-yard range grid. The fourth texture coordinate identifies each group of stems. Keep the shader fades within the grid margins. The putting green uses filtered grain.",
    "views": [
      "range/distance/after/rough.jpg",
      "range/distance/after/fescue.jpg"
    ],
    "related": [
      "GolfTurf.cs",
      "Tour/LinksTerrain.cs",
      "CoastalKit/Grove.shader"
    ],
    "kind": "Component",
    "revision": "9a931ff61749",
    "guid": "b1323be79ac046b7add56b7807f9def4"
  },
  {
    "name": "Terrain contours",
    "category": "Landscapes",
    "source": "Tour/LinksTerrain.cs",
    "description": "The original cut channels define greens, bunkers and fairways. A separate distance field extends the rough across coarse and fine terrain.",
    "use": "Run npm run unity from course to bake the outlines. Use the corresponding layout and terrain data when building the mesh.",
    "views": [
      "range/unity/flight.png",
      "pebble/unity/first.png"
    ],
    "related": [
      "Resources/LinksRange.bytes",
      "Resources/LinksPins.bytes",
      "Resources/LinksCourse.bytes",
      "CoveModel.cs",
      "PebbleCourse.cs",
      "PebbleWorld.cs"
    ],
    "kind": "Component",
    "revision": "5cd4346807de",
    "guid": "a6c47d86e06e4c42a0792febfabbdd56"
  },
  {
    "name": "Sculpted bunkers",
    "category": "Landscapes",
    "source": "Tour/LinksStyle.cs",
    "description": "Continuous sand faces shaped into the ground. Mapped relief is visual and leaves scoring intact.",
    "use": "Use LinksStyle.Bunker to shape the floor and raised lip. Keep the shader boundary aligned with the same contour.",
    "views": [
      "pebble/unity/seventh-green.png",
      "tour/green.png"
    ],
    "related": [
      "Tour/TourGround.cs",
      "Tour/LinksTerrain.cs",
      "Tour/Links.shader"
    ],
    "kind": "Component",
    "revision": "bd5fae414b9a",
    "guid": "e29a1a6e12c64989acdb6097f50a44d9"
  },
  {
    "name": "Rock shelves",
    "category": "Landscapes",
    "source": "Tour/LinksPlanting.cs",
    "description": "Fractured stone along the waterline and steep banks.",
    "use": "Call Outcrop with a centre and radii. Batch the stones with the rock material and cliff normal map.",
    "views": [
      "pebble/unity/coast-flight.png",
      "range/unity/tour.png"
    ],
    "related": [
      "Tour/Cliff.jpg",
      "Tour/CliffNormal.jpg",
      "CoastalKit/Batch.cs",
      "GolfTurf.cs"
    ],
    "kind": "Component",
    "revision": "24effdf0b537",
    "guid": "9c5d1ea39c59465eb9bff470a650ecb3"
  },
  {
    "name": "Tee grass and scrub",
    "category": "Landscapes",
    "source": "GolfTurf.cs",
    "description": "Short blades at the practice markers and sparse clumps that grow taller and drier toward the outer grass. Woody scrub stays clear of the secondary cut.",
    "use": "Use DressMap for mapped terrain and LinksPlanting.Tuft for small clumps. On the native driving range the local tee and apron determine where rough can grow. Preserve the planting sequence when hiding blades.",
    "views": [
      "range/refinements/after/tee.png",
      "range/refinements/after/wedge.png"
    ],
    "related": [
      "Tour/LinksPlanting.cs",
      "CoastalKit/Batch.cs",
      "CoastalKit/Grove.shader"
    ],
    "kind": "Component",
    "revision": "b467ce74e342",
    "guid": "27571c1a4b2174912abbe04cf3fdb2f0"
  },
  {
    "name": "Woodland groups",
    "category": "Landscapes",
    "source": "CoveGrove.cs",
    "description": "Individual trees near play and lighter distant crowns with wind and shadow detail.",
    "use": "Supply tree anchors and a LinksTerrain. Prioritize detail near the line of play and use grouped meshes at distance.",
    "views": [
      "range/unity/pin.png",
      "pebble/unity/first.png"
    ],
    "related": [
      "CoastalKit/Batch.cs",
      "CoastalKit/Grove.shader",
      "Tour/TourPlanting.cs"
    ],
    "kind": "Component",
    "revision": "4125bcea4c9e",
    "guid": "f213847f850d41ad87d25fbf932ed081"
  },
  {
    "name": "Shoreline surf",
    "category": "Rendering",
    "source": "CoastalKit/Finish.shader",
    "description": "Sheltered pond ripples with darker banks and reflected sky color. Coastal water retains surf and whitecaps.",
    "use": "Use LinksStyle.Sea with the mapped water mesh. Supply shore distance in UV.x. Mark the range pond with 1 in UV.y and leave sea vertices at 0. The sky tint uses the viewing angle and does not reflect nearby objects.",
    "views": [
      "range/refinements/after/pond.png",
      "pebble/unity/sunset.png"
    ],
    "related": [
      "Tour/LinksStyle.cs",
      "Tour/LinksTerrain.cs"
    ],
    "kind": "Component",
    "revision": "2a0e20528572",
    "guid": "096b1c6d98f44768ac3f79b677f08fc6"
  },
  {
    "name": "Flag cloth",
    "category": "Equipment",
    "source": "GolfTurf.cs",
    "description": "Curved mesh with animated folds for pins and range targets.",
    "use": "Create the mesh with FlagCloth.Create. Use GolfScale for the flag and pole dimensions. Apply the finish shader in flag mode.",
    "views": [
      "range/unity/pin-green.png",
      "pebble/unity/green.png"
    ],
    "related": [
      "CoastalKit/Finish.shader",
      "CoveRange.cs",
      "Tour/TourWorld.cs"
    ],
    "kind": "Component",
    "revision": "a3bb62185156",
    "guid": "27571c1a4b2174912abbe04cf3fdb2f0"
  },
  {
    "name": "Green camera",
    "category": "Cameras",
    "source": "GreenView.cs",
    "description": "Full-width inspection with a return to the previous lie and aim.",
    "use": "Use ToggleGreen from CoveRange between shots. FrameGreen follows the approach line. Restore the saved camera when finished.",
    "views": [
      "range/unity/pin-green.png",
      "range/unity/range-green.png"
    ],
    "related": [
      "CoveControls.cs",
      "GolfTurf.cs"
    ],
    "kind": "Component",
    "revision": "12132a9bf963",
    "guid": "0f60975c644b438e802ec8c54e1d46c2"
  },
  {
    "name": "Follow camera",
    "category": "Cameras",
    "source": "Tour/TourWorld.cs",
    "description": "Continuous tee, flight and landing views for Tour Range.",
    "use": "Use TourRange.DrawShot with the shot path and impact sample. The mapped player adapts its own WatchShot to the lie.",
    "views": [
      "tour/follow.png",
      "tour/landing.png"
    ],
    "related": [
      "Tour/TourRange.cs",
      "GolfFlight.cs",
      "PebblePlay.cs"
    ],
    "kind": "Component",
    "revision": "8123b34c1a86",
    "guid": "966b1a55a31a48f9940301f66d6190c3"
  },
  {
    "name": "Overhead course map",
    "category": "Cameras",
    "source": "Tour/LinksMap.cs",
    "description": "A cached view of the playable terrain, water and trees, with separate aiming and shot overlays.",
    "use": "Call Update from LateUpdate with a new key when the layout or light changes. Match the display rectangle to the render aspect. Use Plot and Point for markers and aiming. Release the texture on teardown.",
    "views": [
      "ios/unity/course-flight.jpg",
      "ios/unity/closest-tee.jpg"
    ],
    "related": [
      "GolfTurf.cs",
      "CoveControls.cs",
      "PebbleControls.cs",
      "Tour/TourHud.cs",
      "Tour/Links.shader"
    ],
    "kind": "Component",
    "revision": "c9bb0cc9b7ff",
    "guid": "a4bfc26edee2497fa7b6410213018285"
  },
  {
    "name": "Coastal shrubs and reeds",
    "category": "Plants",
    "source": "Tour/LinksPlanting.cs",
    "description": "Clustered foliage with shaded lower branches and olive or russet tips. Tufts line the practice shore and bunker lips.",
    "use": "Use LinksPlanting.Heath with a foliage batch anchored on terrain. Use Tuft for fine reeds. Match the material to the leaf or grass mesh and leave the landing area clear.",
    "views": [
      "range/unity/tee.png",
      "pebble/unity/eighth.png"
    ],
    "related": [
      "GolfTurf.cs",
      "Tour/TourPlanting.cs",
      "CoastalKit/Batch.cs",
      "CoastalKit/Grove.shader"
    ],
    "kind": "Component",
    "revision": "1b78175ee2d9",
    "guid": "9c5d1ea39c59465eb9bff470a650ecb3"
  },
  {
    "name": "iPhone shot display",
    "category": "Rendering",
    "source": "SwingScopePlayer.cs",
    "description": "Draws a captured, simulated or saved shot in the same Unity scenery and overhead camera as the standalone courses.",
    "use": "Build both scenes with iOS/Tools/build-golf.sh. Open iOS/SwingScope.xcodeproj and run SwingScope. Supply DisplayShot frames from course/display.js with a normalized viewport and the path in metres. This display uses the app for input and scoring.",
    "views": [
      "ios/unity/range-tee.jpg",
      "ios/unity/lab-preview.jpg"
    ],
    "related": [
      "CoveRange.cs",
      "GolfScenes.cs",
      "PebbleWorld.cs",
      "Tour/LinksMap.cs",
      "Editor/CoveBuild.cs"
    ],
    "kind": "Component",
    "revision": "a37c2b84fa42",
    "guid": "4e314b9f708e46e3a5bad05216442ea9"
  },
  {
    "name": "Arc Lab range replay",
    "category": "Rendering",
    "source": "ArcReplay.cs",
    "description": "Synchronized shot comparisons and a stylized 2019 Tiger Woods player in the Web build of the Dimple practice range.",
    "use": "Run bash Unity/build.sh web with the matching Web module. Open the player through Arc Lab and send ShowFrame messages from its 3D replay. The level playing surface preserves the supplied trajectories. The host controls both the camera and the shot clock. Use the v3 player for wood, iron and chip poses. Full wedges use the iron motion. These poses are approximations.",
    "views": [
      "range/unity/arc-address.png",
      "range/unity/arc-flight.png"
    ],
    "related": [
      "ArcGolfer.cs",
      "Editor/Player.bytes",
      "Editor/FinishBuild.cs",
      "CoveRange.cs",
      "CoveControls.cs",
      "GolfTurf.cs",
      "Tour/LinksTerrain.cs",
      "Tour/Links.shader",
      "Editor/CoveBuild.cs",
      "GolfFlight.cs"
    ],
    "kind": "Component",
    "revision": "89f4105331c9",
    "guid": "2caad4dc2a70457abb1e9ce50feb50eb"
  },
  {
    "name": "Arc Lab course explorer",
    "category": "Rendering",
    "source": "ArcReplay.cs",
    "description": "A terrain-following Web camera with a north-up map, distant groves and a projected flag marker over all 18 Pebble Beach holes.",
    "use": "Build the Web player and open #pebble in Arc Lab. Keep pebble-v1 and pebble.png with the runtime files. Send ShowCourse camera positions in metres east, south and above the rendered surface. The v6 player sends arc-pin-view events on the Unity canvas with tee-to-pin measurements in metres. Selecting a hole brings its flag and detailed terrain into view. Tree placement is illustrative. The camera never opens or scores a round.",
    "views": [
      "pebble/unity/arc-map.png",
      "pebble/unity/arc-course.png"
    ],
    "related": [
      "Editor/ArcChart.cs",
      "Plugins/WebGL/ArcPinView.jslib",
      "CoveGrove.cs",
      "Editor/CoveBuild.cs",
      "PebbleCourse.cs",
      "PebbleWorld.cs",
      "GolfScaleValidation.cs",
      "GolfTurf.cs",
      "Tour/LinksTerrain.cs",
      "Tour/Links.shader",
      "CoastalKit/Finish.shader",
      "CoastalKit/Grove.shader"
    ],
    "kind": "Component",
    "revision": "0b4a60a81fb4",
    "guid": "2caad4dc2a70457abb1e9ce50feb50eb"
  },
  {
    "name": "Arc Lab practice maps",
    "category": "Rendering",
    "source": "ArcPracticeChart.cs",
    "description": "Free camera and half-yard charts for the five range greens and ten Closest to Pin targets.",
    "use": "Build the Web player and keep practice-v1, range.png and pins.png with its runtime. Open #range or #pins in Arc Lab. Use ShowCourse with the selected map and one-based target index. Listen for arc-pin-view on the Unity canvas to locate the flag and read distance and rise in metres. Practice layouts are fictional. The separate level range still displays recorded trajectories.",
    "views": [
      "range/unity/arc-range.png",
      "range/unity/arc-pins.png"
    ],
    "related": [
      "ArcReplay.cs",
      "Plugins/WebGL/ArcPinView.jslib",
      "CoastalKit/Grove.shader",
      "Tour/Links.shader",
      "Editor/CoveBuild.cs",
      "CoveModel.cs",
      "CoveRange.cs",
      "CoveGrove.cs",
      "GolfTurf.cs",
      "Tour/LinksTerrain.cs",
      "CoastalKit/Finish.shader",
      "Resources/Cove.json",
      "Resources/LinksPins.bytes",
      "Resources/LinksRange.bytes"
    ],
    "kind": "Component",
    "revision": "feb5754137ed",
    "guid": "dfa5fc6abff2414989184b9c24bcf5ca"
  },
  {
    "name": "2019 held finish",
    "category": "Rendering",
    "source": "Editor/FinishBuild.cs",
    "description": "Static Tiger Woods portrait for the Arc Lab Web range. The camera can orbit the fixed figure.",
    "use": "Build the Web range and select Woods ’19 in Arc Lab. The scene processor reads the unrigged mesh in tenths of a millimetre and converts once from metres to yards. This component is specific to the Web build.",
    "views": [
      "range/unity/finish.png",
      "range/unity/finish-rear.png"
    ],
    "related": [
      "Editor/Finish.bytes",
      "ArcReplay.cs",
      "Editor/CoveBuild.cs",
      "Resources/CoveLit.mat"
    ],
    "kind": "Component",
    "revision": "d517d73f85d3",
    "guid": "a184453150e8f409ea4b6a9c1d7aa364"
  }
];
