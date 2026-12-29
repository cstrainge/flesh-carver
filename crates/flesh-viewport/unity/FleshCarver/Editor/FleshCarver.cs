// Made by Flesh Carver, which replaces this file when it sends a creature with a newer one.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.Animations;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.SceneManagement;

namespace FleshCarver
{
    /// Brings in the creatures that Flesh Carver sends to this project.
    ///
    /// Flesh Carver writes a creature into .FleshCarver/NAME next to Assets, and then a file called
    /// `ready`. This looks for those, takes the creature to Assets/Creatures/NAME and makes its
    /// materials, an Animator Controller and a prefab. The prefab goes into the open scene if it
    /// isn't in there yet. Sending it again updates it where it is.
    ///
    /// The prefab, the materials, the controller and all import settings belong to the artist.
    /// They are made once, and after that only new moves are added.
    [InitializeOnLoad]
    public static class Inbox
    {
        const string Home = "Assets/Creatures";
        /// How often to look for something new, in seconds.
        const double Every = 1;

        /// What Flesh Carver calls its textures, and the material that shows them.
        static (string file, string material)[] Kinds => new[]
        {
            ("skin", "flesh"), ("plate", "bone"), ("eye", "eye"), ("tooth", "tooth"),
        };
        static string[] Shown => new[] { "_color.png", "_normal.png", "_surface.png" };

        [Serializable]
        class Told
        {
            public string[] moves = { };
            public string[] loops = { };
        }

        static Inbox()
        {
            // Unity warns about everything that is static and changes, so this one is not.
            double next = 0;
            EditorApplication.update += () =>
            {
                if (EditorApplication.timeSinceStartup < next)
                    return;
                next = EditorApplication.timeSinceStartup + Every;
                Look();
            };
        }

        static string Box => Path.Combine(Path.GetDirectoryName(Application.dataPath), ".FleshCarver");

        static void Look()
        {
            if (EditorApplication.isPlayingOrWillChangePlaymode || EditorApplication.isCompiling
                || EditorApplication.isUpdating || !Directory.Exists(Box))
                return;
            foreach (var folder in Directory.GetDirectories(Box))
            {
                var ready = Path.Combine(folder, "ready");
                // What was cut off, by closing Unity for example, gets a second chance and no third.
                var again = Path.Combine(folder, "again");
                var isFresh = File.Exists(ready);
                if (!isFresh && !File.Exists(again))
                    continue;
                var told = JsonUtility.FromJson<Told>(File.ReadAllText(isFresh ? ready : again));
                File.Delete(again);
                if (isFresh)
                    File.Move(ready, again);
                var name = Path.GetFileName(folder);
                try
                {
                    Take(folder, name, told);
                }
                catch (Exception error)
                {
                    Debug.LogError($"Flesh Carver: {name} could not be brought in. {error}");
                }
                File.Delete(again);
                // One at a time, so that the editor stays alive in between.
                return;
            }
        }

        static void Take(string from, string name, Told told)
        {
            var home = $"{Home}/{name}";
            var body = $"{home}/{name}.fbx";
            var textures = $"{home}/{name}_textures";
            Directory.CreateDirectory(textures);
            var brought = Path.Combine(from, $"{name}_textures");
            if (Directory.Exists(brought))
            {
                foreach (var file in Directory.GetFiles(brought))
                {
                    if (Shown.Any(shown => file.EndsWith(shown)))
                        File.Copy(file, $"{textures}/{Path.GetFileName(file)}", true);
                    File.Delete(file);
                }
            }
            // Textures and materials first, so that the body finds them.
            AssetDatabase.Refresh();
            var materials = Materials(home, name, textures);

            var brings = Path.Combine(from, $"{name}.fbx");
            if (File.Exists(brings))
            {
                File.Copy(brings, body, true);
                File.Delete(brings);
            }
            AssetDatabase.ImportAsset(body, ImportAssetOptions.ForceUpdate);
            Settle(body, materials, told);

            var prefab = Prefab(home, name, body, Controller(home, name, body, told));
            AssetDatabase.SaveAssets();
            Place(prefab, body, name);
        }

