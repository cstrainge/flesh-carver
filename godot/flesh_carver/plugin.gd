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

const Skin := preload("skin.gd")

const INBOX := "res://.flesh_carver"
const HOME := "res://creatures"
const MAIN := "res://main.tscn"
## How often to look for something new, in seconds.
const EVERY := 1.0

var _skin: GLTFDocumentExtension
var _timer: Timer
var _is_busy := false


func _enter_tree() -> void:
	_skin = Skin.new()
	GLTFDocument.register_gltf_document_extension(_skin, true)
	_timer = Timer.new()
	_timer.wait_time = EVERY
	_timer.autostart = true
	_timer.timeout.connect(_look)
	add_child(_timer)


func _exit_tree() -> void:
	GLTFDocument.unregister_gltf_document_extension(_skin)
	_timer.queue_free()


func _look() -> void:
	var files := EditorInterface.get_resource_filesystem()
	if _is_busy or files.is_scanning():
		return
	_is_busy = true
	for called in DirAccess.get_directories_at(INBOX):
		var flag := INBOX.path_join(called).path_join("ready")
		if not FileAccess.file_exists(flag):
			continue
		var told = JSON.parse_string(FileAccess.get_file_as_string(flag))
		# Before anything else, or what fails would be tried again every second.
		DirAccess.remove_absolute(flag)
		await _bring(called, told if told is Dictionary else {})
	_is_busy = false


func _bring(called: String, told: Dictionary) -> void:
	var body := HOME.path_join(called).path_join(called + ".glb")
	var files := EditorInterface.get_resource_filesystem()
	files.scan()
	await _settled()
	var model := _model(body)
	if model == null or not Skin.is_dressed(model):
		# Godot was faster than this add-on, which happens when a project opens.
		files.reimport_files([body])
		await _settled()
		model = _model(body)
	if model == null:
		_say("%s did not make it. The Output panel says why." % called, true)
		return
	var path := HOME.path_join(called).path_join(called + ".tscn")
	if not FileAccess.file_exists(path):
		_make_scene(model, path, told.get("moves", []))
		files.update_file(path)
	var is_new := FileAccess.file_exists(INBOX.path_join("new"))
	if is_new:
		DirAccess.remove_absolute(INBOX.path_join("new"))
		EditorInterface.open_scene_from_path(MAIN)
		await get_tree().process_frame
	await get_tree().physics_frame
	if not _put_in_scene(called, path, body):
		EditorInterface.select_file(path)
	if is_new:
		_show(called)
		EditorInterface.save_scene()
	_say("%s is here" % called)


## Waits until Godot has read and imported everything.
func _settled() -> void:
	var files := EditorInterface.get_resource_filesystem()
	await get_tree().process_frame
	while files.is_scanning():
		await get_tree().process_frame
	await get_tree().process_frame


func _model(path: String) -> PackedScene:
	if not ResourceLoader.exists(path):
		return null
	return ResourceLoader.load(path, "PackedScene", ResourceLoader.CACHE_MODE_REPLACE) as PackedScene


## A scene that inherits all from the imported one, for the artist to add to.
func _make_scene(model: PackedScene, path: String, moves: Array) -> void:
	var root := model.instantiate(PackedScene.GEN_EDIT_STATE_MAIN_INHERITED)
	for player: AnimationPlayer in root.find_children("*", "AnimationPlayer"):
		var names := player.get_animation_list()
		# The first one that it has moves as soon as the game runs.
		for move in moves:
			if names.has(move):
				player.autoplay = move
				break
	var scene := PackedScene.new()
	scene.pack(root)
	ResourceSaver.save(scene, path)
	root.free()


## Returns whether it is in the open scene now.
func _put_in_scene(called: String, path: String, body: String) -> bool:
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
	var place := _place(top)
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
	if FileAccess.file_exists(INBOX.path_join("new")):
		return Transform3D.IDENTITY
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
	eye.look_at_from_position(middle + ahead * maxf(box.size.length() * 1.1, 0.1), middle)


func _say(what: String, is_bad := false) -> void:
	if is_bad:
		push_error("Flesh Carver: " + what)
	else:
		print("Flesh Carver: " + what)
	# Only newer Godots have this.
	if EditorInterface.has_method("get_editor_toaster"):
		EditorInterface.call("get_editor_toaster").push_toast(what, 2 if is_bad else 0)
