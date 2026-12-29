"""Drops an export into Unreal the way an artist would, and writes down what arrived.

Nothing is set for the import, because an artist does not set anything either. Make the files
first, and then run this in any project while its editor is closed:

    flesh-carver export tests/unreal/test_hound.flesh --unreal --out FOLDER/test_hound.fbx
    UnrealEditor-Cmd.exe Project.uproject -EnablePlugins=PythonScriptPlugin \\
        -run=pythonscript -script="check_import.py FOLDER"

What an .fbx can't say to Unreal is how rough a creature is, so the lines about `orm` textures are
expected here. `--send-to` instead of `--unreal --out` sets that up too.

It imports every .fbx in the folder, each into a place of its own in the project under
Content/FleshCarver/Test, and saves them there to look at. It changes nothing else in the
project, and says so in the report if Unreal did. A second run starts these places over.

It writes `report.json` and `report.txt` next to the files. For the test creature it also says
what is wrong.
In an editor that is open already, set FLESH_CARVER_FILES to the folder and run the file.
"""

import json
import os
import sys
import traceback

import unreal

# All that is imported goes in here, and nothing outside of it is saved.
HOME = "/Game/FleshCarver/Test/"

# What the test creature has, in centimeters. It is 71 high, and 147 from nose to tail.
HOUND = {
    "bones": 45,
    "root": "root",
    "lods": 3,
    "morphs": 25,
    "materials": 4,
    "height": 70.9,
    "length": 147.4,
    # And how many seconds they take.
    "clips": {"test_hound_look": 2.0, "test_hound_paw": 1.0},
}


def ask(question, *more):
    """The answer, or why there is none. Unreal moves things around between versions."""
    try:
        return question(*more)
    except Exception as error:
        return "could not ask: %s" % str(error).splitlines()[0]


def name(thing):
    return thing.get_name() if thing else None


def everything():
    """The path of each asset that belongs to the project."""
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    registry.search_all_assets(True)
    found = registry.get_assets_by_path("/Game", recursive=True)
    return {str(one.package_name) for one in found}


def unsaved():
    """What was changed and not saved, levels too."""
    files = unreal.EditorLoadingAndSavingUtils
    changed = list(files.get_dirty_content_packages()) + list(files.get_dirty_map_packages())
    return {one.get_name() for one in changed}


def strays(before, after):
    """What is new in `after` and not in our own place, or why that is not known."""
    for one in (before, after):
        if isinstance(one, str):
            return [one]
    return sorted(one for one in after ^ before if not (one + "/").startswith(HOME))


def look_at_material(material):
    if not material:
        return "none"
    library = unreal.MaterialEditingLibrary
    found = {"name": name(material), "class": material.get_class().get_name()}
    if isinstance(material, unreal.MaterialInstanceConstant):
        found["parent"] = ask(lambda: material.get_editor_property("parent").get_path_name())
        names = ask(library.get_texture_parameter_names, material)
        found["textures"] = {}
        for one in names if not isinstance(names, str) else []:
            texture = ask(library.get_material_instance_texture_parameter_value, material, one)
            found["textures"][str(one)] = texture if isinstance(texture, str) else name(texture)
        found["numbers"] = ask(
            lambda: {
                str(one): library.get_material_instance_scalar_parameter_value(material, one)
                for one in library.get_scalar_parameter_names(material)
            }
        )
    else:
        found["textures"] = ask(lambda: [name(t) for t in library.get_used_textures(material)])
    found["shading"] = ask(
        lambda: str(material.get_base_material().get_editor_property("shading_model"))
    )
    return found


def look_at_texture(texture):
    def get(what):
        return ask(lambda: str(texture.get_editor_property(what)))

    return {
        "size": ask(lambda: [texture.blueprint_get_size_x(), texture.blueprint_get_size_y()]),
        "srgb": get("srgb"),
        "compression": get("compression_settings"),
        "green_is_flipped": get("flip_green_channel"),
    }