        /// One for each sort of flesh that has textures. Those that are there already stay.
        static Dictionary<string, Material> Materials(string home, string name, string textures)
        {
            var all = new Dictionary<string, Material>();
            foreach (var (file, called) in Kinds)
            {
                var color = Load<Texture2D>($"{textures}/{file}_color.png");
                if (color == null)
                    continue;
                var path = $"{home}/{name}_{called}.mat";
                var material = Load<Material>(path);
                if (material == null)
                {
                    var pipeline = GraphicsSettings.currentRenderPipeline;
                    var shader = pipeline != null ? pipeline.defaultShader : Shader.Find("Standard");
                    material = new Material(shader);
                    Paint(material, color, Load<Texture2D>($"{textures}/{file}_normal.png"),
                        Load<Texture2D>($"{textures}/{file}_surface.png"));
                    AssetDatabase.CreateAsset(material, path);
                }
                all[called] = material;
            }
            return all;
        }

        /// Each of Unity's ways to draw has names of its own for the same things.
        static void Paint(Material material, Texture color, Texture normal, Texture surface)
        {
            Show(material, color, null, "_BaseMap", "_BaseColorMap", "_MainTex");
            // Whatever is on is multiplied with the color.
            foreach (var tint in new[] { "_BaseColor", "_Color" })
                if (material.HasProperty(tint))
                    material.SetColor(tint, Color.white);
            if (normal != null)
            {
                Show(material, normal, "_NORMALMAP", "_BumpMap");
                Show(material, normal, "_NORMALMAP", "_NormalMap");
                if (material.HasProperty("_NormalMap"))
                    material.EnableKeyword("_NORMALMAP_TANGENT_SPACE");
            }
            if (surface != null)
            {
                Show(material, surface, "_MASKMAP", "_MaskMap");
                Show(material, surface, "_OCCLUSIONMAP", "_OcclusionMap");
                Show(material, surface, "_METALLICSPECGLOSSMAP", "_MetallicGlossMap");
                if (material.HasProperty("_MetallicGlossMap"))
                    material.EnableKeyword("_METALLICGLOSSMAP");
                // How smooth it is comes from the picture as it is.
                foreach (var scale in new[] { "_Smoothness", "_GlossMapScale" })
                    if (material.HasProperty(scale))
                        material.SetFloat(scale, 1);
            }
        }

        static void Show(Material material, Texture picture, string keyword, params string[] slots)
        {
            foreach (var slot in slots)
            {
                if (!material.HasProperty(slot))
                    continue;
                material.SetTexture(slot, picture);
                if (keyword != null)
                    material.EnableKeyword(keyword);
            }
        }

        /// Gives the body its materials and the names of its moves. That imports it a second time,
        /// but only if something is new.
        static void Settle(string body, Dictionary<string, Material> materials, Told told)
        {
            var importer = (ModelImporter)AssetImporter.GetAtPath(body);
            var isNew = false;
            var known = importer.GetExternalObjectMap();
            foreach (var pair in materials)
            {
                var id = new AssetImporter.SourceAssetIdentifier(typeof(Material), pair.Key);
                if (known.TryGetValue(id, out var there) && there != null)
                    continue;
                importer.AddRemap(id, pair.Value);
                isNew = true;
            }
            // An artist may have cut a move in pieces or changed how it goes on.
            var before = importer.clipAnimations;
            var clips = new List<ModelImporterClipAnimation>();
            foreach (var fresh in importer.defaultClipAnimations)
            {
                var own = before.Where(clip => clip.takeName == fresh.takeName).ToArray();
                if (own.Length == 0)
                {
                    fresh.name = fresh.takeName;
                    fresh.loopTime = told.loops.Contains(fresh.takeName);
                    clips.Add(fresh);
                    isNew = true;
                }
                else if (own.Length == 1
                    && (own[0].firstFrame != fresh.firstFrame || own[0].lastFrame != fresh.lastFrame))
                {
                    // It got longer or shorter in Flesh Carver.
                    own[0].firstFrame = fresh.firstFrame;
                    own[0].lastFrame = fresh.lastFrame;
                    isNew = true;
                }
                clips.AddRange(own);
            }
            if (!isNew && clips.Count == before.Length)
                return;
            importer.clipAnimations = clips.ToArray();
            importer.SaveAndReimport();
        }

