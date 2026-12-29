"""Brings in the creatures that Flesh Carver sends to this project.

Flesh Carver writes a creature into Saved/FleshCarver/NAME, and a file called `ready` last. This
looks for those, imports the creature into Content/FleshCarver/NAME, sets up its materials, and
puts it in the open level, in front of the camera, if it isn't in there yet. Sending it again
updates it where it is, with its moves. Nothing outside of Content/FleshCarver is changed but that
level, which is not saved.

A project that Flesh Carver just made has no level yet. That one gets a level with a floor and a
sky, which is saved with the creature in it and opens from then on.
"""

import json
import math
import os
import time
import traceback

import unreal

HOME = "/Game/FleshCarver"
SHARED = HOME + "/Shared"
# How often to look for something new, in seconds.
EVERY = 1.0
# The level of a project that Flesh Carver made, and what it starts from: the Basic one, or
# the one that new projects have otherwise.
LEVEL = "/Game/Main"
STARTS = ["/Engine/Maps/Templates/Template_Default", "/Engine/Maps/Templates/OpenWorld"]

# What each material of a creature shows: the textures that are called like this after its name.
SURFACES = {
    "flesh": {"color": "skin_color", "normal": "skin_normal", "orm": "skin_orm",
              "subsurface": "skin_subsurface"},
    "bone": {"color": "plate_color", "normal": "plate_normal", "orm": "plate_orm"},
    "eye": {"color": "eye_color", "orm": "eye_orm"},
    "tooth": {"color": "tooth_color", "orm": "tooth_orm"},
    "hair": {"color": "hair_color", "normal": "hair_normal", "opacity": "hair_opacity"},
}

_ticker = None
_next = 0.0


def inbox():
    saved = unreal.Paths.convert_relative_path_to_full(unreal.Paths.project_saved_dir())
    return os.path.join(saved, "FleshCarver")


def start():
    global _ticker
    if _ticker is None and not unreal.SystemLibrary.is_unattended():
        _ticker = unreal.register_slate_post_tick_callback(_tick)


def _tick(_):
    global _next
    now = time.monotonic()
    if now < _next:
        return
    _next = now + EVERY
    # Assets can't change while a game is played in the editor. It stays in the inbox.
    if unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).is_in_play_in_editor():
        return
    receive()


def receive():
    """Brings in everything that waits. Returns the names."""
    folder = inbox()
    done = []
    is_new = os.path.isfile(os.path.join(folder, "new")) and first_level(folder)
    for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
        flag = os.path.join(folder, name, "ready")
        if not os.path.isfile(flag):
            continue
        with open(flag, encoding="utf-8") as file:
            told = file.read()
        # Before anything else, or what fails would be tried again every second.
        os.remove(flag)
        try:
            bring(name, os.path.join(folder, name), json.loads(told or "{}").get("moves", []))
            done.append(name)
            unreal.log("Flesh Carver: %s is here" % name)
            if is_new:
                show(name)
        except Exception:
            unreal.log_error("Flesh Carver: %s did not make it\n%s" % (name, traceback.format_exc()))
    return done


def first_level(folder):
    """Gives a new project its level. Returns whether that worked. If not, the creature goes into
    whatever is open."""
    os.remove(os.path.join(folder, "new"))
    levels = unreal.get_editor_subsystem(unreal.LevelEditorSubsystem)
    if unreal.EditorAssetLibrary.does_asset_exist(LEVEL):
        return False
    if not any(levels.new_level_from_template(LEVEL, start) for start in STARTS):
        unreal.log_warning("Flesh Carver: there is no level to start from")
        return False
    config = unreal.Paths.convert_relative_path_to_full(unreal.Paths.project_config_dir())
    with open(os.path.join(config, "DefaultEngine.ini"), "a", encoding="utf-8") as file:
        file.write("\n[/Script/EngineSettings.GameMapsSettings]\n")
        file.write("EditorStartupMap=%s\nGameDefaultMap=%s\n" % (LEVEL, LEVEL))
    # The floor is around the origin, and the creature goes where the camera looks.
    eye, spot = unreal.Vector(0.0, 600.0, 300.0), unreal.Vector(0.0, 0.0, 0.0)
    turn = unreal.MathLibrary.find_look_at_rotation(eye, spot)
    unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem).set_level_viewport_camera_info(eye, turn)
    return True