def look_at_mesh(mesh):
    editor = unreal.get_editor_subsystem(unreal.SkeletalMeshEditorSubsystem)
    lods = ask(editor.get_lod_count, mesh)
    skeleton = ask(mesh.get_editor_property, "skeleton")
    found = {"lods": lods, "skeleton": skeleton if isinstance(skeleton, str) else name(skeleton)}
    if isinstance(lods, int):
        found["points"] = [ask(editor.get_num_verts, mesh, i) for i in range(lods)]
        found["sections"] = [ask(editor.get_num_sections, mesh, i) for i in range(lods)]
        found["builds"] = [
            ask(lambda i=i: str(editor.get_lod_build_settings(mesh, i).export_text()))
            for i in range(lods)
        ]
    found["morphs"] = ask(lambda: [str(m) for m in mesh.get_all_morph_target_names()])
    found["materials"] = ask(
        lambda: [
            {
                "slot": str(slot.get_editor_property("material_slot_name")),
                "material": look_at_material(slot.get_editor_property("material_interface")),
            }
            for slot in mesh.get_editor_property("materials")
        ]
    )

    def size():
        bounds = mesh.get_bounds()
        half, middle = bounds.box_extent, bounds.origin
        return {
            "x": [middle.x - half.x, middle.x + half.x],
            "y": [middle.y - half.y, middle.y + half.y],
            "z": [middle.z - half.z, middle.z + half.z],
        }

    found["size"] = ask(size)
    found["physics"] = ask(lambda: name(mesh.get_editor_property("physics_asset")))

    def bones():
        library = unreal.AnimPoseExtensions
        pose = library.get_reference_pose(mesh.get_editor_property("skeleton"))
        names = library.get_bone_names(pose)

        def place(bone):
            at = library.get_bone_pose(pose, bone, unreal.AnimPoseSpaces.WORLD)
            turn = at.rotation.rotator()
            return {
                "at": [round(v, 2) for v in at.translation.to_tuple()],
                "turned": [round(v, 2) for v in (turn.roll, turn.pitch, turn.yaw)],
                "scale": [round(v, 4) for v in at.scale3d.to_tuple()],
            }

        return {str(bone): place(bone) for bone in names}

    found["bones"] = ask(bones)
    return found


def look_at_clip(clip):
    library = unreal.AnimationLibrary
    skeleton = ask(clip.get_editor_property, "skeleton")
    return {
        "seconds": ask(library.get_sequence_length, clip),
        "frames": ask(library.get_num_frames, clip),
        "skeleton": skeleton if isinstance(skeleton, str) else name(skeleton),
        "curves": ask(
            lambda: [
                str(curve)
                for curve in library.get_animation_curve_names(
                    clip, unreal.RawCurveTrackTypes.RCT_FLOAT
                )
            ]
        ),
    }


def drop(path, place):
    """Imports a file with whatever this editor does by default."""
    library = unreal.EditorAssetLibrary
    if library.does_directory_exist(place):
        library.delete_directory(place)
    task = unreal.AssetImportTask()
    task.set_editor_property("filename", path)
    task.set_editor_property("destination_path", place)
    task.set_editor_property("automated", True)
    task.set_editor_property("replace_existing", True)
    task.set_editor_property("save", False)
    ask(task.set_editor_property, "async_", False)
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    library.save_directory(place, only_if_is_dirty=False, recursive=True)

    found = {"assets": {}, "meshes": {}, "clips": {}, "textures": {}}
    for one in library.list_assets(place, recursive=True):
        asset = library.load_asset(one)
        if not asset:
            continue
        found["assets"][asset.get_path_name()] = asset.get_class().get_name()
        if isinstance(asset, unreal.SkeletalMesh):
            found["meshes"][name(asset)] = look_at_mesh(asset)
        elif isinstance(asset, unreal.AnimSequence):
            found["clips"][name(asset)] = look_at_clip(asset)
        elif isinstance(asset, unreal.Texture2D):
            found["textures"][name(asset)] = look_at_texture(asset)
    return found


