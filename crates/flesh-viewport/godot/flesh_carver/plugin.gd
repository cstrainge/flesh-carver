@tool
extends EditorPlugin
## Brings in the creatures that Flesh Carver sends to this project.
##
## Flesh Carver puts a creature into res://creatures/NAME, and then a file called `ready` into
## .flesh_carver/NAME. This looks for those, has Godot import the creature, makes a scene NAME.tscn
## on top of it, and puts that into the open scene if it isn't in there yet. Sending it again
## updates it where it is. NAME.tscn belongs to the artist: it is made once and never changed again,
## so scripts, collision shapes and whatever else is added there stay.
##
## A project that Flesh Carver just made gets its creature in the main scene, which is saved.

const Dress := preload("skin.gd")

const INBOX := "res://.flesh_carver"
const HOME := "res://creatures"
const MAIN := "res://main.tscn"
## How often to look for something new, in seconds.
const EVERY := 1.0

var _skin: GLTFDocumentExtension
var _timer: Timer
var _is_busy := false
var _is_importing := false


func _enter_tree() -> void:
	_skin = Dress.new()
	GLTFDocument.register_gltf_document_extension(_skin, true)
	var files := EditorInterface.get_resource_filesystem()
	files.resources_reimporting.connect(_importing.bind(true))
	files.resources_reimported.connect(_importing.bind(false))
	_timer = Timer.new()
	_timer.wait_time = EVERY
	_timer.autostart = true
	_timer.timeout.connect(_look)
	add_child(_timer)


func _exit_tree() -> void:
	GLTFDocument.unregister_gltf_document_extension(_skin)
	_timer.queue_free()
	var files := EditorInterface.get_resource_filesystem()
	files.resources_reimporting.disconnect(_importing)
	files.resources_reimported.disconnect(_importing)


func _importing(_files: PackedStringArray, is_so: bool) -> void:
	_is_importing = is_so


func _look() -> void:
	var files := EditorInterface.get_resource_filesystem()
	if _is_busy or _is_importing or files.is_scanning():
		return
	_is_busy = true
	for called in DirAccess.get_directories_at(INBOX):
		var ready := INBOX.path_join(called).path_join("ready")
		# What was cut off, by closing Godot for example, gets a second chance and no third.
		var again := INBOX.path_join(called).path_join("again")
		var is_cut_off := FileAccess.file_exists(again)
		if not is_cut_off and not FileAccess.file_exists(ready):
			continue
		var told = JSON.parse_string(FileAccess.get_file_as_string(again if is_cut_off else ready))
		if is_cut_off:
			DirAccess.remove_absolute(again)
			DirAccess.remove_absolute(ready)
		else:
			DirAccess.rename_absolute(ready, again)
		await _bring(called, told if told is Dictionary else {})
		if FileAccess.file_exists(again):
			DirAccess.remove_absolute(again)
	_is_busy = false


func _bring(called: String, told: Dictionary) -> void:
	var body := HOME.path_join(called).path_join(called + ".glb")
	var files := EditorInterface.get_resource_filesystem()
	files.scan()
	await _settled()
	var model := _model(body)
	if model == null or not Dress.is_dressed(model):
		# Godot was faster than this add-on, which happens when a project opens.
		files.reimport_files([body])
		await _settled()
		model = _model(body)
	if model == null:
		_say("%s did not make it. The Output panel says why." % called, true)
		return
	var path := HOME.path_join(called).path_join(called + ".tscn")
	if not FileAccess.file_exists(path):
		_make_scene(called, model, body, path, told.get("moves", []))
		files.update_file(path)
	var is_new := FileAccess.file_exists(INBOX.path_join("new"))
	if is_new:
		EditorInterface.open_scene_from_path(MAIN)
		await get_tree().process_frame
	await get_tree().physics_frame
	if not _put_in_scene(called, path, body, is_new):
		EditorInterface.select_file(path)
	if is_new:
		_show(called)
		EditorInterface.save_scene()
		DirAccess.remove_absolute(INBOX.path_join("new"))
	_say("%s is here" % called)


## Waits until Godot has read and imported everything. It pauses between the two, so a single quiet
## moment says nothing.
func _settled() -> void:
	var files := EditorInterface.get_resource_filesystem()
	var quiet := 0
	while quiet < 10:
		await get_tree().process_frame
		quiet = 0 if files.is_scanning() or _is_importing else quiet + 1


func _model(path: String) -> PackedScene:
	if not ResourceLoader.exists(path):
		return null
	return ResourceLoader.load(path, "PackedScene", ResourceLoader.CACHE_MODE_IGNORE) as PackedScene


## A scene that inherits all from the imported one, for the artist to add to. It is written as text,
## because packing one from a script would copy the whole creature into it.
func _make_scene(called: String, model: PackedScene, body: String, path: String, moves: Array) -> void:
	var text := "[gd_scene format=3]\n\n"
	text += "[ext_resource type=\"PackedScene\" path=\"%s\" id=\"1\"]\n\n" % body
	text += "[node name=\"%s\" instance=ExtResource(\"1\")]\n" % called
	var root := model.instantiate()
	for player: AnimationPlayer in root.find_children("*", "AnimationPlayer", false):
		var names := player.get_animation_list()
		# The first one that it has moves as soon as the game runs.
		var first := moves.filter(func(move): return names.has(move))
		if first or names:
			var move: String = first[0] if first else names[0]
			text += "\n[node name=\"%s\" parent=\".\"]\n" % player.name
			text += "autoplay = \"%s\"\n" % move.c_escape()
	root.free()
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file:
		file.store_string(text)