def show(name):
    """Turns the camera to a creature, and saves the level with it."""
    try:
        actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
        for actor in actors.get_all_level_actors():
            if actor.get_actor_label() == name:
                middle, half = actor.get_actor_bounds(False)
                # Creatures look along y. A bit from the side shows more of one.
                ahead = actor.get_actor_right_vector() + actor.get_actor_forward_vector() * 0.6
                eye = middle + ahead * (2.2 * half.length()) + unreal.Vector(0.0, 0.0, 0.5 * half.length())
                turn = unreal.MathLibrary.find_look_at_rotation(eye, middle)
                editor = unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem)
                editor.set_level_viewport_camera_info(eye, turn)
                break
    except Exception:
        unreal.log_warning("Flesh Carver: the camera stays where it is\n%s" % traceback.format_exc())
    unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).save_current_level()


def bring(name, folder, moves):
    """`moves` is what its moves are called."""
    place = "%s/%s" % (HOME, name)
    with unreal.ScopedSlowTask(5, "Bringing in %s" % name) as task:
        task.make_dialog(False)
        task.enter_progress_frame(1, "Reading textures")
        textures = import_textures(name, folder, place + "/Textures")
        task.enter_progress_frame(1, "Building the creature")
        is_new = not of_class(place, unreal.SkeletalMesh)
        run_imports([import_task(os.path.join(folder, name + ".fbx"), place)])
        task.enter_progress_frame(1, "Setting up materials")
        meshes = of_class(place, unreal.SkeletalMesh)
        if not meshes:
            raise RuntimeError("Unreal made no skeletal mesh from it")
        mesh = meshes[0]
        dress(name, mesh, textures, place + "/Materials")
        task.enter_progress_frame(1, "Bringing its moves")
        try:
            if is_new:
                name_moves(name, place, moves)
            else:
                bring_moves(folder, moves)
        except Exception:
            unreal.log_warning("Flesh Carver: %s has its old moves\n%s" % (name, traceback.format_exc()))
        task.enter_progress_frame(1, "Putting it in the level")
        clips = of_class(place, unreal.AnimSequence)
        # The first one that it has.
        clips.sort(key=lambda clip: (moves + [clip.get_name()]).index(clip.get_name()))
        try:
            put_in_level(name, mesh, clips[0] if clips else None)
        except Exception:
            # It is in the Content Browser all the same.
            unreal.log_warning("Flesh Carver: %s is not in the level\n%s" % (name, traceback.format_exc()))
    unreal.EditorAssetLibrary.save_directory(place, only_if_is_dirty=True, recursive=True)
    unreal.EditorAssetLibrary.save_directory(SHARED, only_if_is_dirty=True, recursive=True)


def import_task(path, place):
    task = unreal.AssetImportTask()
    task.set_editor_property("filename", path)
    task.set_editor_property("destination_path", place)
    # No windows, and the same assets again if they are there already.
    task.set_editor_property("automated", True)
    task.set_editor_property("replace_existing", True)
    task.set_editor_property("save", False)
    return task


def run_imports(tasks):
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks(tasks)


def of_class(place, kind):
    library = unreal.EditorAssetLibrary
    assets = [library.load_asset(one) for one in library.list_assets(place, recursive=True)]
    return [one for one in assets if isinstance(one, kind)]


def import_textures(name, folder, place):
    """The textures that materials need, by what their files are called after the creature."""
    used = sorted({shown for surface in SURFACES.values() for shown in surface.values()})
    files = os.path.join(folder, name + "_textures")
    path = lambda shown: os.path.join(files, "%s_%s.png" % (name, shown))
    used = [shown for shown in used if os.path.isfile(path(shown))]
    run_imports([import_task(path(shown), place) for shown in used])
    found = {}
    for shown in used:
        texture = unreal.EditorAssetLibrary.load_asset("%s/%s_%s" % (place, name, shown))
        if not texture:
            continue
        kind = shown.split("_")[-1]
        settings = unreal.TextureCompressionSettings
        texture.set_editor_property("srgb", kind == "color")
        if kind == "normal":
            texture.set_editor_property("compression_settings", settings.TC_NORMALMAP)
        elif kind != "color":
            texture.set_editor_property("compression_settings", settings.TC_MASKS)
        found[shown] = texture
    return found


def name_moves(name, place, moves):
    """Unreal calls a move after the file if it is the only one, and not what the artist did."""
    if len(moves) != 1:
        return
    library = unreal.EditorAssetLibrary
    given, wanted = "%s/%s_Anim" % (place, name), "%s/%s" % (place, moves[0])
    if library.does_asset_exist(given) and not library.does_asset_exist(wanted):
        library.rename_asset(given, wanted)