        /// Plays the first move, and knows all others.
        static AnimatorController Controller(string home, string name, string body, Told told)
        {
            var clips = AssetDatabase.LoadAllAssetsAtPath(body).OfType<AnimationClip>()
                .Where(clip => !clip.name.StartsWith("__preview__"))
                .OrderBy(clip => Array.IndexOf(told.moves, clip.name)).ToArray();
            var path = $"{home}/{name}.controller";
            var controller = Load<AnimatorController>(path);
            if (controller == null)
            {
                if (clips.Length == 0)
                    return null;
                controller = AnimatorController.CreateAnimatorControllerAtPath(path);
            }
            foreach (var clip in clips)
                if (!controller.animationClips.Contains(clip))
                    controller.AddMotion(clip);
            return controller;
        }

        /// It stands on the .fbx, so whatever changes in there changes in here.
        static GameObject Prefab(string home, string name, string body, AnimatorController controller)
        {
            var path = $"{home}/{name}.prefab";
            var there = Load<GameObject>(path);
            // One that came without moves at first gets them now.
            var lacksMoves = there != null && controller != null
                && there.TryGetComponent<Animator>(out var old)
                && old.runtimeAnimatorController == null;
            if (there != null && !lacksMoves)
                return there;
            var one = (GameObject)PrefabUtility.InstantiatePrefab(there != null ? there : Load<GameObject>(body));
            try
            {
                if (!one.TryGetComponent<Animator>(out var animator))
                    animator = one.AddComponent<Animator>();
                animator.runtimeAnimatorController = controller;
                if (there == null)
                    return PrefabUtility.SaveAsPrefabAsset(one, path);
                PrefabUtility.ApplyPrefabInstance(one, InteractionMode.AutomatedAction);
                return there;
            }
            finally
            {
                UnityEngine.Object.DestroyImmediate(one);
            }
        }

        /// Puts it into the open scene, unless it is in one that is open.
        static void Place(GameObject prefab, string body, string name)
        {
            var path = AssetDatabase.GetAssetPath(prefab);
            for (var i = 0; i < SceneManager.sceneCount; i++)
            {
                var scene = SceneManager.GetSceneAt(i);
                if (!scene.isLoaded)
                    continue;
                var all = scene.GetRootGameObjects()
                    .SelectMany(top => top.GetComponentsInChildren<Transform>(true));
                foreach (var one in all)
                {
                    if (!PrefabUtility.IsAnyPrefabInstanceRoot(one.gameObject))
                        continue;
                    var from = PrefabUtility.GetPrefabAssetPathOfNearestInstanceRoot(one.gameObject);
                    if (from == path || from == body)
                    {
                        Debug.Log($"Flesh Carver: {name} is up to date.", one.gameObject);
                        return;
                    }
                }
            }
            var into = SceneManager.GetActiveScene();
            var made = (GameObject)PrefabUtility.InstantiatePrefab(prefab, into);
            Stand(made.transform);
            Undo.RegisterCreatedObjectUndo(made, $"Add {name}");
            EditorSceneManager.MarkSceneDirty(into);
            Selection.activeGameObject = made;
            Debug.Log($"Flesh Carver: {name} is in the scene.", made);
        }