## Returns whether it is in the open scene now.
func _put_in_scene(called: String, path: String, body: String, is_first: bool) -> bool:
	var top := EditorInterface.get_edited_scene_root() as Node3D
	if top == null:
		return false
	if top.scene_file_path in [path, body]:
		return true
	for node in top.find_children("*", "Node3D"):
		if node.scene_file_path in [path, body]:
			return true
	var one: Node3D = load(path).instantiate(PackedScene.GEN_EDIT_STATE_INSTANCE)
	one.name = called
	var place := Transform3D.IDENTITY if is_first else _beside(top, one, _place(top))
	var undo := get_undo_redo()
	undo.create_action("Add %s" % called, UndoRedo.MERGE_DISABLE, top)
	undo.add_do_method(top, "add_child", one, true)
	undo.add_do_property(one, "owner", top)
	undo.add_do_property(one, "global_transform", place)
	undo.add_do_reference(one)
	undo.add_undo_method(top, "remove_child", one)
	undo.commit_action()
	var selection := EditorInterface.get_selection()
	selection.clear()
	selection.add_node(one)
	return true


## On the ground that the view looks at, facing the viewer.
func _place(top: Node3D) -> Transform3D:
	var eye := EditorInterface.get_editor_viewport_3d(0).get_camera_3d()
	if eye == null:
		return Transform3D.IDENTITY
	var from := eye.global_position
	var way := -eye.global_basis.z
	var spot := Vector3.ZERO
	var ray := PhysicsRayQueryParameters3D.create(from, from + way * 200.0)
	var hit := top.get_world_3d().direct_space_state.intersect_ray(ray)
	if hit and hit.normal.y > 0.7:
		spot = hit.position
	else:
		var ground = Plane(Vector3.UP, 0.0).intersects_ray(from, way)
		if ground != null and from.distance_to(ground) < 200.0:
			spot = ground
	# Creatures look along z.
	var back := from - spot
	return Transform3D(Basis(Vector3.UP, atan2(back.x, back.z)), spot)


## Moves it to the side until it stands in nothing, or leaves it if there is no room.
func _beside(top: Node3D, one: Node3D, place: Transform3D) -> Transform3D:
	var box := place * _box(one)
	var size := maxf(box.size.x, box.size.z)
	var others: Array[AABB] = []
	for node: GeometryInstance3D in top.find_children("*", "GeometryInstance3D", true, false):
		var other := node.global_transform * node.get_aabb()
		# The floor is below it, and what is many times larger is a room or a landscape.
		if (
			node.is_visible_in_tree()
			and other.end.y > box.position.y + 0.1 * box.size.y
			and other.position.y < box.end.y
			and maxf(other.size.x, other.size.z) < 10.0 * size
		):
			others.append(other)
	for step in 41:
		# Right, left, further right and so on.
		@warning_ignore("integer_division")
		var side := (step + 1) / 2 * (-0.25 if step % 2 == 0 else 0.25) * size
		var way := place.basis.x * side
		var there := AABB(box.position + way, box.size)
		if not others.any(func(other: AABB): return other.intersects(there)):
			return Transform3D(place.basis, place.origin + way)
	return place


## How much room something takes that is in no scene yet.
func _box(one: Node3D) -> AABB:
	var all := AABB()
	for mesh: MeshInstance3D in one.find_children("*", "MeshInstance3D", true, false):
		var at := Transform3D.IDENTITY
		var node: Node = mesh
		while node != one:
			if node is Node3D:
				at = node.transform * at
			node = node.get_parent()
		var box := at * mesh.get_aabb()
		all = all.merge(box) if all.has_surface() else box
	return all


## Points the camera of a new project at its creature.
func _show(called: String) -> void:
	var top := EditorInterface.get_edited_scene_root()
	var eye := top.get_node_or_null("Camera3D") as Camera3D
	var one := top.get_node_or_null(called) as Node3D
	if eye == null or one == null:
		return
	var box := AABB()
	for mesh: MeshInstance3D in one.find_children("*", "MeshInstance3D", true, false):
		box = box.merge(mesh.get_aabb())
	var middle := box.get_center()
	# A bit from the side shows more of one.
	var ahead := Vector3(0.6, 0.35, 1.0).normalized()
	eye.look_at_from_position(middle + ahead * maxf(box.size.length() * 0.8, 0.1), middle)


func _say(what: String, is_bad := false) -> void:
	if is_bad:
		push_error("Flesh Carver: " + what)
	else:
		print("Flesh Carver: " + what)
	# Only newer Godots have this.
	if EditorInterface.has_method("get_editor_toaster"):
		EditorInterface.call("get_editor_toaster").push_toast(what, 2 if is_bad else 0)