def compare(found):
    """What is not as it should be with the test creature, in words."""
    wrong = []

    def expect(what, got, wanted):
        if got != wanted:
            wrong.append("%s: %r instead of %r" % (what, got, wanted))

    expect("meshes", len(found["meshes"]), 1)
    for mesh in found["meshes"].values():
        expect("levels of detail", mesh["lods"], HOUND["lods"])
        for what in ("morphs", "materials"):
            got = mesh[what]
            expect(what, got if isinstance(got, str) else len(got), HOUND[what])
        bones = mesh["bones"]
        if isinstance(bones, dict):
            expect("bones", len(bones), HOUND["bones"])
            root = bones.get(HOUND["root"])
            if not root:
                wrong.append("no bone called %s" % HOUND["root"])
            else:
                if any(abs(v) > 0.1 for v in root["at"] + root["turned"]):
                    wrong.append("the root is not at rest: %r" % root)
                if any(abs(v - 1) > 1e-3 for v in root["scale"]):
                    wrong.append("the root is scaled: %r" % root["scale"])
        else:
            wrong.append("bones: %s" % bones)
        size = mesh["size"]
        if isinstance(size, dict):
            low, high = size["z"]
            # The bounds may have some room to spare.
            if abs(high - low - HOUND["height"]) > 0.1 * HOUND["height"]:
                wrong.append("it is %.1f high instead of %.1f" % (high - low, HOUND["height"]))
            if abs(low) > 0.1 * HOUND["height"]:
                wrong.append("its feet are at %.1f and not on the ground" % low)
            long = size["y"][1] - size["y"][0]
            if abs(long - HOUND["length"]) > 0.1 * HOUND["length"]:
                wrong.append("it is %.1f long instead of %.1f" % (long, HOUND["length"]))
        materials = mesh["materials"]
        for slot in materials if isinstance(materials, list) else []:
            material = slot["material"]
            textures = material.get("textures") if isinstance(material, dict) else None
            used = list(textures.values()) if isinstance(textures, dict) else textures or []
            for shows in ("color", "normal", "orm"):
                # Eyes and teeth are smooth.
                if shows == "normal" and not any(k in slot["slot"] for k in ("flesh", "bone")):
                    continue
                # The underscore matters: "normal" has an "orm" in it.
                if not any(str(one).endswith("_" + shows) for one in used):
                    wrong.append("%s does not show its %s texture" % (slot["slot"], shows))
    clips = found["clips"]
    for clip, long in HOUND["clips"].items():
        ours = [one for own, one in clips.items() if clip in own]
        if not ours:
            wrong.append("no move called %s, only %r" % (clip, list(clips)))
        for one in ours:
            seconds = one["seconds"]
            if isinstance(seconds, str) or abs(seconds - long) > 0.05:
                wrong.append("%s takes %s seconds" % (clip, seconds))
            # Its head is still while it paws, but its muscles bulge.
            if isinstance(one["curves"], str) or not one["curves"]:
                wrong.append("no shapes play in %s: %s" % (clip, one["curves"]))
    if len(clips) > len(HOUND["clips"]):
        wrong.append("more moves than there should be: %r" % list(clips))
    for own, texture in found["textures"].items():
        is_color = "color" in own or "translucency" in own
        if texture["srgb"] != str(is_color):
            wrong.append("%s has sRGB %s" % (own, texture["srgb"]))
    return wrong


def main():
    given = [one for one in sys.argv[1:] if os.path.isdir(one)]
    here = os.path.dirname(os.path.abspath(__file__))
    folder = given[0] if given else os.environ.get("FLESH_CARVER_FILES", here)
    report = {"unreal": unreal.SystemLibrary.get_engine_version(), "files": {}}
    lines = ["Unreal %s" % report["unreal"]]
    before = ask(everything), ask(unsaved)
    for file in sorted(os.listdir(folder)):
        if not file.lower().endswith(".fbx"):
            continue
        place = HOME + "".join(c if c.isalnum() else "_" for c in file)
        try:
            found = drop(os.path.join(folder, file), place)
            if file.startswith("test_hound"):
                found["wrong"] = compare(found)
        except Exception:
            found = {"wrong": [traceback.format_exc()]}
        report["files"][file] = found
        lines.append("")
        lines.append("%s: %d assets" % (file, len(found.get("assets", []))))
        lines += ["  - " + one for one in found.get("wrong", [])] or ["  nothing wrong"]
    after = ask(everything), ask(unsaved)
    report["outside"] = [strays(*both) for both in zip(before, after)]
    lines.append("")
    lines.append("outside of %s: " % HOME)
    kinds = ("added or gone", "changed, but not saved")
    for kind, some in zip(kinds, report["outside"]):
        lines.append("  %s: %s" % (kind, ", ".join(some) or "nothing"))
    with open(os.path.join(folder, "report.json"), "w") as to:
        json.dump(report, to, indent=1, default=str)
    with open(os.path.join(folder, "report.txt"), "w") as to:
        to.write("\n".join(lines) + "\n")
    for line in lines:
        unreal.log(line)


main()