        /// On the ground that the view looks at, facing the viewer.
        static void Stand(Transform one)
        {
            var view = SceneView.lastActiveSceneView;
            if (view == null || view.camera == null)
                return;
            var eye = view.camera.transform;
            var ray = new Ray(eye.position, eye.forward);
            var spot = new Vector3(view.pivot.x, 0, view.pivot.z);
            if (Physics.Raycast(ray, out var hit, 200) && hit.normal.y > 0.5f)
                spot = hit.point;
            else if (new Plane(Vector3.up, Vector3.zero).Raycast(ray, out var way) && way < 200)
                spot = ray.GetPoint(way);
            one.position = spot;
            var toViewer = Vector3.ProjectOnPlane(eye.position - spot, Vector3.up);
            if (toViewer.sqrMagnitude > 0.0001f)
                one.rotation = Quaternion.LookRotation(toViewer);
            StepAside(one);
        }

        /// Moves it to the side until it stands in nothing, or leaves it if there is no room.
        static void StepAside(Transform one)
        {
            var own = one.GetComponentsInChildren<Renderer>();
            if (own.Length == 0)
                return;
            var box = own[0].bounds;
            foreach (var part in own)
                box.Encapsulate(part.bounds);
            var size = Mathf.Max(box.size.x, box.size.z);
            // The floor is below it, and what is many times larger is a room or a landscape.
            bool IsInTheWay(Bounds other) => other.max.y > box.min.y + 0.1f * box.size.y
                && other.min.y < box.max.y
                && Mathf.Max(other.size.x, other.size.z) < 10 * size;
            var others = new List<Bounds>();
            for (var i = 0; i < SceneManager.sceneCount; i++)
            {
                var scene = SceneManager.GetSceneAt(i);
                if (!scene.isLoaded)
                    continue;
                others.AddRange(scene.GetRootGameObjects()
                    .SelectMany(top => top.GetComponentsInChildren<Renderer>())
                    .Where(other => !other.transform.IsChildOf(one))
                    .Select(other => other.bounds).Where(IsInTheWay));
            }
            for (var step = 0; step <= 40; step++)
            {
                // Right, left, further right and so on.
                var side = (step + 1) / 2 * (step % 2 == 0 ? -0.25f : 0.25f) * size;
                var there = new Bounds(box.center + one.right * side, box.size);
                if (others.Any(other => other.Intersects(there)))
                    continue;
                one.position += one.right * side;
                return;
            }
        }

        internal static bool IsOurs(string path)
        {
            // Assets/Creatures/NAME/NAME.fbx and Assets/Creatures/NAME/NAME_textures/skin_color.png
            var parts = path.Split('/');
            if (parts.Length < 4 || !path.StartsWith(Home + "/"))
                return false;
            return parts.Length == 4 && parts[3] == parts[2] + ".fbx"
                || parts.Length == 5 && parts[3] == parts[2] + "_textures"
                && Shown.Any(shown => path.EndsWith(shown));
        }

        static T Load<T>(string path) where T : UnityEngine.Object
        {
            return AssetDatabase.LoadAssetAtPath<T>(path);
        }
    }

    /// How Unity reads what we send. Only the first time, because after that the settings are the
    /// artist's.
    class Reading : AssetPostprocessor
    {
        void OnPreprocessTexture()
        {
            if (!assetImporter.importSettingsMissing || !Inbox.IsOurs(assetPath))
                return;
            var importer = (TextureImporter)assetImporter;
            importer.maxTextureSize = 8192;
            if (assetPath.EndsWith("_normal.png"))
                importer.textureType = TextureImporterType.NormalMap;
            else if (assetPath.EndsWith("_surface.png"))
            {
                importer.sRGBTexture = false;
                importer.alphaIsTransparency = false;
            }
        }

        void OnPreprocessModel()
        {
            if (!assetImporter.importSettingsMissing || !Inbox.IsOurs(assetPath))
                return;
            var importer = (ModelImporter)assetImporter;
            importer.importCameras = false;
            importer.importLights = false;
            importer.animationType = ModelImporterAnimationType.Generic;
            importer.importBlendShapes = true;
            importer.importBlendShapeNormals = ModelImporterNormals.Import;
            importer.importNormals = ModelImporterNormals.Import;
            // The flesh between two joints follows more bones than the four that are usual.
            importer.skinWeights = ModelImporterSkinWeights.Custom;
            importer.maxBonesPerVertex = 8;
        }
    }
}