def bring_moves(folder, names):
    """Brings the moves of a creature up to date, each as a clip with its final name. `folder`
    holds NAME.fbx.

    A second import only refreshes the mesh, and Unreal ignores new or changed moves. So they are
    imported by themselves here, next to the creature, and go from there into its clips. A clip
    that is there already gets new keys and stays the same asset, with the notifies and curves
    that an artist added, and with everything that uses it. A clip whose move is gone stays."""
    name = os.path.basename(folder)
    place = "%s/%s" % (HOME, name)
    incoming = place + "/Incoming"
    library = unreal.EditorAssetLibrary
    skeleton = of_class(place, unreal.SkeletalMesh)[0].get_editor_property("skeleton")
    if library.does_directory_exist(incoming):
        library.delete_directory(incoming)
    clips = {clip.get_name(): clip for clip in of_class(place, unreal.AnimSequence)}
    if not names:
        return []

    pipeline = unreal.InterchangeGenericAssetsPipeline()
    both = pipeline.get_editor_property("common_skeletal_meshes_and_animations_properties")
    both.set_editor_property("import_only_animations", True)
    both.set_editor_property("skeleton", skeleton)
    stack = unreal.InterchangePipelineStackOverride()
    stack.add_pipeline(pipeline)
    task = import_task(os.path.join(folder, name + ".fbx"), incoming)
    task.set_editor_property("options", stack)
    run_imports([task])

    # Unreal puts the file's name in front of a move's, or calls the only one NAME_Anim.
    came = {clip.get_name(): clip for clip in of_class(incoming, unreal.AnimSequence)}
    if len(names) == 1 and len(came) == 1:
        came = {names[0]: next(iter(came.values()))}
    done = []
    for called in names:
        new = came.get(called) or came.get(name + called)
        if not new:
            unreal.log_warning("Flesh Carver: the move %s did not come along" % called)
            continue
        # The first import of a creature has made clips of its own, with Unreal's names.
        raw = clips.get(name + called) or (clips.get(name + "_Anim") if len(names) == 1 else None)
        if called not in clips and raw:
            library.rename_loaded_asset(raw, "%s/%s" % (place, called))
            clips[called] = raw
        if called in clips:
            copy_move(new, clips[called])
        else:
            library.rename_loaded_asset(new, "%s/%s" % (place, called))
        done.append(called)
    library.delete_directory(incoming)
    return done


def copy_move(new, clip):
    """Gives a clip the bones and shapes of another, and leaves all else in it alone."""
    library = unreal.AnimationLibrary
    kind = unreal.RawCurveTrackTypes.RCT_FLOAT
    model = new.get_editor_property("data_model_interface")
    control = clip.get_editor_property("controller")
    bones = library.get_animation_track_names(new)
    frames = model.get_number_of_frames()
    raw = unreal.AnimPoseEvaluationOptions()
    raw.set_editor_property("evaluation_type", unreal.AnimDataEvalType.RAW)
    poses = unreal.AnimPoseExtensions
    shown = [poses.get_anim_pose_at_frame(new, frame, raw) for frame in range(frames + 1)]
    folder = clip.get_path_name().rsplit("/", 1)[0]
    shapes = {str(shape) for mesh in of_class(folder, unreal.SkeletalMesh)
              for shape in mesh.get_all_morph_target_names()}
    control.open_bracket("Update %s" % clip.get_name())
    try:
        control.set_frame_rate(model.get_frame_rate())
        control.set_number_of_frames(unreal.FrameNumber(frames))
        control.remove_all_bone_tracks()
        for bone in bones:
            at = [poses.get_bone_pose(pose, bone, unreal.AnimPoseSpaces.LOCAL) for pose in shown]
            control.add_bone_curve(bone)
            control.set_bone_track_keys(
                bone,
                [one.translation for one in at],
                [one.rotation for one in at],
                [one.scale3d for one in at],
            )
        for curve in library.get_animation_curve_names(clip, kind):
            if str(curve) in shapes:
                library.remove_curve(clip, curve)
        for curve in library.get_animation_curve_names(new, kind):
            times, values = library.get_float_keys(new, curve)
            library.add_curve(clip, curve, kind)
            library.add_float_curve_keys(clip, curve, times, values)
    finally:
        control.close_bracket()


