extends SceneTree
## Checks how Godot sees tests/unreal/test_hound.flesh, which has one of everything:
##
##   flesh-carver export tests/unreal/test_hound.flesh --send-to PROJECT --texture-size 1k
##   godot --headless --path PROJECT --import
##   godot --headless --path PROJECT --script FOLDER/tests/godot/check_import.gd
##
## It ends with 0 if all is well. Give each call a time limit, because some Godots hang at the end.

var _bad := 0


func _initialize() -> void:
	var one: Node3D = load("res://creatures/test_hound/test_hound.glb").instantiate()
	root.add_child(one)
	var mesh: MeshInstance3D = one.find_children("*", "MeshInstance3D", true, false)[0]
	var bones: Skeleton3D = one.find_children("*", "Skeleton3D", true, false)[0]
	var player: AnimationPlayer = one.find_children("*", "AnimationPlayer", true, false)[0]
	var box := mesh.get_aabb()
	_check("stands on the ground", absf(box.position.y) < 0.03, box)
	_check("is as large as it should be", box.size.y > 0.5 and box.size.y < 1.5, box.size)
	_check("has a bone on the ground", bones.find_bone("root") >= 0, bones.get_bone_count())
	var eyes := range(bones.get_bone_count()).filter(func(i): return "eye" in bones.get_bone_name(i))
	_check("faces z", eyes and eyes.all(func(i): return bones.get_bone_global_rest(i).origin.z > 0.2), eyes)
	_check("has shapes", mesh.mesh.get_blend_shape_count() > 0, mesh.mesh.get_blend_shape_count())
	for i in mesh.mesh.get_surface_count():
		var look := mesh.mesh.surface_get_material(i) as StandardMaterial3D
		var called := look.resource_name
		_check(called + " shows its color", look.albedo_texture != null, "")
		_check(called + " is rough where it should be", look.roughness_texture != null and look.ao_texture != null, "")
		if called in ["flesh", "bone"]:
			_check(called + " has fine shape", look.normal_enabled and look.normal_texture != null, "")
		if called == "flesh":
			_check("light goes under the skin", look.subsurf_scatter_enabled and look.subsurf_scatter_texture != null, "")
		if mesh.mesh is ArrayMesh:
			var lods: int = RenderingServer.mesh_get_surface(mesh.mesh.get_rid(), i).get("lods", []).size()
			print("   %s: %d triangles, %d lighter versions" % [called, mesh.mesh.surface_get_array_index_len(i) / 3, lods])
	print("   moves: ", player.get_animation_list(), ", bones: ", bones.get_bone_count())
	var loops := 0
	for called in player.get_animation_list():
		var move := player.get_animation(called)
		loops += int(move.loop_mode == Animation.LOOP_LINEAR)
		print("   %s: %.2f s, %d tracks" % [called, move.length, move.get_track_count()])
	_check("has moves", player.get_animation_list().size() > 0, "")
	_check("a move goes on", loops > 0, loops)
	quit(1 if _bad else 0)


func _check(what: String, is_good: bool, seen) -> void:
	print("%s %s %s" % ["ok " if is_good else "BAD", what, "" if is_good else str(seen)])
	_bad += int(not is_good)
