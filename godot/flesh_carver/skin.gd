@tool
extends GLTFDocumentExtension
## Gives creatures from Flesh Carver what a .glb has no room for: light under the skin, and moves
## that go on.

const MARK := &"flesh_carver"
const GENERATOR := "Flesh Carver"


## Whether an imported creature came through here.
static func is_dressed(model: PackedScene) -> bool:
	var state := model.get_state()
	for i in state.get_node_property_count(0):
		if state.get_node_property_name(0, i) == &"metadata/" + MARK:
			return true
	return false


func _import_post(state: GLTFState, root: Node) -> Error:
	if state.json.get("asset", {}).get("generator") != GENERATOR:
		return OK
	root.set_meta(MARK, true)
	_light_skin(state)
	_loop_moves(state, root)
	return OK


func _light_skin(state: GLTFState) -> void:
	var told: Array = state.json.get("materials", [])
	var materials := state.get_materials()
	for i in mini(told.size(), materials.size()):
		var path = told[i].get("extras", {}).get("subsurface")
		var skin := materials[i] as BaseMaterial3D
		if path == null or skin == null:
			continue
		path = state.base_path.path_join(path)
		if not ResourceLoader.exists(path):
			continue
		skin.subsurf_scatter_enabled = true
		skin.subsurf_scatter_strength = 0.1
		skin.subsurf_scatter_skin_mode = true
		skin.subsurf_scatter_texture = load(path)


func _loop_moves(state: GLTFState, root: Node) -> void:
	var told: Array = state.json.get("animations", [])
	var moves := state.get_animations()
	for player: AnimationPlayer in root.find_children("*", "AnimationPlayer", true, false):
		for i in mini(told.size(), moves.size()):
			var called: String = moves[i].resource_name
			if told[i].get("extras", {}).get("loops", false) and player.has_animation(called):
				player.get_animation(called).loop_mode = Animation.LOOP_LINEAR