def dress(name, mesh, textures, place):
    """Gives the creature materials that show all of its textures."""
    slots = list(mesh.get_editor_property("materials"))
    for slot in slots:
        called = str(slot.get_editor_property("material_slot_name"))
        kind = next((kind for kind in SURFACES if called.endswith("_" + kind)), None)
        if kind is None:
            continue
        shows = {
            what: textures[shown] for what, shown in SURFACES[kind].items() if shown in textures
        }
        slot.set_editor_property("material_interface", instance(called, kind, shows, place))
    mesh.set_editor_property("materials", slots)
    # The .fbx brings plain ones of its own, which nothing shows any longer.
    library = unreal.EditorAssetLibrary
    for slot in slots:
        path = "%s/%s" % (place.rsplit("/", 1)[0], slot.get_editor_property("material_slot_name"))
        plain = library.load_asset(path) if library.does_asset_exist(path) else None
        if isinstance(plain, unreal.MaterialInstanceConstant):
            parent = plain.get_editor_property("parent")
            if parent and parent.get_name().startswith("FBXLegacy"):
                library.delete_asset(path)


def instance(called, kind, shows, place):
    library = unreal.MaterialEditingLibrary
    path = "%s/%s" % (place, called)
    if unreal.EditorAssetLibrary.does_asset_exist(path):
        one = unreal.EditorAssetLibrary.load_asset(path)
    else:
        one = unreal.AssetToolsHelpers.get_asset_tools().create_asset(
            called, place, unreal.MaterialInstanceConstant,
            unreal.MaterialInstanceConstantFactoryNew(),
        )
        # An artist may give it another parent later, and that stays.
        library.set_material_instance_parent(one, base_material(kind, shows))
    for what, texture in shows.items():
        library.set_material_instance_texture_parameter_value(one, what, texture)
    library.update_material_instance(one)
    return one


def base_material(kind, shows):
    """The material behind all creatures' flesh, bone, eyes or teeth. It is made only once."""
    called = "FleshCarver_" + kind
    path = "%s/%s" % (SHARED, called)
    if unreal.EditorAssetLibrary.does_asset_exist(path):
        return unreal.EditorAssetLibrary.load_asset(path)
    library = unreal.MaterialEditingLibrary
    to = unreal.MaterialProperty
    material = unreal.AssetToolsHelpers.get_asset_tools().create_asset(
        called, SHARED, unreal.Material, unreal.MaterialFactoryNew()
    )
    material.set_editor_property("used_with_skeletal_mesh", True)
    material.set_editor_property("used_with_morph_targets", True)
    if "subsurface" in shows:
        material.set_editor_property(
            "shading_model", unreal.MaterialShadingModel.MSM_SUBSURFACE_PROFILE
        )
    if "opacity" in shows:
        material.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
        material.set_editor_property("two_sided", True)
    kinds = unreal.MaterialSamplerType
    samplers = {"color": kinds.SAMPLERTYPE_COLOR, "normal": kinds.SAMPLERTYPE_NORMAL}
    pins = {
        "color": [("RGB", to.MP_BASE_COLOR)],
        "normal": [("RGB", to.MP_NORMAL)],
        "orm": [
            ("R", to.MP_AMBIENT_OCCLUSION),
            ("G", to.MP_ROUGHNESS),
            ("B", to.MP_METALLIC),
        ],
        "subsurface": [("R", to.MP_OPACITY)],
        "opacity": [("R", to.MP_OPACITY_MASK)],
    }
    for row, (what, texture) in enumerate(shows.items()):
        sample = library.create_material_expression(
            material, unreal.MaterialExpressionTextureSampleParameter2D, -500, 300 * row
        )
        sample.set_editor_property("parameter_name", what)
        sample.set_editor_property("texture", texture)
        sample.set_editor_property("sampler_type", samplers.get(what, kinds.SAMPLERTYPE_MASKS))
        for pin, goes_to in pins[what]:
            library.connect_material_property(sample, pin, goes_to)
    library.recompile_material(material)
    return material


def put_in_level(name, mesh, clip):
    """Those that are in the level already have the new shape by now. If there are none, one
    goes on the floor in front of the camera."""
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    for actor in actors.get_all_level_actors():
        for part in actor.get_components_by_class(unreal.SkeletalMeshComponent):
            if part.get_skeletal_mesh_asset() == mesh:
                return
    with unreal.ScopedEditorTransaction("Add %s" % name):
        actor = actors.spawn_actor_from_object(mesh, *place_for(mesh))
        if not actor:
            unreal.log_warning("Flesh Carver: %s could not go in this level" % name)
            return
        actor.set_actor_label(name)
        part = actor.get_component_by_class(unreal.SkeletalMeshComponent)
        if clip:
            part.set_animation_mode(unreal.AnimationMode.ANIMATION_SINGLE_NODE)
            part.override_animation_data(clip, True, True)
            # Moves in the editor too, and not only once a game runs.
            part.set_update_animation_in_editor(True)
        actors.set_selected_level_actors([actor])


def place_for(mesh):
    """Where something new goes: on the ground that the camera looks at, facing the camera."""
    editor = unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem)
    eye, turn = editor.get_level_viewport_camera_info() or (unreal.Vector(), unreal.Rotator())
    ahead = unreal.MathLibrary.get_forward_vector(turn)
    size = 2.0 * mesh.get_bounds().sphere_radius
    # Far enough to see all of it.
    far = max(1.5 * size, 200.0)
    spot = _ground(eye, ahead, far, size, lambda a, b: _trace(editor.get_editor_world(), a, b))
    back = eye - spot
    angle = math.atan2(back.y, back.x)
    try:
        spot = _beside(mesh, spot, angle)
    except Exception:
        # Standing in something is better than not being there.
        unreal.log_warning("Flesh Carver: found no free place\n%s" % traceback.format_exc())
    # Creatures look along y.
    return spot, unreal.Rotator(roll=0.0, pitch=0.0, yaw=math.degrees(angle) - 90.0)


def _beside(mesh, spot, angle):
    """Moves it to the side until it stands in nothing, or leaves it if there is no room."""
    bounds = mesh.get_bounds()
    middle, half = bounds.origin, bounds.box_extent
    # The mesh looks along y, and is turned to look along the angle.
    ahead = (math.cos(angle), math.sin(angle))
    side = (ahead[1], -ahead[0])
    center = [spot.to_tuple()[i] + side[i] * middle.x + ahead[i] * middle.y for i in (0, 1)]
    reach = [abs(side[i]) * half.x + abs(ahead[i]) * half.y for i in (0, 1)]
    low, high = spot.z + 0.2 * half.z, spot.z + 2.0 * half.z
    size = 2.0 * max(half.x, half.y)
    others = []
    for actor in unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors():
        origin, extent = actor.get_actor_bounds(False)
        # The floor is below it, and what is many times larger is a room or a landscape.
        if (
            extent.x > 0.0
            and origin.z + extent.z > low
            and origin.z - extent.z < high
            and 2.0 * max(extent.x, extent.y) < 10.0 * size
        ):
            others.append((origin.to_tuple(), extent.to_tuple()))
    step = _free_step(center, reach, side, size, others)
    return spot + unreal.Vector(side[0] * step, side[1] * step, 0.0)


def _free_step(center, reach, side, size, others):
    """How far to the side nothing of `others` is, each with its middle and half its size."""
    for step in range(41):
        # Right, left, further right and so on.
        far = (step + 1) // 2 * (-0.25 if step % 2 == 0 else 0.25) * size
        if not any(
            all(abs(center[i] + side[i] * far - origin[i]) < reach[i] + extent[i] for i in (0, 1))
            for origin, extent in others
        ):
            return far
    return 0.0


def _ground(eye, ahead, far, size, trace):
    """`trace` gives the first place on a line that something is at, and which way its surface
    faces, or None."""
    down = unreal.Vector(0.0, 0.0, -1.0)
    level = unreal.Vector(ahead.x, ahead.y, 0.0)
    long = math.hypot(ahead.x, ahead.y)
    # Straight down or up, any way will do.
    level = level * (1.0 / long) if long > 0.01 else unreal.Vector(1.0, 0.0, 0.0)
    seen = trace(eye, eye + ahead * (20.0 * far))
    if seen:
        place, facing = seen
        if facing.z > 0.7:
            return place
        # A wall. It goes on the floor before it.
        under = trace(place - level * (0.6 * size), place - level * (0.6 * size) + down * 100000.0)
        if under:
            return under[0]
    # The camera looks over the ground. The higher it is, the farther away the ground is in view.
    under = trace(eye, eye + down * 100000.0)
    if under:
        far = max(far, 2.5 * (eye.z - under[0].z))
        there = trace(eye + level * far, eye + level * far + down * 100000.0)
        return there[0] if there else eye + level * far + down * (eye.z - under[0].z)
    # No ground at all. Then it hangs in the middle of the view.
    return eye + ahead * far + down * (0.25 * size)


def _trace(world, start, end):
    hit = unreal.SystemLibrary.line_trace_single(
        world, start, end, unreal.TraceTypeQuery.TRACE_TYPE_QUERY1,
        True, [], unreal.DrawDebugTrace.NONE, True,
    )
    values = hit.to_tuple() if hit else None
    # In the order of the struct: whether it hit is first, the place sixth and the normal eighth.
    return (values[5], values[7]) if values and values[0] else None
